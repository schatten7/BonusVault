#![recursion_limit = "256"]

pub mod caldav;
pub mod calendar;
pub mod logic;
pub mod media;
pub mod mobile_export;
pub mod models;
pub mod notifier;
pub mod store;
pub mod sync;
pub mod xlsx;

use crate::models::{
    as_bool, as_f64, as_i64, as_str, default_store_value, local_hm, now_iso, now_millis,
    safe_filename, safe_profile_id, sample_store_value, slugify, stamp_updated, today_iso,
    AppConfig,
};
use base64::Engine;
use parking_lot::Mutex;
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;
use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Manager, State, WindowEvent};
use tauri_plugin_dialog::DialogExt;
use tauri_plugin_updater::UpdaterExt;
use uuid::Uuid;

#[derive(Clone)]
pub struct AppState {
    pub lock: Arc<Mutex<()>>,
}

fn img_base_url() -> &'static str {
    if cfg!(target_os = "windows") {
        "http://bvimg.localhost"
    } else {
        "bvimg://localhost"
    }
}

fn arg<'a>(args: &'a [Value], idx: usize) -> Option<&'a Value> {
    args.get(idx)
}

fn arg_str(args: &[Value], idx: usize) -> String {
    args.get(idx)
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string()
}

fn save_and_sync(pid: &str, st: &mut Value, cfg: &AppConfig) -> Result<(), String> {
    st["updatedAt"] = json!(now_iso());
    store::save_store_raw(pid, st)?;
    let pname = {
        let meta = store::load_profiles_meta();
        meta.get("profiles")
            .and_then(|v| v.as_array())
            .and_then(|arr| arr.iter().find(|p| as_str(p, "id") == pid))
            .map(|p| as_str(p, "name").to_string())
            .unwrap_or_else(|| pid.to_string())
    };
    let xlsx_path = store::profile_xlsx_path(st, cfg, pid, &pname);
    if let Err(e) = xlsx::write_profile_workbook(&xlsx_path, st) {
        store::sync_log(&format!("auto xlsx write error ({pid}): {e}"));
    }
    let (cal_name, profile_prefix) = {
        let meta = store::load_profiles_meta();
        let profiles = meta.get("profiles").and_then(|v| v.as_array());
        let multi = profiles.map(|a| a.len() > 1).unwrap_or(false);
        let cname = profiles
            .and_then(|arr| arr.iter().find(|p| as_str(p, "id") == pid))
            .map(|p| {
                let c = as_str(p, "calendarName");
                if c.is_empty() {
                    if pid == "default" { "BonusVault".to_string() } else { format!("BonusVault - {pname}") }
                } else {
                    c.to_string()
                }
            })
            .unwrap_or_else(|| "BonusVault".to_string());
        (cname, if multi { Some(pname.clone()) } else { None })
    };
    let events = calendar::collect_events(st, profile_prefix.as_deref());
    let custom_events = st
        .get("customCalendarEvents")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();
    let user_notes = st
        .get("calendarEventNotes")
        .and_then(|v| v.as_object())
        .cloned()
        .unwrap_or_default();
    let _ = calendar::write_ics_with_custom(
        &events,
        &custom_events,
        &user_notes,
        &store::profile_ics_file(pid),
        &cal_name,
    );
    if let Some(sync_root) = store::active_sync_root(cfg) {
        let sync_ics = sync_root
            .join("calendars")
            .join(format!("BonusVault - {}.ics", models::safe_cal_filename(&pname)));
        let _ = calendar::write_ics_with_custom(&events, &custom_events, &user_notes, &sync_ics, &cal_name);
    }
    if let Err(e) = sync::push_to_sync_folder(cfg) {
        store::sync_log(&format!("sync push error: {e}"));
    }
    Ok(())
}

fn bg_refresh_mobile_exports(cfg: AppConfig) {
    std::thread::spawn(move || {
        let _ = mobile_export::export_offline_app(&cfg);
        let _ = mobile_export::export_static_snapshot(&cfg);
    });
}

