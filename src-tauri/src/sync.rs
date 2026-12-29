use crate::media::{extract_exif_captured_at, is_supported_image_ext, sha256_bytes, write_thumbnail};
use crate::models::{
    as_str, ensure_profiles_meta, ensure_store_defaults, local_hm, now_iso, now_millis,
    record_timestamp, safe_profile_id, AppConfig,
};
use crate::store;
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use uuid::Uuid;

pub const MERGE_COLLECTIONS: &[&str] = &[
    "accounts",
    "transactions",
    "monthlyTransfers",
    "planningEntries",
    "incomeEntries",
    "incomeArchive",
    "portalOffers",
    "portalOffersArchive",
    "inbox",
    "customCalendarEvents",
];

/// Record a deletion tombstone on a store collection so cross-device LWW sync
/// won't resurrect the deleted record from another device.
pub fn record_tombstone(store: &mut Value, collection: &str, id: &str) {
    if id.is_empty() {
        return;
    }
    ensure_store_defaults(store);
    let ts = now_iso();
    if let Some(tombstones) = store.get_mut("tombstones").and_then(|v| v.as_object_mut()) {
        let col_map = tombstones
            .entry(collection.to_string())
            .or_insert_with(|| json!({}));
        if let Some(m) = col_map.as_object_mut() {
            m.insert(id.to_string(), Value::String(ts.clone()));
        }
    }
    if let Some(m) = store.as_object_mut() {
        m.insert("updatedAt".to_string(), Value::String(ts));
    }
}

/// Merge two profiles.json manifests using per-profile `updatedAt`, `deletedProfiles`
/// tombstones, and `activeProfileUpdatedAt` (so active selection syncs across devices!).
pub fn merge_profiles_meta(local: &Value, remote: &Value) -> Value {
    let mut loc = local.clone();
    let mut rem = remote.clone();
    ensure_profiles_meta(&mut loc);
    ensure_profiles_meta(&mut rem);

    let mut deleted: BTreeMap<String, String> = BTreeMap::new();
    for src in [&loc, &rem] {
        if let Some(dm) = src.get("deletedProfiles").and_then(|v| v.as_object()) {
            for (pid, ts_val) in dm {
                let ts = ts_val.as_str().unwrap_or("").to_string();
                let keep = deleted
                    .get(pid)
                    .map(|cur| ts.as_str() > cur.as_str())
                    .unwrap_or(true);
                if keep {
                    deleted.insert(pid.clone(), ts);
                }
            }
        }
    }

    let mut by_id: BTreeMap<String, Value> = BTreeMap::new();
    for src in [&loc, &rem] {
        if let Some(arr) = src.get("profiles").and_then(|v| v.as_array()) {
            for p in arr {
                let pid = as_str(p, "id").to_string();
                if pid.is_empty() {
                    continue;
                }
                let p_ts = record_timestamp(p);
                // Skip if deleted with newer or equal timestamp (except "default")
                if pid != "default" {
                    if let Some(del_ts) = deleted.get(&pid) {
                        if !del_ts.is_empty() && del_ts.as_str() >= p_ts.as_str() {
                            continue;
                        }
                    }
                }
                let should_replace = by_id
                    .get(&pid)
                    .map(|cur| p_ts >= record_timestamp(cur))
                    .unwrap_or(true);
                if should_replace {
                    by_id.insert(pid, p.clone());
                }
            }
        }
    }

    if !by_id.contains_key("default") {
        let ts = now_iso();
        by_id.insert(
            "default".to_string(),
            json!({"id": "default", "name": "Default", "calendarName": "BonusVault", "updatedAt": ts}),
        );
    }

    let mut profiles: Vec<Value> = Vec::new();
    if let Some(def) = by_id.remove("default") {
        profiles.push(def);
    }
    for (_id, val) in by_id {
        profiles.push(val);
    }

    let loc_active_ts = as_str(&loc, "activeProfileUpdatedAt");
    let rem_active_ts = as_str(&rem, "activeProfileUpdatedAt");
    let (mut active_id, mut active_ts) = if rem_active_ts > loc_active_ts {
        (
            as_str(&rem, "activeProfile").to_string(),
            rem_active_ts.to_string(),
        )
    } else {
        (
            as_str(&loc, "activeProfile").to_string(),
            loc_active_ts.to_string(),
        )
    };
    if !profiles.iter().any(|p| as_str(p, "id") == active_id) {
        active_id = profiles
            .first()
            .map(|p| as_str(p, "id").to_string())
            .unwrap_or_else(|| "default".to_string());
        active_ts = now_iso();
    }

    let deleted_json: Map<String, Value> = deleted
        .into_iter()
        .map(|(k, v)| (k, Value::String(v)))
        .collect();

    json!({
        "activeProfile": active_id,
        "activeProfileUpdatedAt": active_ts,
        "profiles": profiles,
        "deletedProfiles": Value::Object(deleted_json)
    })
}