fn dispatch_rpc(
    state: &AppState,
    app: &AppHandle,
    fn_name: &str,
    args: &[Value],
) -> Result<Value, String> {
    let _guard = state.lock.lock();
    let cfg = store::load_config();
    let pid = store::active_profile_id();

    match fn_name {
        // --- Platform / Onboarding / Sample Data ---
        "bvGetPlatformInfo" => Ok(json!({
            "os": std::env::consts::OS,
            "arch": std::env::consts::ARCH,
            "appleCalendarSupported": cfg!(target_os = "macos"),
            "scriptableDetected": store::scriptable_docs_dir().is_some(),
            "icloudDetected": store::detect_icloud_dir().map(|p| p.to_string_lossy().to_string()).unwrap_or_default(),
            "imgBaseUrl": img_base_url(),
            "dataDir": store::app_data_dir().to_string_lossy().to_string(),
        })),
        "bvGetOnboardingState" => {
            let existing_data = store::profiles_file().exists() || store::profile_data_file("default").exists();
            let icloud = store::detect_icloud_dir()
                .map(|p| p.to_string_lossy().to_string())
                .unwrap_or_default();
            Ok(json!({
                "onboardingCompleted": cfg.onboarding_completed,
                "existingDataDetected": existing_data,
                "icloudDetected": icloud,
                "activeSyncFolder": store::active_sync_root(&cfg).map(|p| p.to_string_lossy().to_string()).unwrap_or_default(),
                "os": std::env::consts::OS,
                "activeProfileName": store::active_profile_name(),
            }))
        }
        "bvCompleteOnboarding" => {
            let opts = arg(args, 0).cloned().unwrap_or_else(|| json!({}));
            let mut next_cfg = cfg.clone();
            if let Some(mode) = opts.get("syncMode").and_then(|v| v.as_str()) {
                match mode {
                    "icloud" => next_cfg.sync_folder = None,
                    "local" => next_cfg.sync_folder = Some(String::new()),
                    "custom" => {
                        let custom = as_str(&opts, "syncFolder").trim().to_string();
                        if !custom.is_empty() {
                            let raw_target = store::expand_tilde(&custom);
                            let (target, is_icloud, _) = store::normalize_sync_folder(&raw_target);
                            fs::create_dir_all(&target).map_err(|e| e.to_string())?;
                            next_cfg.sync_folder = if is_icloud {
                                None
                            } else {
                                Some(target.to_string_lossy().to_string())
                            };
                        }
                    }
                    _ => {}
                }
            }
            let prof_name = as_str(&opts, "profileName").trim().to_string();
            if !prof_name.is_empty() {
                let mut meta = store::load_profiles_meta();
                if let Some(arr) = meta.get_mut("profiles").and_then(|v| v.as_array_mut()) {
                    if let Some(def) = arr.iter_mut().find(|p| as_str(p, "id") == "default") {
                        let cal = if prof_name.eq_ignore_ascii_case("default") {
                            "BonusVault".to_string()
                        } else {
                            format!("BonusVault - {prof_name}")
                        };
                        def["name"] = json!(prof_name);
                        def["calendarName"] = json!(cal);
                        def["updatedAt"] = json!(now_iso());
                    }
                }
                store::save_profiles_meta(&meta)?;
            }
            if as_bool(&opts, "loadSampleData") {
                let mut sample = sample_store_value();
                save_and_sync("default", &mut sample, &next_cfg)?;
            }
            next_cfg.onboarding_completed = true;
            store::save_config(&next_cfg)?;
            let _ = sync::push_to_sync_folder(&next_cfg);
            bg_refresh_mobile_exports(next_cfg.clone());
            Ok(json!({ "ok": true }))
        }
        "bvLoadSampleData" => {
            let cur = store::load_store(&pid);
            let _ = store::save_safety_backup(&pid, "pre-sample", &cur);
            let mut sample = sample_store_value();
            save_and_sync(&pid, &mut sample, &cfg)?;
            bg_refresh_mobile_exports(cfg.clone());
            Ok(json!({ "ok": true }))
        }

        // --- Cloud Sync Settings ---
        "bvGetSyncSettings" => {
            let icloud = store::detect_icloud_dir()
                .map(|p| p.to_string_lossy().to_string())
                .unwrap_or_default();
            let active_root = store::active_sync_root(&cfg)
                .map(|p| p.to_string_lossy().to_string())
                .unwrap_or_default();
            let is_using_icloud = !active_root.is_empty()
                && !icloud.is_empty()
                && active_root.trim_end_matches(|c| c == '/' || c == '\\')
                    == icloud.trim_end_matches(|c| c == '/' || c == '\\');
            let mode = match &cfg.sync_folder {
                None => {
                    if icloud.is_empty() { "local" } else { "icloud" }
                }
                Some(s) if s.trim().is_empty() => "local",
                Some(_) if is_using_icloud => "icloud",
                Some(_) => "custom",
            };
            Ok(json!({
                "mode": mode,
                "activeFolder": active_root,
                "icloudDetected": icloud,
                "isUsingIcloud": is_using_icloud || mode == "icloud",
                "isLocalOnly": active_root.is_empty(),
                "os": std::env::consts::OS,
            }))
        }
        "bvSetSyncFolder" => {
            let raw = arg_str(args, 0).trim().to_string();
            let mode = arg_str(args, 1);
            let mut next_cfg = cfg.clone();
            let mut was_auto_nested = false;
            if mode == "icloud" {
                next_cfg.sync_folder = None;
            } else if mode == "local" || (raw.is_empty() && mode != "icloud") {
                next_cfg.sync_folder = Some(String::new());
            } else {
                let raw_target = store::expand_tilde(&raw);
                let (target, is_icloud, nested) = store::normalize_sync_folder(&raw_target);
                was_auto_nested = nested;
                fs::create_dir_all(&target).map_err(|e| format!("Could not create folder: {e}"))?;
                next_cfg.sync_folder = if is_icloud {
                    None
                } else {
                    Some(target.to_string_lossy().to_string())
                };
            }
            store::save_config(&next_cfg)?;
            // Merge immediately with chosen folder so existing synced data comes right in!
            let (edits, shots, waiting, errs) = sync::pull_and_merge_all(&next_cfg);
            let _ = sync::push_to_sync_folder(&next_cfg);
            bg_refresh_mobile_exports(next_cfg.clone());
            Ok(json!({
                "ok": true,
                "activeFolder": store::active_sync_root(&next_cfg).map(|p| p.to_string_lossy().to_string()).unwrap_or_default(),
                "wasAutoNested": was_auto_nested,
                "edits": edits,
                "shots": shots,
                "icloudWaiting": waiting,
                "error": errs.join("; ")
            }))
        }
        "bvPickFolder" => {
            let title = {
                let t = arg_str(args, 0);
                if t.is_empty() { "Choose a Folder".to_string() } else { t }
            };
            let picked = app
                .dialog()
                .file()
                .set_title(&title)
                .blocking_pick_folder();
            Ok(match picked {
                Some(fp) => {
                    let raw_path = fp.to_string();
                    let (effective, is_icloud, was_nested) =
                        store::normalize_sync_folder(Path::new(&raw_path));
                    json!({
                        "ok": true,
                        "path": effective.to_string_lossy().to_string(),
                        "rawPath": raw_path,
                        "isIcloud": is_icloud,
                        "wasAutoNested": was_nested,
                    })
                }
                None => json!({ "ok": false, "path": "" }),
            })
        }
        "bvOpenUrl" => {
            let url = arg_str(args, 0);
            calendar::open_url(&url)?;
            Ok(json!({ "ok": true }))
        }

        // --- Profiles ---
        "bvProfilesList" => Ok(store::load_profiles_meta()),
        "bvProfileCreate" => {
            let name = arg_str(args, 0).trim().to_string();
            if name.is_empty() {
                return Err("Profile name is required.".to_string());
            }
            let mut meta = store::load_profiles_meta();
            let new_pid = format!("prof_{}", &Uuid::new_v4().simple().to_string()[..8]);
            let profile = json!({
                "id": new_pid,
                "name": name,
                "calendarName": format!("BonusVault - {name}"),
                "updatedAt": now_iso()
            });
            meta["profiles"]
                .as_array_mut()
                .unwrap()
                .push(profile.clone());
            store::save_profiles_meta(&meta)?;
            let mut fresh = default_store_value();
            save_and_sync(&new_pid, &mut fresh, &cfg)?;
            bg_refresh_mobile_exports(cfg.clone());
            Ok(json!({
                "ok": true,
                "profile": profile,
                "profiles": meta["profiles"],
                "activeProfile": meta["activeProfile"]
            }))
        }
        "bvProfileSwitch" => {
            let target_pid = arg_str(args, 0);
            let mut meta = store::load_profiles_meta();
            let found = meta["profiles"]
                .as_array()
                .and_then(|arr| arr.iter().find(|p| as_str(p, "id") == target_pid))
                .cloned()
                .ok_or_else(|| format!("Profile '{target_pid}' not found."))?;
            meta["activeProfile"] = json!(target_pid);
            meta["activeProfileUpdatedAt"] = json!(now_iso());
            store::save_profiles_meta(&meta)?;
            let _ = store::load_store(&target_pid);
            let _ = sync::push_to_sync_folder(&cfg);
            bg_refresh_mobile_exports(cfg.clone());
            Ok(json!({
                "ok": true,
                "activeProfile": target_pid,
                "profile": found,
                "profiles": meta["profiles"]
            }))
        }
        "bvProfileRename" => {
            let target_pid = arg_str(args, 0);
            let new_name = arg_str(args, 1).trim().to_string();
            if new_name.is_empty() {
                return Err("Profile name is required.".to_string());
            }
            let mut meta = store::load_profiles_meta();
            let mut matched = None;
            if let Some(arr) = meta.get_mut("profiles").and_then(|v| v.as_array_mut()) {
                for p in arr.iter_mut() {
                    if as_str(p, "id") == target_pid {
                        p["name"] = json!(new_name);
                        p["calendarName"] = json!(if target_pid == "default" && new_name.eq_ignore_ascii_case("default") {
                            "BonusVault".to_string()
                        } else {
                            format!("BonusVault - {new_name}")
                        });
                        p["updatedAt"] = json!(now_iso());
                        matched = Some(p.clone());
                        break;
                    }
                }
            }
            let Some(profile) = matched else {
                return Err(format!("Profile '{target_pid}' not found."));
            };
            store::save_profiles_meta(&meta)?;
            let _ = sync::push_to_sync_folder(&cfg);
            bg_refresh_mobile_exports(cfg.clone());
            Ok(json!({
                "ok": true,
                "profile": profile,
                "profiles": meta["profiles"],
                "activeProfile": meta["activeProfile"]
            }))
        }
        "bvProfileDelete" => {
            let target_pid = arg_str(args, 0);
            if target_pid == "default" {
                return Err("The Default profile cannot be deleted.".to_string());
            }
            let mut meta = store::load_profiles_meta();
            let before = meta["profiles"].as_array().map(|a| a.len()).unwrap_or(0);
            if let Some(arr) = meta.get_mut("profiles").and_then(|v| v.as_array_mut()) {
                arr.retain(|p| as_str(p, "id") != target_pid);
            }
            let after = meta["profiles"].as_array().map(|a| a.len()).unwrap_or(0);
            if before == after {
                return Err(format!("Profile '{target_pid}' not found."));
            }
            if !meta.get("deletedProfiles").map(|v| v.is_object()).unwrap_or(false) {
                meta["deletedProfiles"] = json!({});
            }
            meta["deletedProfiles"][&target_pid] = json!(now_iso());
            if as_str(&meta, "activeProfile") == target_pid {
                meta["activeProfile"] = json!("default");
                meta["activeProfileUpdatedAt"] = json!(now_iso());
            }
            store::save_profiles_meta(&meta)?;
            let _ = sync::push_to_sync_folder(&cfg);
            bg_refresh_mobile_exports(cfg.clone());
            Ok(json!({
                "ok": true,
                "activeProfile": meta["activeProfile"],
                "profiles": meta["profiles"]
            }))
        }

        // --- Accounts ---
        "getAllAccounts" => Ok(store::load_store(&pid)["accounts"].clone()),
        "createAccount" => {
            let mut acc = arg(args, 0).cloned().unwrap_or_else(|| json!({}));
            let mut st = store::load_store(&pid);
            let name = logic::account_name_for(&acc, None);
            let ts = now_iso();
            let dd_man = as_bool(&acc, "directDepositManuallySatisfied");
            let dd_date = if dd_man {
                let d = as_str(&acc, "directDepositSatisfiedDate");
                Value::String(if d.is_empty() { today_iso() } else { d.to_string() })
            } else {
                Value::Null
            };
            if let Some(m) = acc.as_object_mut() {
                m.insert("accountName".to_string(), json!(name));
                m.insert("id".to_string(), json!(format!("acc_{}", now_millis())));
                m.insert("createdAt".to_string(), json!(ts));
                m.insert("updatedAt".to_string(), json!(ts));
                m.insert("previousFeeDeadline".to_string(), m.get("feeDeadline").cloned().unwrap_or(Value::Null));
                m.insert("feeManuallySatisfied".to_string(), json!(false));
                m.insert("feeSatisfiedDate".to_string(), Value::Null);
                m.insert("directDepositSatisfied".to_string(), json!(dd_man));
                m.insert("directDepositSatisfiedDate".to_string(), dd_date);
                m.insert("historySync".to_string(), json!({"ok": true}));
            }
            logic::apply_after_close_reeligibility(&mut acc);
            st["accounts"].as_array_mut().unwrap().push(acc.clone());
            save_and_sync(&pid, &mut st, &cfg)?;
            bg_refresh_mobile_exports(cfg.clone());
            Ok(acc)
        }
        "updateAccount" => {
            let updated = arg(args, 0).cloned().unwrap_or_else(|| json!({}));
            let mut st = store::load_store(&pid);
            let target_id = as_str(&updated, "id").to_string();
            let mut out = updated.clone();
            if let Some(arr) = st.get_mut("accounts").and_then(|v| v.as_array_mut()) {
                if let Some(existing) = arr.iter().find(|a| as_str(a, "id") == target_id).cloned() {
                    let mut merged = existing.as_object().cloned().unwrap_or_default();
                    if let Some(upd_map) = updated.as_object() {
                        for (k, v) in upd_map {
                            merged.insert(k.clone(), v.clone());
                        }
                    }
                    let mut merged_val = Value::Object(merged);
                    let name = logic::account_name_for(&merged_val, Some(&existing));
                    let dd_man = as_bool(&merged_val, "directDepositManuallySatisfied");
                    let dd_sat = if dd_man { true } else { as_bool(&merged_val, "directDepositSatisfied") };
                    let dd_date = if dd_man {
                        let d = as_str(&merged_val, "directDepositSatisfiedDate");
                        Value::String(if d.is_empty() { today_iso() } else { d.to_string() })
                    } else {
                        merged_val.get("directDepositSatisfiedDate").cloned().unwrap_or(Value::Null)
                    };
                    let fee_man = as_bool(&merged_val, "feeManuallySatisfied");
                    let fee_sat = if fee_man { true } else { as_bool(&merged_val, "feeSatisfied") };
                    let fee_date = if fee_man {
                        let d = as_str(&merged_val, "feeSatisfiedDate");
                        Value::String(if d.is_empty() { today_iso() } else { d.to_string() })
                    } else {
                        merged_val.get("feeSatisfiedDate").cloned().unwrap_or(Value::Null)
                    };
                    if let Some(m) = merged_val.as_object_mut() {
                        m.insert("accountName".to_string(), json!(name));
                        m.insert("previousFeeDeadline".to_string(), updated.get("feeDeadline").cloned().unwrap_or(Value::Null));
                        m.insert("directDepositManuallySatisfied".to_string(), json!(dd_man));
                        m.insert("directDepositSatisfied".to_string(), json!(dd_sat));
                        m.insert("directDepositSatisfiedDate".to_string(), dd_date);
                        m.insert("feeManuallySatisfied".to_string(), json!(fee_man));
                        m.insert("feeSatisfied".to_string(), json!(fee_sat));
                        m.insert("feeSatisfiedDate".to_string(), fee_date);
                        m.insert("updatedAt".to_string(), json!(now_iso()));
                        m.insert("historySync".to_string(), json!({"ok": true}));
                    }
                    logic::apply_after_close_reeligibility(&mut merged_val);
                    out = merged_val.clone();
                    for a in arr.iter_mut() {
                        if as_str(a, "id") == target_id {
                            *a = merged_val.clone();
                            break;
                        }
                    }
                }
            }
            save_and_sync(&pid, &mut st, &cfg)?;
            bg_refresh_mobile_exports(cfg.clone());
            Ok(out)
        }
        "deleteAccount" => {
            let acc_id = arg_str(args, 0);
            let mut st = store::load_store(&pid);
            sync::record_tombstone(&mut st, "accounts", &acc_id);
            if let Some(arr) = st.get_mut("accounts").and_then(|v| v.as_array_mut()) {
                arr.retain(|a| as_str(a, "id") != acc_id);
            }
            let rm_txns: Vec<String> = st["transactions"]
                .as_array()
                .map(|arr| arr.iter().filter(|t| as_str(t, "accountId") == acc_id).map(|t| as_str(t, "id").to_string()).collect())
                .unwrap_or_default();
            for tid in rm_txns { sync::record_tombstone(&mut st, "transactions", &tid); }
            if let Some(arr) = st.get_mut("transactions").and_then(|v| v.as_array_mut()) {
                arr.retain(|t| as_str(t, "accountId") != acc_id);
            }
            let rm_mts: Vec<String> = st["monthlyTransfers"]
                .as_array()
                .map(|arr| arr.iter().filter(|t| as_str(t, "to") == acc_id).map(|t| as_str(t, "id").to_string()).collect())
                .unwrap_or_default();
            for mid in rm_mts { sync::record_tombstone(&mut st, "monthlyTransfers", &mid); }
            if let Some(arr) = st.get_mut("monthlyTransfers").and_then(|v| v.as_array_mut()) {
                arr.retain(|t| as_str(t, "to") != acc_id);
            }
            save_and_sync(&pid, &mut st, &cfg)?;
            bg_refresh_mobile_exports(cfg.clone());
            Ok(json!(true))
        }

        // --- Transactions ---
        "getAllTransactions" => Ok(store::load_store(&pid)["transactions"].clone()),
        "createTransaction" => {
            let mut txn = arg(args, 0).cloned().unwrap_or_else(|| json!({}));
            let mut st = store::load_store(&pid);
            if let Some(m) = txn.as_object_mut() {
                m.insert("id".to_string(), json!(format!("txn_{}", now_millis())));
                let has_date = m.get("date").and_then(|x| x.as_str()).map(|s| !s.is_empty()).unwrap_or(false);
                if !has_date {
                    m.insert("date".to_string(), json!(today_iso()));
                }
                m.insert("updatedAt".to_string(), json!(now_iso()));
            }
            st["transactions"].as_array_mut().unwrap().push(txn.clone());
            save_and_sync(&pid, &mut st, &cfg)?;
            bg_refresh_mobile_exports(cfg.clone());
            Ok(txn)
        }
        "updateTransaction" => {
            let mut updated = arg(args, 0).cloned().unwrap_or_else(|| json!({}));
            stamp_updated(&mut updated);
            let tid = as_str(&updated, "id").to_string();
            let mut st = store::load_store(&pid);
            if let Some(arr) = st.get_mut("transactions").and_then(|v| v.as_array_mut()) {
                for t in arr.iter_mut() {
                    if as_str(t, "id") == tid {
                        *t = updated.clone();
                        break;
                    }
                }
            }
            if let Some(accs) = st.get_mut("accounts").and_then(|v| v.as_array_mut()) {
                for acc in accs.iter_mut() {
                    if !as_bool(acc, "feeManuallySatisfied") {
                        acc["feeSatisfied"] = json!(false);
                    }
                    if !as_bool(acc, "directDepositManuallySatisfied") {
                        acc["directDepositSatisfied"] = json!(false);
                    }
                }
            }
            if let Some(mts) = st.get_mut("monthlyTransfers").and_then(|v| v.as_array_mut()) {
                for mt in mts.iter_mut() {
                    if !as_bool(mt, "manuallySatisfied") {
                        mt["satisfied"] = json!(false);
                    }
                }
            }
            logic::check_auto_satisfaction(&mut st);
            save_and_sync(&pid, &mut st, &cfg)?;
            bg_refresh_mobile_exports(cfg.clone());
            Ok(updated)
        }
        "deleteTransaction" => {
            let tid = arg_str(args, 0);
            let mut st = store::load_store(&pid);
            sync::record_tombstone(&mut st, "transactions", &tid);
            if let Some(arr) = st.get_mut("transactions").and_then(|v| v.as_array_mut()) {
                arr.retain(|t| as_str(t, "id") != tid);
            }
            logic::check_auto_satisfaction(&mut st);
            save_and_sync(&pid, &mut st, &cfg)?;
            bg_refresh_mobile_exports(cfg.clone());
            Ok(json!(true))
        }

        // --- Monthly Transfers ---
        "getAllMonthlyTransfers" => Ok(store::load_store(&pid)["monthlyTransfers"].clone()),
        "createMonthlyTransfer" => {
            let mut tr = arg(args, 0).cloned().unwrap_or_else(|| json!({}));
            let ts = now_iso();
            if let Some(m) = tr.as_object_mut() {
                m.insert("id".to_string(), json!(format!("mt_{}", now_millis())));
                m.insert("createdAt".to_string(), json!(ts));
                m.insert("updatedAt".to_string(), json!(ts));
                m.insert("satisfied".to_string(), json!(false));
                m.insert("lastSatisfied".to_string(), Value::Null);
            }
            let mut st = store::load_store(&pid);
            st["monthlyTransfers"].as_array_mut().unwrap().push(tr.clone());
            save_and_sync(&pid, &mut st, &cfg)?;
            bg_refresh_mobile_exports(cfg.clone());
            Ok(tr)
        }
        "updateMonthlyTransfer" => {
            let updated = arg(args, 0).cloned().unwrap_or_else(|| json!({}));
            let mid = as_str(&updated, "id").to_string();
            let mut st = store::load_store(&pid);
            let mut out = updated.clone();
            if let Some(arr) = st.get_mut("monthlyTransfers").and_then(|v| v.as_array_mut()) {
                for t in arr.iter_mut() {
                    if as_str(t, "id") == mid {
                        if let (Some(tm), Some(um)) = (t.as_object_mut(), updated.as_object()) {
                            for (k, v) in um { tm.insert(k.clone(), v.clone()); }
                            tm.insert("updatedAt".to_string(), json!(now_iso()));
                        }
                        out = t.clone();
                        break;
                    }
                }
            }
            save_and_sync(&pid, &mut st, &cfg)?;
            bg_refresh_mobile_exports(cfg.clone());
            Ok(out)
        }
        "deleteMonthlyTransfer" => {
            let mid = arg_str(args, 0);
            let mut st = store::load_store(&pid);
            sync::record_tombstone(&mut st, "monthlyTransfers", &mid);
            if let Some(arr) = st.get_mut("monthlyTransfers").and_then(|v| v.as_array_mut()) {
                arr.retain(|t| as_str(t, "id") != mid);
            }
            save_and_sync(&pid, &mut st, &cfg)?;
            bg_refresh_mobile_exports(cfg.clone());
            Ok(json!(true))
        }

        // --- Auto Satisfaction ---
        "checkAutoSatisfaction" => {
            let mut st = store::load_store(&pid);
            logic::check_auto_satisfaction(&mut st);
            save_and_sync(&pid, &mut st, &cfg)?;
            Ok(json!("Current-cycle satisfaction checked"))
        }
        "resetFeeSatisfaction" => {
            let mut st = store::load_store(&pid);
            if let Some(arr) = st.get_mut("accounts").and_then(|v| v.as_array_mut()) {
                for acc in arr.iter_mut() {
                    acc["feeSatisfied"] = json!(false);
                    acc["feeSatisfiedDate"] = Value::Null;
                    acc["feeSatisfiedPeriod"] = Value::Null;
                    acc["feeManuallySatisfied"] = json!(false);
                    acc["directDepositSatisfied"] = json!(false);
                    acc["directDepositSatisfiedDate"] = Value::Null;
                    acc["directDepositManuallySatisfied"] = json!(false);
                    stamp_updated(acc);
                }
            }
            save_and_sync(&pid, &mut st, &cfg)?;
            Ok(json!("Fees and Direct Deposit satisfaction reset"))
        }

        // --- Planning Entries ---
        "getAllPlanningEntries" => Ok(store::load_store(&pid)["planningEntries"].clone()),
        "createPlanningEntry" => {
            let mut e = arg(args, 0).cloned().unwrap_or_else(|| json!({}));
            let ts = now_iso();
            if let Some(m) = e.as_object_mut() {
                m.insert("id".to_string(), json!(format!("plan_{}", now_millis())));
                m.insert("createdAt".to_string(), json!(ts));
                m.insert("updatedAt".to_string(), json!(ts));
            }
            let mut st = store::load_store(&pid);
            st["planningEntries"].as_array_mut().unwrap().push(e.clone());
            save_and_sync(&pid, &mut st, &cfg)?;
            bg_refresh_mobile_exports(cfg.clone());
            Ok(e)
        }
        "updatePlanningEntry" => {
            let mut updated = arg(args, 0).cloned().unwrap_or_else(|| json!({}));
            stamp_updated(&mut updated);
            let eid = as_str(&updated, "id").to_string();
            let mut st = store::load_store(&pid);
            if let Some(arr) = st.get_mut("planningEntries").and_then(|v| v.as_array_mut()) {
                for e in arr.iter_mut() {
                    if as_str(e, "id") == eid {
                        *e = updated.clone();
                        break;
                    }
                }
            }
            save_and_sync(&pid, &mut st, &cfg)?;
            bg_refresh_mobile_exports(cfg.clone());
            Ok(updated)
        }
        "deletePlanningEntry" => {
            let eid = arg_str(args, 0);
            let mut st = store::load_store(&pid);
            sync::record_tombstone(&mut st, "planningEntries", &eid);
            if let Some(arr) = st.get_mut("planningEntries").and_then(|v| v.as_array_mut()) {
                arr.retain(|e| as_str(e, "id") != eid);
            }
            save_and_sync(&pid, &mut st, &cfg)?;
            bg_refresh_mobile_exports(cfg.clone());
            Ok(json!(true))
        }

        // --- Settings / Theme / View Mode ---
        "getUpcomingDaysThreshold" => {
            let st = store::load_store(&pid);
            Ok(json!(st["settings"].get("upcomingDaysThreshold").and_then(|x| x.as_i64()).unwrap_or(10)))
        }
        "saveUpcomingDaysThreshold" => {
            let mut st = store::load_store(&pid);
            let days = arg(args, 0).and_then(|x| x.as_i64().or_else(|| x.as_str().and_then(|s| s.parse().ok()))).unwrap_or(10);
            st["settings"]["upcomingDaysThreshold"] = json!(days);
            st["settingsUpdatedAt"] = json!(now_iso());
            save_and_sync(&pid, &mut st, &cfg)?;
            Ok(Value::Null)
        }
        "getShowDismissedInUpcoming" => {
            let st = store::load_store(&pid);
            Ok(json!(st["settings"].get("showDismissedInUpcoming").and_then(|x| x.as_bool()).unwrap_or(true)))
        }
        "saveShowDismissedInUpcoming" => {
            let mut st = store::load_store(&pid);
            let show = arg(args, 0).and_then(|x| x.as_bool()).unwrap_or(true);
            st["settings"]["showDismissedInUpcoming"] = json!(show);
            st["settingsUpdatedAt"] = json!(now_iso());
            save_and_sync(&pid, &mut st, &cfg)?;
            Ok(Value::Null)
        }
        "getHideEmptyFeeRequirements" => {
            let st = store::load_store(&pid);
            Ok(json!(st["settings"].get("hideEmptyFeeRequirements").and_then(|x| x.as_bool()).unwrap_or(false)))
        }
        "saveHideEmptyFeeRequirements" => {
            let mut st = store::load_store(&pid);
            let hide = arg(args, 0).and_then(|x| x.as_bool()).unwrap_or(false);
            st["settings"]["hideEmptyFeeRequirements"] = json!(hide);
            st["settingsUpdatedAt"] = json!(now_iso());
            save_and_sync(&pid, &mut st, &cfg)?;
            Ok(Value::Null)
        }
        "getInterventionColors" => Ok(store::load_store(&pid)["interventionColors"].clone()),
        "saveInterventionColors" => {
            let mut st = store::load_store(&pid);
            st["interventionColors"] = arg(args, 0).cloned().unwrap_or_else(|| json!({}));
            st["colorsUpdatedAt"] = json!(now_iso());
            save_and_sync(&pid, &mut st, &cfg)?;
            Ok(json!(true))
        }
        "getThemeSettings" => Ok(store::load_store(&pid)["themeSettings"].clone()),
        "saveThemeSettings" => {
            let mut st = store::load_store(&pid);
            st["themeSettings"] = arg(args, 0).cloned().unwrap_or_else(|| json!({}));
            st["themeUpdatedAt"] = json!(now_iso());
            save_and_sync(&pid, &mut st, &cfg)?;
            Ok(json!(true))
        }
        "getUpcomingInterventionsData" => {
            let st = store::load_store(&pid);
            Ok(json!({
                "threshold": st["settings"].get("upcomingDaysThreshold").and_then(|x| x.as_i64()).unwrap_or(10),
                "showDismissed": st["settings"].get("showDismissedInUpcoming").and_then(|x| x.as_bool()).unwrap_or(true),
                "hideEmptyFeeRequirements": st["settings"].get("hideEmptyFeeRequirements").and_then(|x| x.as_bool()).unwrap_or(false),
                "interventionColors": st["interventionColors"],
                "theme": st["themeSettings"]
            }))
        }
        "bvGetWebsiteName" => {
            let st = store::load_store(&pid);
            let nm = st["settings"].get("bvWebsiteName").and_then(|x| x.as_str()).unwrap_or("BonusVault").trim();
            Ok(json!(if nm.is_empty() { "BonusVault" } else { nm }))
        }
        "bvSaveWebsiteName" => {
            let clean = arg_str(args, 0).split_whitespace().collect::<Vec<_>>().join(" ");
            if clean.is_empty() || clean.chars().count() > 45 {
                return Err("Website name must be 1–45 characters.".to_string());
            }
            let mut st = store::load_store(&pid);
            st["settings"]["bvWebsiteName"] = json!(clean);
            st["settingsUpdatedAt"] = json!(now_iso());
            save_and_sync(&pid, &mut st, &cfg)?;
            Ok(json!({ "name": clean }))
        }
        "getBonusVaultViewMode" => {
            let st = store::load_store(&pid);
            let m = st["settings"].get("bonusVaultViewMode").and_then(|x| x.as_str()).unwrap_or("simple");
            Ok(json!(if m == "advanced" { "advanced" } else { "simple" }))
        }
        "saveBonusVaultViewMode" => {
            let mode = arg_str(args, 0);
            if mode != "simple" && mode != "advanced" {
                return Err("Invalid viewing mode".to_string());
            }
            let mut st = store::load_store(&pid);
            st["settings"]["bonusVaultViewMode"] = json!(mode);
            st["settingsUpdatedAt"] = json!(now_iso());
            save_and_sync(&pid, &mut st, &cfg)?;
            Ok(json!(mode))
        }
        "bvGetTutorialState" => {
            let st = store::load_store(&pid);
            let completed = st["settings"]
                .get("bvTutorialCompleted")
                .and_then(|x| x.as_bool())
                .unwrap_or(false);
            Ok(json!({
                "completed": completed,
                "onboardingCompleted": cfg.onboarding_completed,
            }))
        }
        "bvGetUpdateSettings" => Ok(json!({
            "mode": cfg.auto_update_mode.clone().unwrap_or_default(),
            "hasChosen": cfg.auto_update_mode.is_some(),
            "currentVersion": app.package_info().version.to_string(),
        })),
        "bvSetUpdateSettings" => {
            let mode = arg_str(args, 0).trim().to_lowercase();
            let normalized = if mode == "manual" { "manual" } else { "auto" };
            let mut next_cfg = cfg.clone();
            next_cfg.auto_update_mode = Some(normalized.to_string());
            store::save_config(&next_cfg)?;
            Ok(json!({
                "ok": true,
                "mode": normalized,
                "hasChosen": true,
            }))
        }
        "bvSetTutorialCompleted" => {
            let done = arg(args, 0).and_then(|x| x.as_bool()).unwrap_or(true);
            let mut st = store::load_store(&pid);
            st["settings"]["bvTutorialCompleted"] = json!(done);
            st["settingsUpdatedAt"] = json!(now_iso());
            save_and_sync(&pid, &mut st, &cfg)?;
            Ok(json!({ "completed": done }))
        }

        // --- Income Entries & Archive ---
        "getBonusVaultIncomeEntries" => {
            let st = store::load_store(&pid);
            Ok(json!({ "entries": st["incomeEntries"], "assignedIds": 0 }))
        }
        "saveBonusVaultIncomeEntry" => {
            let e = arg(args, 0).cloned().unwrap_or_else(|| json!({}));
            let mut st = store::load_store(&pid);
            let eid = {
                let id = as_str(&e, "id").trim();
                if id.is_empty() { format!("bvi_{}", Uuid::new_v4()) } else { id.to_string() }
            };
            let amt = as_f64(&e, "amount");
            let status = {
                let s = as_str(&e, "status");
                if s.is_empty() { "Expected" } else { s }
            };
            let tab = {
                let t = as_str(&e, "tab");
                if t.is_empty() { "Bonuses & Referrals" } else { t }
            };
            let cat = {
                let c = as_str(&e, "category");
                if c.is_empty() { "Bank bonus" } else { c }
            };
            let tf = {
                let f = as_str(&e, "taxForm");
                if f.is_empty() { "Unknown" } else { f }
            };
            let tax_year = {
                let y = as_i64(&e, "taxYear");
                if y > 1900 { y } else { chrono::Local::now().format("%Y").to_string().parse().unwrap_or(2026) }
            };
            let ts = now_iso();
            let mut rec = json!({
                "id": eid,
                "transactionId": as_str(&e, "transactionId").trim(),
                "tab": tab,
                "bank": as_str(&e, "bank").trim(),
                "category": cat,
                "amount": amt,
                "taxForm": tf,
                "taxYear": tax_year,
                "status": status,
                "notes": as_str(&e, "notes"),
                "accountId": as_str(&e, "accountId").trim(),
                "receivedDate": as_str(&e, "receivedDate"),
                "expectedDate": if status == "Received" { "" } else { as_str(&e, "expectedDate") },
                "countedIncome": if status == "Received" { amt } else { 0.0 },
                "origin": "Desktop App",
                "lastEditedVia": "Desktop App",
                "lastEditedAt": ts,
                "updatedAt": ts
            });
            let entries = st["incomeEntries"].as_array_mut().unwrap();
            if let Some(existing) = entries.iter_mut().find(|x| as_str(x, "id") == eid) {
                let orig = as_str(existing, "origin");
                if !orig.is_empty() { rec["origin"] = json!(orig); }
                *existing = rec.clone();
            } else {
                entries.push(rec);
            }
            save_and_sync(&pid, &mut st, &cfg)?;
            bg_refresh_mobile_exports(cfg.clone());
            Ok(json!({ "id": eid, "message": format!("Saved to {tab}") }))
        }
        "deleteBonusVaultIncomeEntry" => {
            let eid = arg_str(args, 0);
            let mut st = store::load_store(&pid);
            let found = st["incomeEntries"]
                .as_array()
                .and_then(|a| a.iter().find(|x| as_str(x, "id") == eid))
                .cloned()
                .ok_or_else(|| "Entry not found".to_string())?;
            sync::record_tombstone(&mut st, "incomeEntries", &eid);
            st["incomeEntries"].as_array_mut().unwrap().retain(|x| as_str(x, "id") != eid);
            let mut arch_rec = found;
            arch_rec["deletedAt"] = json!(local_hm());
            arch_rec["updatedAt"] = json!(now_iso());
            st["incomeArchive"].as_array_mut().unwrap().push(arch_rec);
            save_and_sync(&pid, &mut st, &cfg)?;
            bg_refresh_mobile_exports(cfg.clone());
            Ok(json!({ "message": "Income event moved to Income Archive." }))
        }
        "bvIncomeArchiveList" => Ok(store::load_store(&pid)["incomeArchive"].clone()),
        "restoreBonusVaultIncomeEntry" => {
            let eid = arg_str(args, 0);
            let mut st = store::load_store(&pid);
            let found = st["incomeArchive"]
                .as_array()
                .and_then(|a| a.iter().find(|x| as_str(x, "id") == eid))
                .cloned()
                .ok_or_else(|| "Archive entry not found".to_string())?;
            sync::record_tombstone(&mut st, "incomeArchive", &eid);
            st["incomeArchive"].as_array_mut().unwrap().retain(|x| as_str(x, "id") != eid);
            let mut restored = found;
            if let Some(m) = restored.as_object_mut() {
                m.remove("deletedAt");
                m.insert("updatedAt".to_string(), json!(now_iso()));
            }
            let tab = {
                let t = as_str(&restored, "tab");
                if t.is_empty() { "Bonuses & Referrals".to_string() } else { t.to_string() }
            };
            st["incomeEntries"].as_array_mut().unwrap().push(restored);
            save_and_sync(&pid, &mut st, &cfg)?;
            bg_refresh_mobile_exports(cfg.clone());
            Ok(json!({ "message": format!("Restored income event to {tab}") }))
        }

        // --- Portal Offers ---
        "getAllPortalOffers" => Ok(store::load_store(&pid)["portalOffers"].clone()),
        "saveBonusVaultPortalOffer" => {
            let x = arg(args, 0).cloned().unwrap_or_else(|| json!({}));
            let mut st = store::load_store(&pid);
            let oid = {
                let i = as_str(&x, "id").trim();
                if i.is_empty() { format!("portal_{}", Uuid::new_v4()) } else { i.to_string() }
            };
            let status = { let s = as_str(&x, "status"); if s.is_empty() { "Expected" } else { s } };
            let category = { let c = as_str(&x, "category"); if c.is_empty() { "Portal bonus" } else { c } };
            let tax_form = { let f = as_str(&x, "taxForm"); if f.is_empty() { "Unknown" } else { f } };
            let mut rec = json!({
                "id": oid,
                "portal": as_str(&x, "portal").trim(),
                "bankOffer": as_str(&x, "bankOffer").trim(),
                "accountId": as_str(&x, "accountId").trim(),
                "amount": as_f64(&x, "amount"),
                "status": status,
                "startedDate": as_str(&x, "startedDate"),
                "expectedDate": as_str(&x, "expectedDate"),
                "receivedDate": as_str(&x, "receivedDate"),
                "category": category,
                "taxForm": tax_form,
                "terms": as_str(&x, "terms"),
                "notes": as_str(&x, "notes"),
                "url": as_str(&x, "url"),
                "incomeEntryId": as_str(&x, "incomeEntryId"),
                "updatedAt": now_iso()
            });
            let offers = st["portalOffers"].as_array_mut().unwrap();
            if let Some(existing) = offers.iter_mut().find(|o| as_str(o, "id") == oid) {
                let prev_inc = as_str(existing, "incomeEntryId");
                if !prev_inc.is_empty() && as_str(&rec, "incomeEntryId").is_empty() {
                    rec["incomeEntryId"] = json!(prev_inc);
                }
                *existing = rec.clone();
            } else {
                offers.push(rec.clone());
            }
            save_and_sync(&pid, &mut st, &cfg)?;
            let _ = mobile_export::sync_mobile_thumbs(&store::load_profiles_meta());
            bg_refresh_mobile_exports(cfg.clone());
            Ok(rec)
        }
        "deleteBonusVaultPortalOffer" => {
            let oid = arg_str(args, 0);
            let mut st = store::load_store(&pid);
            let found = st["portalOffers"]
                .as_array()
                .and_then(|a| a.iter().find(|o| as_str(o, "id") == oid))
                .cloned()
                .ok_or_else(|| "Offer not found".to_string())?;
            sync::record_tombstone(&mut st, "portalOffers", &oid);
            st["portalOffers"].as_array_mut().unwrap().retain(|o| as_str(o, "id") != oid);
            let mut arch = found;
            arch["deletedAt"] = json!(now_iso());
            arch["updatedAt"] = json!(now_iso());
            st["portalOffersArchive"].as_array_mut().unwrap().push(arch);
            save_and_sync(&pid, &mut st, &cfg)?;
            bg_refresh_mobile_exports(cfg.clone());
            Ok(json!({ "ok": true }))
        }
        "linkBonusVaultPortalIncome" => {
            let offer_id = arg_str(args, 0);
            let entry_id = arg_str(args, 1);
            let mut st = store::load_store(&pid);
            if let Some(arr) = st.get_mut("portalOffers").and_then(|v| v.as_array_mut()) {
                for o in arr.iter_mut() {
                    if as_str(o, "id") == offer_id {
                        o["incomeEntryId"] = json!(entry_id);
                        stamp_updated(o);
                    }
                }
            }
            if let Some(arr) = st.get_mut("incomeEntries").and_then(|v| v.as_array_mut()) {
                for e in arr.iter_mut() {
                    if as_str(e, "id") == entry_id {
                        e["accountId"] = json!(offer_id);
                        stamp_updated(e);
                    }
                }
            }
            save_and_sync(&pid, &mut st, &cfg)?;
            Ok(json!({ "ok": true }))
        }
        "convertLegacyAccountToPortal" => {
            let acc_id = arg_str(args, 0);
            let portal = arg_str(args, 1);
            let bank_offer = arg_str(args, 2);
            let mut st = store::load_store(&pid);
            let acc_snap = st["accounts"]
                .as_array()
                .and_then(|a| a.iter().find(|x| as_str(x, "id") == acc_id))
                .cloned()
                .ok_or_else(|| "Legacy account not found".to_string())?;
            let oid = format!("portal_{}", Uuid::new_v4());
            let amt = {
                let o = as_f64(&acc_snap, "otherTaxable");
                if o > 0.0 { o } else { as_f64(&acc_snap, "promoBonus") }
            };
            let offer = json!({
                "id": oid,
                "portal": portal,
                "bankOffer": bank_offer,
                "amount": amt,
                "status": if as_bool(&acc_snap, "bonusReceived") { "Received" } else { "Expected" },
                "startedDate": as_str(&acc_snap, "openDate"),
                "expectedDate": as_str(&acc_snap, "expectedBonusDate"),
                "receivedDate": as_str(&acc_snap, "bonusReceivedDate"),
                "category": "Portal bonus",
                "taxForm": "Unknown",
                "notes": format!("{} [Imported from legacy {acc_id}]", as_str(&acc_snap, "notes")),
                "updatedAt": now_iso()
            });
            st["portalOffers"].as_array_mut().unwrap().push(offer.clone());
            if let Some(arr) = st.get_mut("accounts").and_then(|v| v.as_array_mut()) {
                for a in arr.iter_mut() {
                    if as_str(a, "id") == acc_id {
                        a["portalOfferId"] = json!(oid);
                        a["recordKind"] = json!("legacyPortal");
                        stamp_updated(a);
                    }
                }
            }
            save_and_sync(&pid, &mut st, &cfg)?;
            Ok(offer)
        }

        // --- Inbox / Screenshots (Pure-Rust Cross-Platform) ---
        "bvInboxList" => {
            let roots = sync::pending_roots(&cfg);
            let mut errs = Vec::new();
            let _ = sync::import_pending_screenshots(&roots, &mut errs);
            let st = store::load_store(&pid);
            let tdir = store::profile_thumb_dir(&pid);
            let mut out = Vec::new();
            if let Some(items) = st.get("inbox").and_then(|v| v.as_array()) {
                for it in items {
                    let raw_fn = as_str(it, "filename");
                    if raw_fn.is_empty() {
                        continue;
                    }
                    let fname = safe_filename(raw_fn);
                    let tname = {
                        let t = as_str(it, "thumbName");
                        if !t.is_empty() {
                            safe_filename(t)
                        } else {
                            let stem = Path::new(&fname)
                                .file_stem()
                                .and_then(|s| s.to_str())
                                .unwrap_or("thumb");
                            format!("{stem}.jpg")
                        }
                    };
                    if !tdir.join(&tname).is_file() {
                        continue;
                    }
                    let url = format!("{}/thumb/{}/{}", img_base_url(), pid, tname);
                    let captured = {
                        let c = as_str(it, "capturedAt");
                        if c.is_empty() { as_str(it, "createdAt") } else { c }
                    };
                    let orig_name = { let o = as_str(it, "originalName"); if o.is_empty() { &fname } else { o } };
                    let date_source = { let d = as_str(it, "dateSource"); if d.is_empty() { "import" } else { d } };
                    out.push(json!({
                        "id": as_str(it, "id"),
                        "filename": fname,
                        "thumbName": tname,
                        "originalName": orig_name,
                        "note": as_str(it, "note"),
                        "done": as_bool(it, "done"),
                        "doneAt": as_str(it, "doneAt"),
                        "createdAt": as_str(it, "createdAt"),
                        "capturedAt": captured,
                        "dateSource": date_source,
                        "accountIds": it.get("accountIds").cloned().unwrap_or_else(|| json!([])),
                        "storage": "preview",
                        "isLocalFull": true,
                        "fullBytes": 0,
                        "dataUrl": url,
                        "fullUrl": url
                    }));
                }
            }
            out.sort_by(|a, b| {
                as_str(b, "capturedAt").cmp(as_str(a, "capturedAt"))
            });
            Ok(Value::Array(out))
        }
        "bvInboxSave" => {
            let item = arg(args, 0).cloned().unwrap_or_else(|| json!({}));
            let data_url = as_str(&item, "dataUrl");
            if !data_url.starts_with("data:") {
                return Err("Invalid image data.".to_string());
            }
            let (header, b64_data) = data_url
                .split_once(',')
                .ok_or_else(|| "Malformed data URL.".to_string())?;
            let mime = header
                .split(';')
                .next()
                .unwrap_or("image/png")
                .trim_start_matches("data:");
            let ext = match mime {
                "image/jpeg" => "jpg",
                "image/webp" => "webp",
                "image/gif" => "gif",
                "image/heic" => "heic",
                _ => "png",
            };
            let raw = base64::engine::general_purpose::STANDARD
                .decode(b64_data.trim())
                .map_err(|e| format!("base64 decode failed: {e}"))?;
            let fhash = media::sha256_bytes(&raw);
            let iid = format!("inb_{}_{}", now_millis(), &Uuid::new_v4().simple().to_string()[..6]);
            let thumb_name = format!("{iid}.jpg");
            let thumb_path = store::profile_thumb_dir(&pid).join(&thumb_name);
            let explicit_dt = as_str(&item, "capturedAt").trim().to_string();
            let exif_dt = if explicit_dt.is_empty() {
                media::extract_exif_captured_at(&raw, None)
            } else {
                String::new()
            };
            media::write_thumbnail(&raw, &thumb_path, ext)?;
            let imported_at = local_hm();
            let ts = now_iso();
            let acc_ids: Vec<String> = item
                .get("accountIds")
                .and_then(|v| v.as_array())
                .map(|arr| {
                    let mut seen = HashSet::new();
                    arr.iter()
                        .filter_map(|x| x.as_str())
                        .filter(|s| !s.is_empty() && seen.insert(s.to_string()))
                        .map(String::from)
                        .collect()
                })
                .unwrap_or_default();
            let orig_name = { let o = as_str(&item, "originalName"); if o.is_empty() { &thumb_name } else { o } };
            let rec = json!({
                "id": iid,
                "filename": thumb_name,
                "originalName": orig_name,
                "mime": "image/jpeg",
                "sha256": fhash,
                "storage": "preview",
                "thumbName": thumb_name,
                "note": as_str(&item, "note"),
                "done": as_bool(&item, "done"),
                "accountIds": acc_ids,
                "capturedAt": if !explicit_dt.is_empty() { explicit_dt.clone() } else if !exif_dt.is_empty() { exif_dt.clone() } else { imported_at.clone() },
                "dateSource": if !explicit_dt.is_empty() { "manual" } else if !exif_dt.is_empty() { "exif" } else { "import" },
                "createdAt": imported_at,
                "updatedAt": ts
            });
            let mut st = store::load_store(&pid);
            st["inbox"].as_array_mut().unwrap().insert(0, rec.clone());
            save_and_sync(&pid, &mut st, &cfg)?;
            let _ = mobile_export::sync_mobile_thumbs(&store::load_profiles_meta());
            bg_refresh_mobile_exports(cfg.clone());
            Ok(rec)
        }
        "bvInboxEnsureFull" => {
            let iid = arg_str(args, 0);
            let st = store::load_store(&pid);
            let target = st["inbox"]
                .as_array()
                .and_then(|a| a.iter().find(|x| as_str(x, "id") == iid));
            let Some(t) = target else {
                return Ok(json!({ "status": "error", "message": "Screenshot not found" }));
            };
            let tname = safe_filename({
                let tn = as_str(t, "thumbName");
                if tn.is_empty() { as_str(t, "filename") } else { tn }
            });
            let p = store::profile_thumb_dir(&pid).join(&tname);
            if !p.is_file() {
                return Ok(json!({ "status": "error", "message": "Preview file not found" }));
            }
            Ok(json!({
                "status": "ready",
                "fullUrl": format!("{}/thumb/{}/{}", img_base_url(), pid, tname),
                "size": media::disk_bytes(&p),
                "storage": "preview"
            }))
        }
        "bvInboxStorageStats" => {
            let meta = store::load_profiles_meta();
            let mut total_count = 0usize;
            let mut thumb_bytes = 0u64;
            let mut all_count = 0usize;
            let mut all_bytes = 0u64;
            if let Some(profiles) = meta.get("profiles").and_then(|v| v.as_array()) {
                for p in profiles {
                    let ppid = safe_profile_id(as_str(p, "id"));
                    let st = store::load_store(&ppid);
                    if let Some(items) = st.get("inbox").and_then(|v| v.as_array()) {
                        for it in items {
                            let tn = safe_filename({
                                let t = as_str(it, "thumbName");
                                if t.is_empty() { as_str(it, "filename") } else { t }
                            });
                            let tb = media::disk_bytes(&store::profile_thumb_dir(&ppid).join(&tn));
                            all_bytes += tb;
                            all_count += 1;
                            if ppid == pid {
                                thumb_bytes += tb;
                                total_count += 1;
                            }
                        }
                    }
                }
            }
            Ok(json!({
                "cachedBytes": 0,
                "cachedCount": 0,
                "thumbBytes": thumb_bytes,
                "totalCount": total_count,
                "evictedCount": 0,
                "allProfilesCachedBytes": 0,
                "allProfilesCachedCount": 0,
                "allProfilesThumbBytes": all_bytes,
                "allProfilesTotalCount": all_count,
                "mediaTrashCount": 0
            }))
        }
        "bvOpenStorageFolder" => {
            let key = arg_str(args, 0);
            let st = store::load_store(&pid);
            let target = match key.as_str() {
                "local_previews" => Some(store::local_thumbs_root()),
                "icloud_root" | "sync_root" => store::active_sync_root(&cfg),
                "scriptable_thumbs" => store::scriptable_docs_dir().map(|d| d.join("BonusVault-thumbs")),
                "csv_sheets" => Some(store::active_sheets_dir(Some(&st), &cfg)),
                "data_dir" => Some(store::app_data_dir()),
                _ => None,
            };
            let Some(path) = target else {
                return Ok(json!({ "ok": false, "error": "Folder is not configured on this OS yet." }));
            };
            let _ = fs::create_dir_all(&path);
            calendar::open_folder(&path);
            Ok(json!({ "ok": true, "path": path.to_string_lossy().to_string() }))
        }
        "bvInboxEvictCache" => Ok(json!({
            "evicted": 0, "freedBytes": 0, "skippedUploading": 0,
            "allProfilesCachedBytes": 0, "allProfilesCachedCount": 0
        })),
        "bvInboxUpdateAccounts" => {
            let iid = arg_str(args, 0);
            let clean_ids: Vec<String> = arg(args, 1)
                .and_then(|v| v.as_array())
                .map(|arr| {
                    let mut seen = HashSet::new();
                    arr.iter()
                        .filter_map(|x| x.as_str())
                        .filter(|s| !s.is_empty() && seen.insert(s.to_string()))
                        .map(String::from)
                        .collect()
                })
                .unwrap_or_default();
            let mut st = store::load_store(&pid);
            if let Some(items) = st.get_mut("inbox").and_then(|v| v.as_array_mut()) {
                for it in items.iter_mut() {
                    if as_str(it, "id") == iid {
                        it["accountIds"] = json!(clean_ids);
                        stamp_updated(it);
                        save_and_sync(&pid, &mut st, &cfg)?;
                        return Ok(json!({ "ok": true, "id": iid, "accountIds": clean_ids }));
                    }
                }
            }
            Ok(json!({ "ok": false, "error": "Screenshot not found" }))
        }
        "bvInboxUpdateDate" => {
            let iid = arg_str(args, 0);
            let raw_dt = arg_str(args, 1).trim().replace('T', " ");
            let val: String = raw_dt.chars().take(16).collect();
            let mut st = store::load_store(&pid);
            if let Some(items) = st.get_mut("inbox").and_then(|v| v.as_array_mut()) {
                for it in items.iter_mut() {
                    if as_str(it, "id") == iid {
                        if val.is_empty() {
                            it["capturedAt"] = json!(as_str(it, "createdAt"));
                            it["dateSource"] = json!("import");
                        } else {
                            it["capturedAt"] = json!(val);
                            it["dateSource"] = json!("manual");
                        }
                        stamp_updated(it);
                        let cap = as_str(it, "capturedAt").to_string();
                        let src = as_str(it, "dateSource").to_string();
                        save_and_sync(&pid, &mut st, &cfg)?;
                        return Ok(json!({ "ok": true, "id": iid, "capturedAt": cap, "dateSource": src }));
                    }
                }
            }
            Ok(json!({ "ok": false, "error": "Screenshot not found" }))
        }
        "bvInboxCountsByAccount" => {
            let st = store::load_store(&pid);
            let mut counts: BTreeMap<String, usize> = BTreeMap::new();
            if let Some(items) = st.get("inbox").and_then(|v| v.as_array()) {
                for it in items {
                    if let Some(arr) = it.get("accountIds").and_then(|v| v.as_array()) {
                        for a in arr {
                            if let Some(id) = a.as_str() {
                                if !id.is_empty() {
                                    *counts.entry(id.to_string()).or_insert(0) += 1;
                                }
                            }
                        }
                    }
                }
            }
            Ok(serde_json::to_value(counts).unwrap_or_else(|_| json!({})))
        }
        "bvInboxToggleDone" => {
            let iid = arg_str(args, 0);
            let done = arg(args, 1).and_then(|x| x.as_bool()).unwrap_or(false);
            let mut st = store::load_store(&pid);
            if let Some(items) = st.get_mut("inbox").and_then(|v| v.as_array_mut()) {
                for it in items.iter_mut() {
                    if as_str(it, "id") == iid {
                        it["done"] = json!(done);
                        it["doneAt"] = json!(if done { local_hm() } else { String::new() });
                        stamp_updated(it);
                        break;
                    }
                }
            }
            save_and_sync(&pid, &mut st, &cfg)?;
            Ok(json!({ "ok": true }))
        }
        "bvInboxUpdateNote" => {
            let iid = arg_str(args, 0);
            let note = arg_str(args, 1);
            let mut st = store::load_store(&pid);
            if let Some(items) = st.get_mut("inbox").and_then(|v| v.as_array_mut()) {
                for it in items.iter_mut() {
                    if as_str(it, "id") == iid {
                        it["note"] = json!(note);
                        stamp_updated(it);
                        break;
                    }
                }
            }
            save_and_sync(&pid, &mut st, &cfg)?;
            Ok(json!({ "ok": true }))
        }
        "bvInboxDelete" => {
            let iid = arg_str(args, 0);
            let mut st = store::load_store(&pid);
            let found = st["inbox"]
                .as_array()
                .and_then(|a| a.iter().find(|x| as_str(x, "id") == iid))
                .cloned();
            let Some(target) = found else {
                return Ok(json!({ "ok": false, "error": "Screenshot not found" }));
            };
            let tname = safe_filename({
                let t = as_str(&target, "thumbName");
                if t.is_empty() { as_str(&target, "filename") } else { t }
            });
            let src = store::profile_thumb_dir(&pid).join(&tname);
            let mut trash_rec = target;
            trash_rec["deletedAt"] = json!(local_hm());
            if src.is_file() {
                let ttdir = store::profile_thumb_trash_dir(&pid);
                let _ = fs::create_dir_all(&ttdir);
                let ttname = format!("{}_{tname}", chrono::Utc::now().timestamp());
                if fs::rename(&src, ttdir.join(&ttname)).is_ok() {
                    trash_rec["trashedThumbName"] = json!(ttname);
                }
            }
            sync::record_tombstone(&mut st, "inbox", &iid);
            st["inbox"].as_array_mut().unwrap().retain(|x| as_str(x, "id") != iid);
            if !st.get("inbox_trash").map(|v| v.is_array()).unwrap_or(false) {
                st["inbox_trash"] = json!([]);
            }
            st["inbox_trash"].as_array_mut().unwrap().insert(0, trash_rec);
            st["inbox_trash"].as_array_mut().unwrap().truncate(50);
            save_and_sync(&pid, &mut st, &cfg)?;
            bg_refresh_mobile_exports(cfg.clone());
            Ok(json!({ "ok": true, "id": iid }))
        }
        "bvInboxRestore" => {
            let iid = arg_str(args, 0);
            let mut st = store::load_store(&pid);
            let found = st["inbox_trash"]
                .as_array()
                .and_then(|a| a.iter().find(|x| as_str(x, "id") == iid))
                .cloned();
            let Some(target) = found else {
                return Ok(json!({ "ok": false, "error": "Screenshot not found in trash" }));
            };
            let ttname = safe_filename(as_str(&target, "trashedThumbName"));
            let orig_tname = safe_filename({
                let t = as_str(&target, "thumbName");
                if t.is_empty() { as_str(&target, "filename") } else { t }
            });
            if !ttname.is_empty() && ttname != "file" {
                let src = store::profile_thumb_trash_dir(&pid).join(&ttname);
                let dst_dir = store::profile_thumb_dir(&pid);
                if src.is_file() {
                    let _ = fs::create_dir_all(&dst_dir);
                    let _ = fs::rename(&src, dst_dir.join(&orig_tname));
                }
            }
            let mut restored = target;
            if let Some(m) = restored.as_object_mut() {
                m.remove("deletedAt");
                m.remove("trashedStorage");
                m.remove("trashedFullName");
                m.remove("trashedThumbName");
                m.insert("updatedAt".to_string(), json!(now_iso()));
            }
            st["inbox"].as_array_mut().unwrap().insert(0, restored);
            st["inbox_trash"].as_array_mut().unwrap().retain(|x| as_str(x, "id") != iid);
            save_and_sync(&pid, &mut st, &cfg)?;
            bg_refresh_mobile_exports(cfg.clone());
            Ok(json!({ "ok": true, "id": iid }))
        }

        // --- Sync Polling ---
        "bvPollSyncNow" => {
            let (edits, shots, waiting, errs) = sync::pull_and_merge_all(&cfg);
            if shots > 0 {
                let _ = mobile_export::sync_mobile_thumbs(&store::load_profiles_meta());
            }
            if edits > 0 || shots > 0 {
                bg_refresh_mobile_exports(cfg.clone());
            }
            Ok(json!({
                "ok": true,
                "changed": (edits + shots) > 0,
                "edits": edits,
                "shots": shots,
                "icloudWaiting": waiting,
                "lastCheck": chrono::Local::now().format("%H:%M:%S").to_string(),
                "error": errs.join("; ")
            }))
        }
        "bvSyncAllNow" => {
            let (edits, shots, _waiting, errs) = sync::pull_and_merge_all(&cfg);
            let _ = sync::push_to_sync_folder(&cfg);
            let _ = mobile_export::export_offline_app(&cfg);
            let _ = mobile_export::export_static_snapshot(&cfg);
            Ok(json!({
                "ok": errs.is_empty(),
                "editsApplied": edits,
                "screenshotsImported": shots,
                "message": format!("Synced ({edits} edit(s), {shots} screenshot(s))")
            }))
        }

        // --- Calendar Integrations (macOS Apple Cal + .ics + Google Calendar Links + CalDAV) ---
        "bvGetCalendarInfo" => {
            let st = store::load_store(&pid);
            let meta = store::load_profiles_meta();
            let multi = meta.get("profiles").and_then(|v| v.as_array()).map(|a| a.len() > 1).unwrap_or(false);
            let pname = store::active_profile_name();
            let events = calendar::collect_events(&st, if multi { Some(pname.as_str()) } else { None });
            let custom_count = st.get("customCalendarEvents").and_then(|v| v.as_array()).map(|a| a.len()).unwrap_or(0);
            let cal_name = store::active_calendar_name();
            let ics_path = store::profile_ics_file(&pid);
            Ok(json!({
                "os": std::env::consts::OS,
                "appleCalendarSupported": cfg!(target_os = "macos"),
                "calendarName": cal_name,
                "icsPath": ics_path.to_string_lossy().to_string(),
                "googleImportUrl": calendar::GOOGLE_CALENDAR_IMPORT_URL,
                "eventCount": events.len(),
                "customEventCount": custom_count,
                "caldavEnabled": cfg.caldav_enabled,
                "caldavUrl": cfg.caldav_url,
                "caldavUsername": cfg.caldav_username,
                "hasCaldavPassword": !cfg.caldav_password.is_empty(),
                "events": events
            }))
        }
        "bvSyncAppleCalendar" => {
            let mut st = store::load_store(&pid);
            let meta = store::load_profiles_meta();
            let multi = meta.get("profiles").and_then(|v| v.as_array()).map(|a| a.len() > 1).unwrap_or(false);
            let pname = store::active_profile_name();
            let cal_name = store::active_calendar_name();
            let ics_path = store::profile_ics_file(&pid);
            let events = calendar::collect_events(&st, if multi { Some(pname.as_str()) } else { None });
            let existing_notes = st.get("calendarEventNotes").and_then(|v| v.as_object()).cloned().unwrap_or_default();
            let res = calendar::sync_apple_calendar_safe(&events, &cal_name, &existing_notes)?;
            let captured_n = calendar::merge_captured_custom_events(&mut st, &res.custom_events);
            let notes_n = calendar::merge_captured_user_notes(&mut st, &res.user_notes);
            if captured_n > 0 || notes_n > 0 {
                save_and_sync(&pid, &mut st, &cfg)?;
            }
            let custom_events = st.get("customCalendarEvents").and_then(|v| v.as_array()).cloned().unwrap_or_default();
            let user_notes = st.get("calendarEventNotes").and_then(|v| v.as_object()).cloned().unwrap_or_default();
            let ics_str = calendar::write_ics_with_custom(&events, &custom_events, &user_notes, &ics_path, &cal_name)?;
            let ts = chrono::Local::now().format("%-I:%M %p").to_string();
            let custom_note = if custom_events.is_empty() {
                String::new()
            } else {
                format!(" ({} custom event(s) preserved & synced)", custom_events.len())
            };
            Ok(json!({
                "ok": true,
                "count": res.managed_count,
                "customCount": custom_events.len(),
                "ics": ics_str,
                "calendarName": cal_name,
                "message": format!("Synced {} event(s) to '{cal_name}' at {ts}{custom_note}", res.managed_count)
            }))
        }
        "bvExportCalendarICS" => {
            let st = store::load_store(&pid);
            let meta = store::load_profiles_meta();
            let multi = meta.get("profiles").and_then(|v| v.as_array()).map(|a| a.len() > 1).unwrap_or(false);
            let pname = store::active_profile_name();
            let cal_name = store::active_calendar_name();
            let ics_path = store::profile_ics_file(&pid);
            let events = calendar::collect_events(&st, if multi { Some(pname.as_str()) } else { None });
            let custom_events = st.get("customCalendarEvents").and_then(|v| v.as_array()).cloned().unwrap_or_default();
            let user_notes = st.get("calendarEventNotes").and_then(|v| v.as_object()).cloned().unwrap_or_default();
            let ics_str = calendar::write_ics_with_custom(&events, &custom_events, &user_notes, &ics_path, &cal_name)?;
            calendar::reveal_in_file_manager(&ics_path);
            let total = events.len() + custom_events.len();
            Ok(json!({
                "ok": true,
                "count": total,
                "ics": ics_str,
                "calendarName": cal_name,
                "message": format!("Exported {total} event(s) ({} custom preserved) to BonusVault.ics ({cal_name})", custom_events.len())
            }))
        }
        "bvImportCalendarICS" => {
            let picked = app
                .dialog()
                .file()
                .set_title("Import Calendar (.ics) to Preserve Custom Events")
                .add_filter("Calendar", &["ics"])
                .blocking_pick_file();
            let Some(fp) = picked else {
                return Ok(json!({ "ok": false, "cancelled": true, "message": "Import cancelled." }));
            };
            let path_str = fp.to_string();
            let raw = fs::read_to_string(&path_str).map_err(|e| format!("Failed to read .ics: {e}"))?;
            let parsed = calendar::parse_ics(&raw, "ics");
            let mut st = store::load_store(&pid);
            let added = calendar::merge_captured_custom_events(&mut st, &parsed.custom_events);
            let notes_map: std::collections::BTreeMap<String, String> = parsed
                .managed_notes
                .into_iter()
                .filter(|(_, n)| !n.trim().is_empty())
                .collect();
            let notes_added = calendar::merge_captured_user_notes(&mut st, &notes_map);
            save_and_sync(&pid, &mut st, &cfg)?;
            let total_custom = st.get("customCalendarEvents").and_then(|v| v.as_array()).map(|a| a.len()).unwrap_or(0);
            Ok(json!({
                "ok": true,
                "added": added,
                "notesUpdated": notes_added,
                "customCount": total_custom,
                "message": format!("Captured {added} custom event(s) and {notes_added} note update(s) ({total_custom} total custom preserved & synced).")
            }))
        }
        "bvSaveCaldavSettings" => {
            let patch = arg(args, 0).cloned().unwrap_or_else(|| json!({}));
            let mut next = cfg.clone();
            if let Some(b) = patch.get("enabled").and_then(|x| x.as_bool()) {
                next.caldav_enabled = b;
            }
            if let Some(u) = patch.get("url").and_then(|x| x.as_str()) {
                next.caldav_url = u.trim().to_string();
            }
            if let Some(un) = patch.get("username").and_then(|x| x.as_str()) {
                next.caldav_username = un.trim().to_string();
            }
            if let Some(pw) = patch.get("password").and_then(|x| x.as_str()) {
                if !pw.is_empty() {
                    next.caldav_password = pw.to_string();
                }
            }
            if as_bool(&patch, "clearPassword") {
                next.caldav_password.clear();
            }
            store::save_config(&next)?;
            Ok(json!({ "ok": true, "message": "CalDAV settings saved locally on this device." }))
        }
        "bvSyncCaldavNow" => {
            let mut st = store::load_store(&pid);
            let meta = store::load_profiles_meta();
            let multi = meta.get("profiles").and_then(|v| v.as_array()).map(|a| a.len() > 1).unwrap_or(false);
            let pname = store::active_profile_name();
            let events = calendar::collect_events(&st, if multi { Some(pname.as_str()) } else { None });
            let existing_notes = st.get("calendarEventNotes").and_then(|v| v.as_object()).cloned().unwrap_or_default();
            let (res, captured, merged_notes) = caldav::sync_caldav(&cfg, &events, &existing_notes)?;
            let added_c = calendar::merge_captured_custom_events(&mut st, &captured);
            let notes_c = calendar::merge_captured_user_notes(&mut st, &merged_notes);
            if added_c > 0 || notes_c > 0 {
                save_and_sync(&pid, &mut st, &cfg)?;
            }
            Ok(json!({
                "ok": true,
                "message": format!(
                    "CalDAV synced: {} added, {} updated, {} stale removed, {} custom event(s) preserved.",
                    res.uploaded, res.updated, res.removed_managed, res.custom_captured
                )
            }))
        }
        "bvOpenIcsInCalendarApp" => {
            let st = store::load_store(&pid);
            let meta = store::load_profiles_meta();
            let multi = meta.get("profiles").and_then(|v| v.as_array()).map(|a| a.len() > 1).unwrap_or(false);
            let pname = store::active_profile_name();
            let cal_name = store::active_calendar_name();
            let ics_path = store::profile_ics_file(&pid);
            let events = calendar::collect_events(&st, if multi { Some(pname.as_str()) } else { None });
            let custom_events = st.get("customCalendarEvents").and_then(|v| v.as_array()).cloned().unwrap_or_default();
            let user_notes = st.get("calendarEventNotes").and_then(|v| v.as_object()).cloned().unwrap_or_default();
            calendar::write_ics_with_custom(&events, &custom_events, &user_notes, &ics_path, &cal_name)?;
            calendar::open_file_default(&ics_path)?;
            Ok(json!({
                "ok": true,
                "message": format!("Opened {} event(s) ({} custom preserved) in your default calendar app.", events.len() + custom_events.len(), custom_events.len())
            }))
        }
        "bvOpenGoogleCalendarImport" => {
            let st = store::load_store(&pid);
            let meta = store::load_profiles_meta();
            let multi = meta.get("profiles").and_then(|v| v.as_array()).map(|a| a.len() > 1).unwrap_or(false);
            let pname = store::active_profile_name();
            let cal_name = store::active_calendar_name();
            let ics_path = store::profile_ics_file(&pid);
            let events = calendar::collect_events(&st, if multi { Some(pname.as_str()) } else { None });
            let custom_events = st.get("customCalendarEvents").and_then(|v| v.as_array()).cloned().unwrap_or_default();
            let user_notes = st.get("calendarEventNotes").and_then(|v| v.as_object()).cloned().unwrap_or_default();
            calendar::write_ics_with_custom(&events, &custom_events, &user_notes, &ics_path, &cal_name)?;
            calendar::reveal_in_file_manager(&ics_path);
            calendar::open_url(calendar::GOOGLE_CALENDAR_IMPORT_URL)?;
            Ok(json!({
                "ok": true,
                "ics": ics_path.to_string_lossy().to_string(),
                "message": "Opened Google Calendar Import and revealed BonusVault.ics (includes your preserved custom events)."
            }))
        }

        // --- Notifications & Tray Settings ---
        "bvGetNotifierSettings" => Ok(json!({
            "trayEnabled": cfg.tray_enabled,
            "notificationsEnabled": cfg.notifications_enabled,
            "notifyDaysAhead": cfg.notify_days_ahead,
            "ntfyTopic": cfg.ntfy_topic
        })),
        "bvSaveNotifierSettings" => {
            let patch = arg(args, 0).cloned().unwrap_or_else(|| json!({}));
            let mut next = cfg.clone();
            if let Some(b) = patch.get("trayEnabled").and_then(|x| x.as_bool()) {
                next.tray_enabled = b;
            }
            if let Some(b) = patch.get("notificationsEnabled").and_then(|x| x.as_bool()) {
                next.notifications_enabled = b;
            }
            if let Some(d) = patch.get("notifyDaysAhead").and_then(|x| x.as_i64()) {
                next.notify_days_ahead = d.clamp(0, 60);
            }
            if let Some(t) = patch.get("ntfyTopic").and_then(|x| x.as_str()) {
                next.ntfy_topic = t.trim().to_string();
            }
            store::save_config(&next)?;
            Ok(json!({ "ok": true }))
        }
        "bvTestNotification" => {
            notifier::send_os_notification(
                app,
                "Test Alert",
                "Deadline reminders are working on this device!",
            );
            if !cfg.ntfy_topic.trim().is_empty() {
                notifier::send_ntfy_push(
                    &cfg.ntfy_topic,
                    "Test Alert",
                    "ntfy push alerts are working for BonusVault!",
                );
            }
            Ok(json!({ "ok": true, "message": "Sent test notification." }))
        }

        // --- Excel Workbook ---
        "syncAccountHistoryToSheet" => {
            let st = store::load_store(&pid);
            let pname = store::active_profile_name();
            let path = store::profile_xlsx_path(&st, &cfg, &pid, &pname);
            let out = xlsx::write_profile_workbook(&path, &st)?;
            let parent = Path::new(&out).parent().map(|p| p.to_string_lossy().to_string()).unwrap_or_default();
            let name = Path::new(&out).file_name().map(|p| p.to_string_lossy().to_string()).unwrap_or_default();
            Ok(json!({ "message": format!("Updated 8-tab workbook: {name}"), "url": parent }))
        }
        "importAccountHistoryFromSheet" => Ok(json!({
            "message": "BonusVault auto-saves your 8-tab .xlsx workbook on every change — edit inside BonusVault so data stays in sync."
        })),
        "bvGetSpreadsheetSettings" => {
            let st = store::load_store(&pid);
            let pname = store::active_profile_name();
            let custom = as_str(&st["settings"], "bvSheetsDir").trim();
            let sheets_dir = store::active_sheets_dir(Some(&st), &cfg);
            let _ = fs::create_dir_all(&sheets_dir);
            let xlsx_path = store::profile_xlsx_path(&st, &cfg, &pid, &pname);
            let default_dir = store::active_sync_root(&cfg)
                .map(|r| r.join("sheets"))
                .unwrap_or_else(|| store::app_data_dir().join("sheets"));
            Ok(json!({
                "url": sheets_dir.to_string_lossy().to_string(),
                "defaultUrl": default_dir.to_string_lossy().to_string(),
                "workbookName": xlsx_path.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_default(),
                "workbookExists": xlsx_path.exists(),
                "isCustom": !custom.is_empty(),
                "connected": true,
                "fileCount": 8
            }))
        }
        "bvSetSpreadsheetUrl" => {
            let raw = arg_str(args, 0).trim().to_string();
            if raw.to_lowercase().starts_with("http://") || raw.to_lowercase().starts_with("https://") {
                return Err("Enter a local or cloud folder path, not a web URL.".to_string());
            }
            let mut st = store::load_store(&pid);
            if raw.is_empty() {
                if let Some(sm) = st["settings"].as_object_mut() {
                    sm.remove("bvSheetsDir");
                }
            } else {
                let target = store::expand_tilde(&raw);
                fs::create_dir_all(&target).map_err(|e| e.to_string())?;
                st["settings"]["bvSheetsDir"] = json!(target.to_string_lossy().to_string());
            }
            st["settingsUpdatedAt"] = json!(now_iso());
            save_and_sync(&pid, &mut st, &cfg)?;
            let pname = store::active_profile_name();
            let xlsx_path = store::profile_xlsx_path(&st, &cfg, &pid, &pname);
            Ok(json!({
                "connected": true,
                "url": xlsx_path.parent().map(|p| p.to_string_lossy().to_string()).unwrap_or_default(),
                "message": format!("Workbook now auto-saves to {}", xlsx_path.display())
            }))
        }
        "bvCreatePersonalSpreadsheet" => {
            let st = store::load_store(&pid);
            let pname = store::active_profile_name();
            let xlsx_path = store::profile_xlsx_path(&st, &cfg, &pid, &pname);
            xlsx::write_profile_workbook(&xlsx_path, &st)?;
            calendar::reveal_in_file_manager(&xlsx_path);
            let name = xlsx_path.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
            Ok(json!({
                "url": xlsx_path.parent().map(|p| p.to_string_lossy().to_string()).unwrap_or_default(),
                "message": format!("Updated {name} (8 tabs)")
            }))
        }

        // --- Export / Import / Reset ---
        "exportAllData" => {
            let include_settings = arg(args, 0).and_then(|x| x.as_bool()).unwrap_or(true);
            let st = store::load_store(&pid);
            let pname = store::active_profile_name();
            let mut inbox_out = Vec::new();
            if let Some(items) = st.get("inbox").and_then(|v| v.as_array()) {
                for it in items {
                    let tname = safe_filename({
                        let t = as_str(it, "thumbName");
                        if t.is_empty() { as_str(it, "filename") } else { t }
                    });
                    let mut rec = json!({
                        "id": as_str(it, "id"),
                        "filename": safe_filename(as_str(it, "filename")),
                        "thumbName": tname,
                        "originalName": as_str(it, "originalName"),
                        "mime": "image/jpeg",
                        "sha256": as_str(it, "sha256"),
                        "storage": "preview",
                        "note": as_str(it, "note"),
                        "done": as_bool(it, "done"),
                        "doneAt": as_str(it, "doneAt"),
                        "accountIds": it.get("accountIds").cloned().unwrap_or_else(|| json!([])),
                        "capturedAt": as_str(it, "capturedAt"),
                        "dateSource": as_str(it, "dateSource"),
                        "createdAt": as_str(it, "createdAt"),
                        "updatedAt": as_str(it, "updatedAt")
                    });
                    let tp = store::profile_thumb_dir(&pid).join(&tname);
                    if let Ok(bytes) = fs::read(&tp) {
                        let b64 = base64::engine::general_purpose::STANDARD.encode(bytes);
                        rec["previewDataUrl"] = json!(format!("data:image/jpeg;base64,{b64}"));
                    }
                    inbox_out.push(rec);
                }
            }
            let mut out = json!({
                "backupVersion": 10,
                "profileId": pid,
                "profile": pname,
                "accounts": st["accounts"],
                "portalOffers": st["portalOffers"],
                "portalOffersArchive": st["portalOffersArchive"],
                "transactions": st["transactions"],
                "monthlyTransfers": st["monthlyTransfers"],
                "planningEntries": st["planningEntries"],
                "incomeEntries": st["incomeEntries"],
                "incomeArchive": st["incomeArchive"],
                "inbox": inbox_out,
                "tombstones": st["tombstones"],
                "exportedAt": now_iso()
            });
            if include_settings {
                out["themeSettings"] = st["themeSettings"].clone();
                out["interventionColors"] = st["interventionColors"].clone();
                out["settings"] = st["settings"].clone();
                out["dashboardLayout"] = store::get_dashboard_layout(&pid);
            }
            Ok(out)
        }
        "bvExportBackupToFile" => {
            let include = arg(args, 0).cloned().unwrap_or_else(|| json!(true));
            let data = dispatch_rpc_unlocked(&pid, &cfg, "exportAllData", &[include])?;
            let slug = slugify(&store::active_profile_name());
            let day = today_iso();
            let dl = dirs::download_dir().unwrap_or_else(store::app_data_dir);
            let _ = fs::create_dir_all(&dl);
            let mut out_path = dl.join(format!("bonusvault-backup-{slug}-{day}.json"));
            let mut suffix = 2usize;
            while out_path.exists() {
                out_path = dl.join(format!("bonusvault-backup-{slug}-{day}-{suffix}.json"));
                suffix += 1;
            }
            store::write_json_atomic(&out_path, &data)?;
            calendar::reveal_in_file_manager(&out_path);
            let bytes = fs::metadata(&out_path).map(|m| m.len()).unwrap_or(0);
            Ok(json!({
                "ok": true,
                "path": out_path.to_string_lossy().to_string(),
                "filename": out_path.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_default(),
                "bytes": bytes,
                "counts": {
                    "accounts": data["accounts"].as_array().map(|a| a.len()).unwrap_or(0),
                    "portalOffers": data["portalOffers"].as_array().map(|a| a.len()).unwrap_or(0),
                    "incomeEntries": data["incomeEntries"].as_array().map(|a| a.len()).unwrap_or(0),
                    "incomeArchive": data["incomeArchive"].as_array().map(|a| a.len()).unwrap_or(0),
                    "inbox": data["inbox"].as_array().map(|a| a.len()).unwrap_or(0)
                }
            }))
        }
        "importAllData" => {
            let data = arg(args, 0).cloned().unwrap_or_else(|| json!({}));
            if !data.get("accounts").map(|v| v.is_array()).unwrap_or(false) {
                return Err("Invalid backup: accounts array missing.".to_string());
            }
            let mut st = store::load_store(&pid);
            let safety_path = store::save_safety_backup(&pid, "pre-import", &st)?;
            for col in [
                "accounts", "transactions", "monthlyTransfers", "planningEntries",
                "portalOffers", "portalOffersArchive", "incomeEntries", "incomeArchive",
            ] {
                if let Some(arr) = data.get(col).filter(|v| v.is_array()) {
                    st[col] = arr.clone();
                }
            }
            let mut restored_images = 0usize;
            if let Some(inbox_arr) = data.get("inbox").and_then(|v| v.as_array()) {
                let tdir = store::profile_thumb_dir(&pid);
                let _ = fs::create_dir_all(&tdir);
                let mut new_inbox = Vec::new();
                for it in inbox_arr {
                    if !it.is_object() { continue; }
                    let iid = {
                        let i = as_str(it, "id");
                        if i.is_empty() { format!("inb_{}", Uuid::new_v4()) } else { i.to_string() }
                    };
                    let raw_tn = {
                        let t = as_str(it, "thumbName");
                        if !t.is_empty() { t } else { as_str(it, "filename") }
                    };
                    let mut safe_t = safe_filename(if raw_tn.is_empty() { &iid } else { raw_tn });
                    let lower = safe_t.to_lowercase();
                    if !(lower.ends_with(".jpg") || lower.ends_with(".jpeg") || lower.ends_with(".png") || lower.ends_with(".webp")) {
                        safe_t = format!("{safe_t}.jpg");
                    }
                    let preview_url = {
                        let p = as_str(it, "previewDataUrl");
                        if p.is_empty() { as_str(it, "dataUrl") } else { p }
                    };
                    if preview_url.starts_with("data:image/") {
                        if let Some((_, b64)) = preview_url.split_once(',') {
                            if let Ok(bytes) = base64::engine::general_purpose::STANDARD.decode(b64.trim()) {
                                if fs::write(tdir.join(&safe_t), bytes).is_ok() {
                                    restored_images += 1;
                                }
                            }
                        }
                    }
                    new_inbox.push(json!({
                        "id": iid,
                        "filename": safe_t,
                        "thumbName": safe_t,
                        "originalName": as_str(it, "originalName"),
                        "mime": "image/jpeg",
                        "sha256": as_str(it, "sha256"),
                        "storage": "preview",
                        "note": as_str(it, "note"),
                        "done": as_bool(it, "done"),
                        "doneAt": as_str(it, "doneAt"),
                        "accountIds": it.get("accountIds").cloned().unwrap_or_else(|| json!([])),
                        "capturedAt": as_str(it, "capturedAt"),
                        "dateSource": as_str(it, "dateSource"),
                        "createdAt": as_str(it, "createdAt"),
                        "updatedAt": now_iso()
                    }));
                }
                st["inbox"] = Value::Array(new_inbox);
            }
            if data.get("themeSettings").map(|v| v.is_object()).unwrap_or(false) {
                st["themeSettings"] = data["themeSettings"].clone();
                st["themeUpdatedAt"] = json!(now_iso());
            }
            if data.get("interventionColors").map(|v| v.is_object()).unwrap_or(false) {
                st["interventionColors"] = data["interventionColors"].clone();
                st["colorsUpdatedAt"] = json!(now_iso());
            }
            if let Some(sm) = data.get("settings").and_then(|v| v.as_object()) {
                if let Some(cur) = st["settings"].as_object_mut() {
                    for (k, v) in sm { cur.insert(k.clone(), v.clone()); }
                }
                st["settingsUpdatedAt"] = json!(now_iso());
            }
            if let Some(layout) = data.get("dashboardLayout").filter(|v| v.is_object()) {
                let _ = store::save_dashboard_layout(&pid, layout);
            }
            save_and_sync(&pid, &mut st, &cfg)?;
            bg_refresh_mobile_exports(cfg.clone());
            Ok(json!({
                "ok": true,
                "backupPath": safety_path.to_string_lossy().to_string(),
                "counts": {
                    "accounts": st["accounts"].as_array().map(|a| a.len()).unwrap_or(0),
                    "portalOffers": st["portalOffers"].as_array().map(|a| a.len()).unwrap_or(0),
                    "incomeEntries": st["incomeEntries"].as_array().map(|a| a.len()).unwrap_or(0),
                    "incomeArchive": st["incomeArchive"].as_array().map(|a| a.len()).unwrap_or(0),
                    "inbox": st["inbox"].as_array().map(|a| a.len()).unwrap_or(0),
                    "restoredImages": restored_images
                },
                "sheetResult": { "added": 0, "skipped": 0 }
            }))
        }
        "resetAllData" => {
            let cur = store::load_store(&pid);
            let _ = store::save_safety_backup(&pid, "pre-reset", &cur);
            let tdir = store::profile_thumb_dir(&pid);
            if tdir.is_dir() {
                let ttdir = store::profile_thumb_trash_dir(&pid);
                let _ = fs::create_dir_all(&ttdir);
                let stamp = chrono::Utc::now().timestamp();
                if let Ok(entries) = fs::read_dir(&tdir) {
                    for e in entries.flatten() {
                        if e.path().is_file() {
                            let nm = e.file_name().to_string_lossy().to_string();
                            let _ = fs::rename(e.path(), ttdir.join(format!("{stamp}_{nm}")));
                        }
                    }
                }
            }
            let mut fresh = default_store_value();
            save_and_sync(&pid, &mut fresh, &cfg)?;
            bg_refresh_mobile_exports(cfg.clone());
            Ok(json!(true))
        }

        // --- Dashboard Layout ---
        "bvGetDashboardLayout" => Ok(store::get_dashboard_layout(&pid)),
        "bvSaveDashboardLayout" => {
            let patch = arg(args, 0).cloned().unwrap_or_else(|| json!({}));
            store::save_dashboard_layout(&pid, &patch)
        }

        _ => Err(format!("Unknown RPC function: {fn_name}")),
    }
}

// Small helper to avoid recursive mutex deadlock when bvExportBackupToFile reuses exportAllData.
fn dispatch_rpc_unlocked(pid: &str, _cfg: &AppConfig, _fn_name: &str, args: &[Value]) -> Result<Value, String> {
    let include_settings = args.first().and_then(|x| x.as_bool()).unwrap_or(true);
    let st = store::load_store(pid);
    let pname = store::active_profile_name();
    let mut inbox_out = Vec::new();
    if let Some(items) = st.get("inbox").and_then(|v| v.as_array()) {
        for it in items {
            let tname = safe_filename({
                let t = as_str(it, "thumbName");
                if t.is_empty() { as_str(it, "filename") } else { t }
            });
            let mut rec = json!({
                "id": as_str(it, "id"),
                "filename": safe_filename(as_str(it, "filename")),
                "thumbName": tname,
                "originalName": as_str(it, "originalName"),
                "mime": "image/jpeg",
                "sha256": as_str(it, "sha256"),
                "storage": "preview",
                "note": as_str(it, "note"),
                "done": as_bool(it, "done"),
                "doneAt": as_str(it, "doneAt"),
                "accountIds": it.get("accountIds").cloned().unwrap_or_else(|| json!([])),
                "capturedAt": as_str(it, "capturedAt"),
                "dateSource": as_str(it, "dateSource"),
                "createdAt": as_str(it, "createdAt"),
                "updatedAt": as_str(it, "updatedAt")
            });
            let tp = store::profile_thumb_dir(pid).join(&tname);
            if let Ok(bytes) = fs::read(&tp) {
                let b64 = base64::engine::general_purpose::STANDARD.encode(bytes);
                rec["previewDataUrl"] = json!(format!("data:image/jpeg;base64,{b64}"));
            }
            inbox_out.push(rec);
        }
    }
    let mut out = json!({
        "backupVersion": 10,
        "profileId": pid,
        "profile": pname,
        "accounts": st["accounts"],
        "portalOffers": st["portalOffers"],
        "portalOffersArchive": st["portalOffersArchive"],
        "transactions": st["transactions"],
        "monthlyTransfers": st["monthlyTransfers"],
        "planningEntries": st["planningEntries"],
        "incomeEntries": st["incomeEntries"],
        "incomeArchive": st["incomeArchive"],
        "inbox": inbox_out,
        "tombstones": st["tombstones"],
        "exportedAt": now_iso()
    });
    if include_settings {
        out["themeSettings"] = st["themeSettings"].clone();
        out["interventionColors"] = st["interventionColors"].clone();
        out["settings"] = st["settings"].clone();
        out["dashboardLayout"] = store::get_dashboard_layout(pid);
    }
    Ok(out)
}