/// Merge two profile data stores using per-record Last-Write-Wins (`updatedAt`)
/// and per-collection deletion tombstones. Never drops unrelated records edited on another device!
pub fn merge_stores_lww(local: &Value, remote: &Value) -> (Value, bool) {
    let mut loc = local.clone();
    let mut rem = remote.clone();
    ensure_store_defaults(&mut loc);
    ensure_store_defaults(&mut rem);

    let mut changed = false;
    let mut out = loc.clone();

    // Merge tombstones first
    let mut merged_tombstones: Map<String, Value> = Map::new();
    for col in MERGE_COLLECTIONS {
        let mut col_map: BTreeMap<String, String> = BTreeMap::new();
        for src in [&loc, &rem] {
            if let Some(m) = src
                .get("tombstones")
                .and_then(|t| t.get(*col))
                .and_then(|v| v.as_object())
            {
                for (id, ts_val) in m {
                    let ts = ts_val.as_str().unwrap_or("").to_string();
                    let take = col_map
                        .get(id)
                        .map(|cur| ts.as_str() > cur.as_str())
                        .unwrap_or(true);
                    if take {
                        col_map.insert(id.clone(), ts);
                    }
                }
            }
        }
        let val_map: Map<String, Value> = col_map
            .into_iter()
            .map(|(k, v)| (k, Value::String(v)))
            .collect();
        merged_tombstones.insert((*col).to_string(), Value::Object(val_map));
    }

    // Merge each mutable collection by record `id`
    for col in MERGE_COLLECTIONS {
        let loc_arr = loc
            .get(*col)
            .and_then(|v| v.as_array())
            .cloned()
            .unwrap_or_default();
        let rem_arr = rem
            .get(*col)
            .and_then(|v| v.as_array())
            .cloned()
            .unwrap_or_default();
        let col_tombs = merged_tombstones
            .get(*col)
            .and_then(|v| v.as_object());

        let mut merged_by_id: BTreeMap<String, (usize, Value)> = BTreeMap::new();
        let mut order: Vec<String> = Vec::new();
        let mut next_idx = 0usize;

        for rec in &loc_arr {
            let id = as_str(rec, "id").to_string();
            if id.is_empty() {
                continue;
            }
            if !merged_by_id.contains_key(&id) {
                order.push(id.clone());
            }
            merged_by_id.insert(id, (next_idx, rec.clone()));
            next_idx += 1;
        }

        for rec in &rem_arr {
            let id = as_str(rec, "id").to_string();
            if id.is_empty() {
                continue;
            }
            let r_ts = record_timestamp(rec);
            if let Some(t_del) = col_tombs
                .and_then(|m| m.get(&id))
                .and_then(|v| v.as_str())
            {
                if !t_del.is_empty() && t_del >= r_ts.as_str() {
                    continue;
                }
            }
            match merged_by_id.get(&id) {
                Some((idx, cur)) => {
                    let l_ts = record_timestamp(cur);
                    if r_ts > l_ts {
                        merged_by_id.insert(id, (*idx, rec.clone()));
                        changed = true;
                    }
                }
                None => {
                    order.push(id.clone());
                    merged_by_id.insert(id, (next_idx, rec.clone()));
                    next_idx += 1;
                    changed = true;
                }
            }
        }

        // Apply tombstones to remove deleted local items too
        let mut result_vec: Vec<Value> = Vec::new();
        let mut seen: HashSet<String> = HashSet::new();
        for id in order {
            if !seen.insert(id.clone()) {
                continue;
            }
            if let Some((_idx, rec)) = merged_by_id.remove(&id) {
                let rec_ts = record_timestamp(&rec);
                let is_deleted = col_tombs
                    .and_then(|m| m.get(&id))
                    .and_then(|v| v.as_str())
                    .map(|t_del| !t_del.is_empty() && t_del >= rec_ts.as_str())
                    .unwrap_or(false);
                if is_deleted {
                    changed = true;
                    continue;
                }
                result_vec.push(rec);
            }
        }

        out[*col] = Value::Array(result_vec);
    }

    // Compare store-level metadata blocks by timestamp
    for (block, ts_key) in [
        ("settings", "settingsUpdatedAt"),
        ("themeSettings", "themeUpdatedAt"),
        ("interventionColors", "colorsUpdatedAt"),
        ("calendarEventNotes", "calendarEventNotesUpdatedAt"),
    ] {
        let l_ts = as_str(&loc, ts_key);
        let r_ts = as_str(&rem, ts_key);
        let l_fallback = if l_ts.is_empty() { as_str(&loc, "updatedAt") } else { l_ts };
        let r_fallback = if r_ts.is_empty() { as_str(&rem, "updatedAt") } else { r_ts };
        if r_fallback > l_fallback && rem.get(block).map(|v| v.is_object()).unwrap_or(false) {
            out[block] = rem[block].clone();
            out[ts_key] = Value::String(r_fallback.to_string());
            changed = true;
        }
    }

    let l_up = as_str(&loc, "updatedAt");
    let r_up = as_str(&rem, "updatedAt");
    out["tombstones"] = Value::Object(merged_tombstones);
    out["updatedAt"] = Value::String(if r_up > l_up { r_up } else { l_up }.to_string());
    out["backupVersion"] = json!(10);
    (out, changed)
}