#[tauri::command]
async fn bv_rpc(
    state: State<'_, AppState>,
    app: AppHandle,
    fn_name: String,
    args: Vec<Value>,
) -> Result<Value, String> {
    let state_owned = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || dispatch_rpc(&state_owned, &app, &fn_name, &args))
        .await
        .map_err(|e| format!("RPC worker failed: {e}"))?
}

#[tauri::command]
async fn bv_check_update(app: AppHandle) -> Result<Value, String> {
    let current = app.package_info().version.to_string();
    let updater = match app.updater() {
        Ok(u) => u,
        Err(e) => {
            return Ok(json!({
                "ok": false,
                "available": false,
                "currentVersion": current,
                "error": format!("Updater unavailable: {e}"),
            }))
        }
    };
    match updater.check().await {
        Ok(Some(update)) => Ok(json!({
            "ok": true,
            "available": true,
            "currentVersion": update.current_version,
            "version": update.version,
            "notes": update.body.unwrap_or_default(),
            "date": update.date.map(|d| d.to_string()).unwrap_or_default(),
        })),
        Ok(None) => Ok(json!({
            "ok": true,
            "available": false,
            "currentVersion": current,
        })),
        Err(e) => Ok(json!({
            "ok": false,
            "available": false,
            "currentVersion": current,
            "error": format!("{e}"),
        })),
    }
}