#[cfg(target_os = "macos")]
fn wake_icloud_containers() {
    for cid in ["iCloud.dk.simonbs.Scriptable", "com.apple.CloudDocs"] {
        let _ = std::process::Command::new("/usr/bin/brctl")
            .args(["status", cid])
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status();
    }
}

#[cfg(not(target_os = "macos"))]
fn wake_icloud_containers() {}

#[cfg(target_os = "macos")]
fn is_dataless_file(path: &Path) -> bool {
    use std::os::macos::fs::MetadataExt;
    const SF_DATALESS: u32 = 0x4000_0000;
    let Ok(meta) = fs::metadata(path) else {
        return false;
    };
    let flags = meta.st_flags();
    (flags & SF_DATALESS) != 0 || (meta.len() > 0 && meta.st_blocks() == 0)
}

#[cfg(not(target_os = "macos"))]
fn is_dataless_file(_path: &Path) -> bool {
    false
}

#[cfg(target_os = "macos")]
fn nudge_icloud_placeholders(roots: &[PathBuf]) -> usize {
    let mut waiting = 0usize;
    for root in roots {
        if !root.exists() {
            continue;
        }
        walk_files(root, &mut |p| {
            let is_icloud_stub = p
                .file_name()
                .and_then(|n| n.to_str())
                .map(|s| s.ends_with(".icloud"))
                .unwrap_or(false);
            if is_icloud_stub || is_dataless_file(p) {
                waiting += 1;
                let _ = std::process::Command::new("/usr/bin/brctl")
                    .args(["download"])
                    .arg(p)
                    .stdout(std::process::Stdio::null())
                    .stderr(std::process::Stdio::null())
                    .spawn();
            }
        });
    }
    waiting
}

#[cfg(not(target_os = "macos"))]
fn nudge_icloud_placeholders(_roots: &[PathBuf]) -> usize {
    0
}