#[tauri::command]
async fn bv_install_update(app: AppHandle) -> Result<Value, String> {
    let updater = app
        .updater()
        .map_err(|e| format!("Updater unavailable: {e}"))?;
    let Some(update) = updater
        .check()
        .await
        .map_err(|e| format!("Update check failed: {e}"))?
    else {
        return Ok(json!({ "ok": false, "message": "Already up to date." }));
    };
    update
        .download_and_install(|_chunk, _total| {}, || {})
        .await
        .map_err(|e| format!("Update install failed: {e}"))?;
    app.restart();
}

fn serve_bvimg_response(uri: &tauri::http::Uri) -> tauri::http::Response<Vec<u8>> {
    let path = uri.path();
    let parts: Vec<&str> = path.split('/').filter(|s| !s.is_empty()).collect();
    if parts.len() == 3 && parts[0] == "thumb" {
        let pid = safe_profile_id(parts[1]);
        let fname = safe_filename(parts[2]);
        let full = store::profile_thumb_dir(&pid).join(&fname);
        if full.is_file() {
            if let Ok(bytes) = fs::read(&full) {
                let ctype = media::mime_for_ext(
                    full.extension().and_then(|e| e.to_str()).unwrap_or("jpg"),
                );
                return tauri::http::Response::builder()
                    .status(200)
                    .header("Content-Type", ctype)
                    .header("Access-Control-Allow-Origin", "*")
                    .header("Cache-Control", "max-age=86400")
                    .body(bytes)
                    .unwrap();
            }
        }
    }
    tauri::http::Response::builder()
        .status(404)
        .body(b"Not found".to_vec())
        .unwrap()
}