fn walk_files(dir: &Path, f: &mut dyn FnMut(&Path)) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let p = entry.path();
        if p.is_dir() {
            walk_files(&p, f);
        } else if p.is_file() {
            f(&p);
        }
    }
}

pub fn pending_roots(cfg: &AppConfig) -> Vec<PathBuf> {
    let mut roots = Vec::new();
    if let Some(sr) = store::active_sync_root(cfg) {
        roots.push(sr.join("pending"));
    }
    if let Some(scr) = store::scriptable_docs_dir() {
        roots.push(scr.join("BonusVault-pending"));
    }
    roots
}

/// Push local `profiles.json` and every profile's `data.json` into the active sync folder
/// (and mirror `BonusVault-profiles.json` to Scriptable's iCloud folder for dynamic Share Sheet!).
pub fn push_to_sync_folder(cfg: &AppConfig) -> Result<(), String> {
    let meta = store::load_profiles_meta();
    // Always mirror live profiles list for iOS Scriptable Share Sheet when present
    if let Some(scr) = store::scriptable_docs_dir() {
        let _ = store::write_json_atomic(&scr.join("BonusVault-profiles.json"), &meta);
    }

    let Some(sync_root) = store::active_sync_root(cfg) else {
        return Ok(());
    };
    fs::create_dir_all(&sync_root).map_err(|e| e.to_string())?;

    // Merge remote profiles.json before writing so we never wipe another device's profile changes
    let rem_meta_path = sync_root.join("profiles.json");
    let merged_meta = if rem_meta_path.exists() && !is_dataless_file(&rem_meta_path) {
        if let Ok(raw) = fs::read_to_string(&rem_meta_path) {
            if let Ok(rem) = serde_json::from_str::<Value>(&raw) {
                merge_profiles_meta(&meta, &rem)
            } else {
                meta.clone()
            }
        } else {
            meta.clone()
        }
    } else {
        meta.clone()
    };
    store::save_profiles_meta(&merged_meta)?;
    store::write_json_atomic(&rem_meta_path, &merged_meta)?;

    if let Some(scr) = store::scriptable_docs_dir() {
        let _ = store::write_json_atomic(&scr.join("BonusVault-profiles.json"), &merged_meta);
    }

    if let Some(profiles) = merged_meta.get("profiles").and_then(|v| v.as_array()) {
        for p in profiles {
            let pid = safe_profile_id(as_str(p, "id"));
            let loc_store = store::load_store(&pid);
            let rem_path = sync_root.join("profiles").join(&pid).join("data.json");
            let final_store = if rem_path.exists() && !is_dataless_file(&rem_path) {
                if let Ok(raw) = fs::read_to_string(&rem_path) {
                    if let Ok(rem_store) = serde_json::from_str::<Value>(&raw) {
                        let (merged, changed) = merge_stores_lww(&loc_store, &rem_store);
                        if changed {
                            let _ = store::save_store_raw(&pid, &merged);
                        }
                        merged
                    } else {
                        loc_store
                    }
                } else {
                    loc_store
                }
            } else {
                loc_store
            };
            store::write_json_atomic(&rem_path, &final_store)?;
        }
    }
    Ok(())
}

/// Pull and merge `profiles.json` and every profile's `data.json` from the sync folder,
/// plus apply any queued offline edit files and screenshots dropped by iPhone Scriptable.
pub fn pull_and_merge_all(cfg: &AppConfig) -> (usize, usize, usize, Vec<String>) {
    let mut errors = Vec::new();
    let mut edits = 0usize;
    let mut shots = 0usize;
    let mut changed_profiles = 0usize;

    let roots = pending_roots(cfg);
    wake_icloud_containers();
    let icloud_waiting = nudge_icloud_placeholders(&roots);

    // 1. Merge profiles.json + profiles/<id>/data.json from sync folder
    if let Some(sync_root) = store::active_sync_root(cfg) {
        let rem_meta_path = sync_root.join("profiles.json");
        let loc_meta = store::load_profiles_meta();
        let merged_meta = if rem_meta_path.exists() && !is_dataless_file(&rem_meta_path) {
            match fs::read_to_string(&rem_meta_path)
                .ok()
                .and_then(|s| serde_json::from_str::<Value>(&s).ok())
            {
                Some(rem) => {
                    let m = merge_profiles_meta(&loc_meta, &rem);
                    if m != loc_meta {
                        let _ = store::save_profiles_meta(&m);
                        edits += 1;
                    }
                    m
                }
                None => loc_meta,
            }
        } else {
            loc_meta
        };

        if let Some(profiles) = merged_meta.get("profiles").and_then(|v| v.as_array()) {
            for p in profiles {
                let pid = safe_profile_id(as_str(p, "id"));
                let rem_data_path = sync_root.join("profiles").join(&pid).join("data.json");
                if rem_data_path.exists() && !is_dataless_file(&rem_data_path) {
                    match fs::read_to_string(&rem_data_path)
                        .ok()
                        .and_then(|s| serde_json::from_str::<Value>(&s).ok())
                    {
                        Some(rem_store) => {
                            let loc_store = store::load_store(&pid);
                            let (merged, changed) = merge_stores_lww(&loc_store, &rem_store);
                            if changed {
                                if let Err(e) = store::save_store_raw(&pid, &merged) {
                                    errors.push(format!("save merged {pid}: {e}"));
                                } else {
                                    changed_profiles += 1;
                                }
                            }
                        }
                        None => {
                            errors.push(format!("failed to parse remote data.json for {pid}"));
                        }
                    }
                }
            }
        }
    }

    // 2. Apply queued offline edits (Scriptable / mobile pending/*.json)
    edits += apply_pending_mobile_edits(&roots, &mut errors);

    // 3. Import queued screenshots (pending/inbox/<pid>/)
    shots += import_pending_screenshots(&roots, &mut errors);

    // 4. Mirror updated profiles.json back out so Scriptable stays fresh
    if edits > 0 || shots > 0 || changed_profiles > 0 {
        let _ = push_to_sync_folder(cfg);
    }

    (edits + changed_profiles, shots, icloud_waiting, errors)
}