pub fn run() {
    let state = AppState {
        lock: Arc::new(Mutex::new(())),
    };
    let bg_state = state.clone();

    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_process::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .manage(state)
        .register_uri_scheme_protocol("bvimg", |_ctx, req| serve_bvimg_response(req.uri()))
        .invoke_handler(tauri::generate_handler![
            bv_rpc,
            bv_check_update,
            bv_install_update
        ])
        .setup(move |app| {
            // Optional system tray icon (cross-platform background reminders)
            let show_item = MenuItem::with_id(app, "show", "Open BonusVault", true, None::<&str>)?;
            let sync_item = MenuItem::with_id(app, "sync", "Sync Now", true, None::<&str>)?;
            let quit_item = MenuItem::with_id(app, "quit", "Quit BonusVault", true, None::<&str>)?;
            let menu = Menu::with_items(app, &[&show_item, &sync_item, &quit_item])?;

            let mut tray_builder = TrayIconBuilder::new()
                .menu(&menu)
                .tooltip("BonusVault")
                .on_menu_event(|app_handle, event| match event.id.as_ref() {
                    "show" => {
                        if let Some(win) = app_handle.get_webview_window("main") {
                            let _ = win.show();
                            let _ = win.set_focus();
                        }
                    }
                    "sync" => {
                        let cfg = store::load_config();
                        std::thread::spawn(move || {
                            let _ = sync::pull_and_merge_all(&cfg);
                            let _ = sync::push_to_sync_folder(&cfg);
                        });
                    }
                    "quit" => {
                        app_handle.exit(0);
                    }
                    _ => {}
                })
                .on_tray_icon_event(|tray, event| {
                    if let TrayIconEvent::Click {
                        button: MouseButton::Left,
                        button_state: MouseButtonState::Up,
                        ..
                    } = event
                    {
                        if let Some(win) = tray.app_handle().get_webview_window("main") {
                            let _ = win.show();
                            let _ = win.set_focus();
                        }
                    }
                });

            if let Some(icon) = app.default_window_icon() {
                tray_builder = tray_builder.icon(icon.clone());
            }
            let _ = tray_builder.build(app);

            // Background startup sync & periodic deadline notifier (zero launchd/cron needed!)
            let app_handle = app.handle().clone();
            std::thread::spawn(move || {
                // One-time safety backup when upgrading an existing macOS BonusVault store
                if store::profile_data_file("default").exists()
                    && !store::app_data_dir().join("backups").join("default").exists()
                {
                    let cur = store::load_store("default");
                    let _ = store::save_safety_backup("default", "pre-tauri-migration", &cur);
                }

                loop {
                    let cfg = store::load_config();
                    {
                        let _g = bg_state.lock.lock();
                        let (edits, shots, _, _) = sync::pull_and_merge_all(&cfg);
                        if shots > 0 {
                            let _ = mobile_export::sync_mobile_thumbs(&store::load_profiles_meta());
                        }
                        if edits > 0 || shots > 0 {
                            bg_refresh_mobile_exports(cfg.clone());
                        }
                    }
                    notifier::run_notification_check(&app_handle, &cfg);
                    // Sleep 30 minutes between background checks
                    std::thread::sleep(Duration::from_secs(1800));
                }
            });

            Ok(())
        })
        .on_window_event(|window, event| {
            if let WindowEvent::CloseRequested { api, .. } = event {
                let cfg = store::load_config();
                if cfg.tray_enabled {
                    api.prevent_close();
                    let _ = window.hide();
                }
            }
        })
        .run(tauri::generate_context!())
        .expect("error while running BonusVault");
}