pub fn apply_pending_mobile_edits(roots: &[PathBuf], errors: &mut Vec<String>) -> usize {
    let mut total_applied = 0usize;
    for pending_dir in roots {
        if !pending_dir.exists() {
            continue;
        }
        let Ok(entries) = fs::read_dir(pending_dir) else {
            continue;
        };
        let mut files: Vec<PathBuf> = entries
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.is_file() && p.extension().and_then(|x| x.to_str()) == Some("json"))
            .collect();
        files.sort();

        for f in files {
            let fname = f
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("")
                .to_string();
            if matches!(
                fname.as_str(),
                "mobile_inbox_state.json" | "mobile_profile_state.json"
            ) || is_dataless_file(&f)
            {
                continue;
            }
            let Ok(raw) = fs::read_to_string(&f) else {
                continue;
            };
            let Ok(payload) = serde_json::from_str::<Value>(&raw) else {
                continue;
            };
            let ops = if let Some(arr) = payload.as_array() {
                arr.clone()
            } else {
                payload
                    .get("edits")
                    .and_then(|v| v.as_array())
                    .cloned()
                    .unwrap_or_default()
            };
            if ops.is_empty() {
                continue;
            }

            let mut by_prof: BTreeMap<String, Vec<Value>> = BTreeMap::new();
            for op in ops {
                let pid = safe_profile_id({
                    let p = as_str(&op, "profileId");
                    if p.is_empty() { "default" } else { p }
                });
                by_prof.entry(pid).or_default().push(op);
            }

            for (pid, p_ops) in by_prof {
                let mut st = store::load_store(&pid);
                let mut changed = false;
                for op in p_ops {
                    let kind = as_str(&op, "kind");
                    match kind {
                        "account_patch" => {
                            let aid = as_str(&op, "id");
                            if let Some(patch) = op.get("patch").and_then(|v| v.as_object()) {
                                if let Some(arr) =
                                    st.get_mut("accounts").and_then(|v| v.as_array_mut())
                                {
                                    if let Some(acc) =
                                        arr.iter_mut().find(|a| as_str(a, "id") == aid)
                                    {
                                        if let Some(m) = acc.as_object_mut() {
                                            for (k, v) in patch {
                                                m.insert(k.clone(), v.clone());
                                            }
                                            m.insert("updatedAt".to_string(), json!(now_iso()));
                                            changed = true;
                                            total_applied += 1;
                                        }
                                    }
                                }
                            }
                        }
                        "income_add" => {
                            if let Some(mut entry) = op.get("entry").cloned() {
                                if !as_str(&entry, "bank").is_empty() {
                                    if let Some(m) = entry.as_object_mut() {
                                        if as_str(&Value::Object(m.clone()), "id").is_empty() {
                                            m.insert(
                                                "id".to_string(),
                                                json!(format!("bvi_mob_{}_{}", now_millis(), total_applied)),
                                            );
                                        }
                                        m.entry("origin")
                                            .or_insert_with(|| json!("iPhone offline app"));
                                        m.insert("updatedAt".to_string(), json!(now_iso()));
                                    }
                                    if let Some(arr) =
                                        st.get_mut("incomeEntries").and_then(|v| v.as_array_mut())
                                    {
                                        arr.push(entry);
                                        changed = true;
                                        total_applied += 1;
                                    }
                                }
                            }
                        }
                        "full_profile_replace" => {
                            // Use LWW per-record merge instead of blind overwrite so desktop edits are preserved!
                            if let Some(mut incoming) = op.get("data").cloned() {
                                if incoming.get("accounts").map(|v| v.is_array()).unwrap_or(false) {
                                    // Preserve desktop's inbox & inbox_trash (screenshots sync via inbox/ queue)
                                    incoming["inbox"] = st.get("inbox").cloned().unwrap_or_else(|| json!([]));
                                    let (merged, did_change) = merge_stores_lww(&st, &incoming);
                                    st = merged;
                                    if did_change {
                                        changed = true;
                                        total_applied += 1;
                                    }
                                }
                            }
                        }
                        "plan_note" => {
                            let pl_id = as_str(&op, "id");
                            let note_add = as_str(&op, "note").trim();
                            if !note_add.is_empty() {
                                if let Some(arr) =
                                    st.get_mut("planningEntries").and_then(|v| v.as_array_mut())
                                {
                                    if let Some(pl) =
                                        arr.iter_mut().find(|x| as_str(x, "id") == pl_id)
                                    {
                                        let prev = as_str(pl, "notes").trim().to_string();
                                        let next = if prev.is_empty() {
                                            note_add.to_string()
                                        } else {
                                            format!("{prev}\n{note_add}")
                                        };
                                        if let Some(m) = pl.as_object_mut() {
                                            m.insert("notes".to_string(), json!(next));
                                            m.insert("updatedAt".to_string(), json!(now_iso()));
                                            changed = true;
                                            total_applied += 1;
                                        }
                                    }
                                }
                            }
                        }
                        _ => {}
                    }
                }
                if changed {
                    if let Err(e) = store::save_store_raw(&pid, &st) {
                        errors.push(format!("save pending edit for {pid}: {e}"));
                    }
                }
            }

            // Archive applied edit file
            let applied_dir = pending_dir.join("applied");
            let _ = fs::create_dir_all(&applied_dir);
            let mut dest = applied_dir.join(&fname);
            if dest.exists() {
                let stem = f.file_stem().and_then(|s| s.to_str()).unwrap_or("edits");
                dest = applied_dir.join(format!("{stem}_{}.json", now_millis()));
            }
            let _ = fs::rename(&f, &dest);
        }
    }
    total_applied
}

pub fn import_pending_screenshots(roots: &[PathBuf], errors: &mut Vec<String>) -> usize {
    let meta = store::load_profiles_meta();
    let valid_pids: Vec<String> = meta
        .get("profiles")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .map(|p| safe_profile_id(as_str(p, "id")))
                .collect()
        })
        .unwrap_or_else(|| vec!["default".to_string()]);
    let valid_set: HashSet<String> = valid_pids.iter().cloned().collect();

    let mut candidates: Vec<(String, PathBuf)> = Vec::new();
    let mut inbox_roots: Vec<PathBuf> = Vec::new();
    for root in roots {
        let ib = root.join("inbox");
        if !ib.exists() {
            continue;
        }
        inbox_roots.push(ib.clone());
        let Ok(entries) = fs::read_dir(&ib) else {
            continue;
        };
        let mut items: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
        items.sort();
        for item in items {
            if item.is_dir() {
                let dirname = item
                    .file_name()
                    .and_then(|s| s.to_str())
                    .unwrap_or("")
                    .to_string();
                if valid_set.contains(&dirname) {
                    if let Ok(files) = fs::read_dir(&item) {
                        let mut fs_list: Vec<PathBuf> = files.flatten().map(|e| e.path()).collect();
                        fs_list.sort();
                        for f in fs_list {
                            if f.is_file() && is_supported_image_ext(&f) {
                                candidates.push((dirname.clone(), f));
                            }
                        }
                    }
                }
            } else if item.is_file() && is_supported_image_ext(&item) {
                let stem_lower = item
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or("")
                    .to_lowercase();
                let mut matched = "default".to_string();
                for vpid in &valid_pids {
                    let vl = vpid.to_lowercase();
                    if vl != "default"
                        && (stem_lower == vl
                            || stem_lower.starts_with(&format!("{vl}-"))
                            || stem_lower.starts_with(&format!("{vl}_")))
                    {
                        matched = vpid.clone();
                        break;
                    }
                }
                candidates.push((matched, item));
            }
        }
    }

    let mut moved = 0usize;
    for (pid, fpath) in candidates {
        if !fpath.exists() || is_dataless_file(&fpath) {
            continue;
        }
        let raw = match fs::read(&fpath) {
            Ok(b) => b,
            Err(e) => {
                errors.push(format!("read pending screenshot {}: {e}", fpath.display()));
                continue;
            }
        };
        let fhash = sha256_bytes(&raw);
        let mut st = store::load_store(&pid);
        let exists = st
            .get("inbox")
            .and_then(|v| v.as_array())
            .map(|arr| arr.iter().any(|it| as_str(it, "sha256") == fhash))
            .unwrap_or(false);
        if exists {
            let _ = fs::remove_file(&fpath);
            continue;
        }

        let ext = fpath
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("jpg")
            .to_lowercase();
        let iid = format!("inb_mob_{}_{}", now_millis(), &Uuid::new_v4().simple().to_string()[..6]);
        let thumb_name = format!("{iid}.jpg");
        let thumb_path = store::profile_thumb_dir(&pid).join(&thumb_name);
        let exif_dt = extract_exif_captured_at(&raw, Some(&fpath));
        if let Err(e) = write_thumbnail(&raw, &thumb_path, &ext) {
            errors.push(format!("thumbnail {}: {e}", fpath.display()));
            continue;
        }
        let imported_at = local_hm();
        let ts = now_iso();
        let rec = json!({
            "id": iid,
            "filename": thumb_name,
            "originalName": fpath.file_name().and_then(|s| s.to_str()).unwrap_or("screenshot.jpg"),
            "mime": "image/jpeg",
            "sha256": fhash,
            "storage": "preview",
            "thumbName": thumb_name,
            "note": "Imported from iPhone",
            "done": false,
            "accountIds": [],
            "capturedAt": if exif_dt.is_empty() { imported_at.clone() } else { exif_dt.clone() },
            "dateSource": if exif_dt.is_empty() { "import" } else { "exif" },
            "createdAt": imported_at,
            "updatedAt": ts
        });
        if let Some(arr) = st.get_mut("inbox").and_then(|v| v.as_array_mut()) {
            arr.insert(0, rec);
        }
        st["updatedAt"] = json!(ts);
        if let Err(e) = store::save_store_raw(&pid, &st) {
            errors.push(format!("save inbox {pid}: {e}"));
            continue;
        }
        let _ = fs::remove_file(&fpath);
        moved += 1;
    }

    // Remove empty profile subfolders in pending/inbox/
    for ib in &inbox_roots {
        if let Ok(entries) = fs::read_dir(ib) {
            for e in entries.flatten() {
                let p = e.path();
                if p.is_dir() && fs::read_dir(&p).map(|mut it| it.next().is_none()).unwrap_or(false) {
                    let _ = fs::remove_dir(&p);
                }
            }
        }
    }

    moved
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lww_merges_unrelated_records_and_picks_newer_version() {
        let local = json!({
            "updatedAt": "2026-05-01T10:00:00.000Z",
            "accounts": [
                {"id": "a1", "bank": "Old Bank", "updatedAt": "2026-05-01T09:00:00.000Z"},
                {"id": "a2", "bank": "Local Only", "updatedAt": "2026-05-01T10:00:00.000Z"}
            ]
        });
        let remote = json!({
            "updatedAt": "2026-05-01T11:00:00.000Z",
            "accounts": [
                {"id": "a1", "bank": "Updated Bank", "updatedAt": "2026-05-01T11:00:00.000Z"},
                {"id": "a3", "bank": "Remote Only", "updatedAt": "2026-05-01T10:30:00.000Z"}
            ]
        });
        let (merged, changed) = merge_stores_lww(&local, &remote);
        assert!(changed);
        let accs = merged["accounts"].as_array().unwrap();
        assert_eq!(accs.len(), 3);
        let a1 = accs.iter().find(|a| a["id"] == "a1").unwrap();
        assert_eq!(a1["bank"], "Updated Bank");
    }

    #[test]
    fn lww_respects_tombstones_and_allows_newer_resurrection() {
        let local = json!({
            "accounts": [
                {"id": "a1", "bank": "Gone", "updatedAt": "2026-05-01T09:00:00.000Z"}
            ],
            "tombstones": {"accounts": {}}
        });
        let remote = json!({
            "accounts": [],
            "tombstones": {"accounts": {"a1": "2026-05-01T10:00:00.000Z"}}
        });
        let (merged, changed) = merge_stores_lww(&local, &remote);
        assert!(changed);
        assert_eq!(merged["accounts"].as_array().unwrap().len(), 0);

        let resurrected = json!({
            "accounts": [{"id": "a1", "bank": "Back", "updatedAt": "2026-05-01T12:00:00.000Z"}],
            "tombstones": {}
        });
        let (merged2, _) = merge_stores_lww(&merged, &resurrected);
        assert_eq!(merged2["accounts"].as_array().unwrap().len(), 1);
    }

    #[test]
    fn profiles_meta_syncs_all_profiles_and_active_selection() {
        let local = json!({
            "activeProfile": "default",
            "activeProfileUpdatedAt": "2026-05-01T09:00:00.000Z",
            "profiles": [{"id": "default", "name": "Personal", "calendarName": "BonusVault", "updatedAt": "2026-05-01T09:00:00.000Z"}],
            "deletedProfiles": {}
        });
        let remote = json!({
            "activeProfile": "prof_2",
            "activeProfileUpdatedAt": "2026-05-01T11:00:00.000Z",
            "profiles": [
                {"id": "default", "name": "Personal", "calendarName": "BonusVault", "updatedAt": "2026-05-01T09:00:00.000Z"},
                {"id": "prof_2", "name": "Partner", "calendarName": "BonusVault - Partner", "updatedAt": "2026-05-01T10:00:00.000Z"},
                {"id": "prof_3", "name": "Business", "calendarName": "BonusVault - Business", "updatedAt": "2026-05-01T10:30:00.000Z"}
            ],
            "deletedProfiles": {}
        });
        let merged = merge_profiles_meta(&local, &remote);
        assert_eq!(merged["profiles"].as_array().unwrap().len(), 3);
        assert_eq!(merged["activeProfile"], "prof_2");
    }
}
