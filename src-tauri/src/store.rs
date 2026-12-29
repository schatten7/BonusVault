use crate::models::{
    default_dashboard_layout, default_profiles_meta, default_store_value, ensure_profiles_meta,
    ensure_store_defaults, safe_cal_filename, safe_profile_id, AppConfig,
};
use chrono::Local;
use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};

pub fn app_data_dir() -> PathBuf {
    #[cfg(target_os = "macos")]
    {
        if let Some(home) = dirs::home_dir() {
            return home.join("Library").join("Application Support").join("BonusVault");
        }
    }
    if let Some(d) = dirs::data_dir() {
        return d.join("BonusVault");
    }
    dirs::home_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join(".bonusvault")
}

pub fn config_file() -> PathBuf {
    app_data_dir().join("app_config.json")
}

pub fn profiles_file() -> PathBuf {
    app_data_dir().join("profiles.json")
}

pub fn profiles_root() -> PathBuf {
    app_data_dir().join("profiles")
}

pub fn profile_dir(pid: &str) -> PathBuf {
    let safe = safe_profile_id(pid);
    if safe == "default" {
        app_data_dir()
    } else {
        profiles_root().join(safe)
    }
}

pub fn profile_data_file(pid: &str) -> PathBuf {
    profile_dir(pid).join("data.json")
}

pub fn profile_ics_file(pid: &str) -> PathBuf {
    profile_dir(pid).join("BonusVault.ics")
}

pub fn local_thumbs_root() -> PathBuf {
    app_data_dir().join("inbox_thumbs")
}

pub fn local_thumbs_trash_root() -> PathBuf {
    app_data_dir().join("inbox_thumbs_trash")
}

pub fn profile_thumb_dir(pid: &str) -> PathBuf {
    local_thumbs_root().join(safe_profile_id(pid))
}

pub fn profile_thumb_trash_dir(pid: &str) -> PathBuf {
    local_thumbs_trash_root().join(safe_profile_id(pid))
}

pub fn dashboard_layout_file() -> PathBuf {
    app_data_dir().join("dashboard_layout.json")
}

pub fn notifier_state_file() -> PathBuf {
    app_data_dir().join("notifier_state.json")
}

pub fn sync_log_file() -> PathBuf {
    app_data_dir().join("sync.log")
}

pub fn sync_log(msg: &str) {
    let p = sync_log_file();
    if let Some(parent) = p.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let ts = Local::now().format("%Y-%m-%d %H:%M:%S");
    let line = format!("[{ts}] {msg}\n");
    if let Ok(mut f) = fs::OpenOptions::new().create(true).append(true).open(&p) {
        use std::io::Write;
        let _ = f.write_all(line.as_bytes());
    }
}

pub fn write_json_atomic(path: &Path, val: &Value) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("create dir failed: {e}"))?;
    }
    let tmp = path.with_extension("json.tmp");
    let bytes = serde_json::to_vec_pretty(val).map_err(|e| format!("json encode failed: {e}"))?;
    fs::write(&tmp, bytes).map_err(|e| format!("write tmp failed: {e}"))?;
    fs::rename(&tmp, path).map_err(|e| format!("rename failed: {e}"))?;
    Ok(())
}

pub fn load_config() -> AppConfig {
    let p = config_file();
    if !p.exists() {
        // If existing local data already exists (e.g. upgrading from old BonusVault.app on macOS),
        // default onboarding_completed to true after creating a safety snapshot later.
        let mut cfg = AppConfig::default();
        if profiles_file().exists() || profile_data_file("default").exists() {
            cfg.onboarding_completed = true;
        }
        return cfg;
    }
    fs::read_to_string(&p)
        .ok()
        .and_then(|s| serde_json::from_str::<AppConfig>(&s).ok())
        .unwrap_or_default()
}

pub fn save_config(cfg: &AppConfig) -> Result<(), String> {
    let val = serde_json::to_value(cfg).map_err(|e| e.to_string())?;
    write_json_atomic(&config_file(), &val)
}

pub fn load_profiles_meta() -> Value {
    let _ = fs::create_dir_all(app_data_dir());
    let p = profiles_file();
    if !p.exists() {
        return default_profiles_meta();
    }
    let mut meta: Value = fs::read_to_string(&p)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_else(default_profiles_meta);
    ensure_profiles_meta(&mut meta);
    meta
}

pub fn save_profiles_meta(meta: &Value) -> Result<(), String> {
    write_json_atomic(&profiles_file(), meta)
}

pub fn active_profile() -> Value {
    let meta = load_profiles_meta();
    let aid = meta
        .get("activeProfile")
        .and_then(|x| x.as_str())
        .unwrap_or("default");
    if let Some(arr) = meta.get("profiles").and_then(|x| x.as_array()) {
        if let Some(found) = arr
            .iter()
            .find(|p| p.get("id").and_then(|x| x.as_str()) == Some(aid))
        {
            return found.clone();
        }
        if let Some(first) = arr.first() {
            return first.clone();
        }
    }
    json!({"id": "default", "name": "Default", "calendarName": "BonusVault"})
}

pub fn active_profile_id() -> String {
    active_profile()
        .get("id")
        .and_then(|x| x.as_str())
        .unwrap_or("default")
        .to_string()
}

pub fn active_profile_name() -> String {
    active_profile()
        .get("name")
        .and_then(|x| x.as_str())
        .unwrap_or("Default")
        .to_string()
}

pub fn active_calendar_name() -> String {
    let p = active_profile();
    let cal = p.get("calendarName").and_then(|x| x.as_str()).unwrap_or("");
    if !cal.is_empty() {
        cal.to_string()
    } else if p.get("id").and_then(|x| x.as_str()) == Some("default") {
        "BonusVault".to_string()
    } else {
        format!(
            "BonusVault - {}",
            p.get("name").and_then(|x| x.as_str()).unwrap_or("Profile")
        )
    }
}

pub fn load_store(pid: &str) -> Value {
    let df = profile_data_file(pid);
    if !df.exists() {
        let data = default_store_value();
        let _ = write_json_atomic(&df, &data);
        return data;
    }
    let mut data: Value = fs::read_to_string(&df)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_else(default_store_value);
    ensure_store_defaults(&mut data);
    data
}

pub fn save_store_raw(pid: &str, store: &Value) -> Result<(), String> {
    write_json_atomic(&profile_data_file(pid), store)
}

pub fn icloud_root_dir() -> Option<PathBuf> {
    let home = dirs::home_dir()?;
    #[cfg(target_os = "macos")]
    {
        let root = home
            .join("Library")
            .join("Mobile Documents")
            .join("com~apple~CloudDocs");
        if root.exists() {
            return Some(root);
        }
    }
    #[cfg(target_os = "windows")]
    {
        for candidate in [
            home.join("iCloudDrive"),
            home.join("Apple").join("iCloudDrive"),
        ] {
            if candidate.exists() {
                return Some(candidate);
            }
        }
    }
    None
}

pub fn detect_icloud_dir() -> Option<PathBuf> {
    icloud_root_dir().map(|root| root.join("BonusVault"))
}

fn clean_path_str(p: &Path) -> String {
    let s = p.to_string_lossy().to_string();
    let trimmed = s.trim_end_matches(|c| c == '/' || c == '\\');
    if trimmed.is_empty() { s } else { trimmed.to_string() }
}

fn is_known_root_folder_name(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    matches!(
        lower.as_str(),
        "com~apple~clouddocs"
            | "iclouddrive"
            | "dropbox"
            | "onedrive"
            | "google drive"
            | "my drive"
            | "nextcloud"
            | "owncloud"
            | "desktop"
            | "documents"
            | "downloads"
    ) || lower.starts_with("onedrive - ")
        || lower.starts_with("onedrive – ")
}

/// Normalize a user-chosen sync folder so BonusVault never litters the root of
/// iCloud Drive / Dropbox / OneDrive / Google Drive / Documents / Desktop.
/// Returns `(effective_path, is_icloud, was_auto_nested)`.
pub fn normalize_sync_folder(path: &Path) -> (PathBuf, bool, bool) {
    let cleaned = PathBuf::from(clean_path_str(path));
    let cleaned_key = clean_path_str(&cleaned);

    // Check against detected iCloud Drive root and BonusVault subfolder.
    if let Some(root) = icloud_root_dir() {
        let root_key = clean_path_str(&root);
        let bv_path = root.join("BonusVault");
        let bv_key = clean_path_str(&bv_path);
        if cleaned_key == root_key {
            return (bv_path, true, true);
        }
        if cleaned_key == bv_key {
            return (bv_path, true, false);
        }
    }

    // Also match the canonical macOS CloudDocs path string even if TCC hadn't
    // made it visible before the user selected it.
    let lower_full = cleaned_key.to_ascii_lowercase().replace('\\', "/");
    let is_cloud_docs_root = lower_full.ends_with("/library/mobile documents/com~apple~clouddocs");
    let is_cloud_docs_bv =
        lower_full.ends_with("/library/mobile documents/com~apple~clouddocs/bonusvault");
    if is_cloud_docs_root {
        return (cleaned.join("BonusVault"), true, true);
    }
    if is_cloud_docs_bv {
        return (cleaned, true, false);
    }

    // If it already contains BonusVault sync data, respect it as-is.
    if cleaned.join("profiles.json").exists() || cleaned.join("profiles").is_dir() {
        return (cleaned, false, false);
    }

    let is_home = dirs::home_dir()
        .map(|h| clean_path_str(&h) == cleaned_key)
        .unwrap_or(false);
    let base_name = cleaned
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("");
    if is_home || is_known_root_folder_name(base_name) {
        return (cleaned.join("BonusVault"), false, true);
    }

    (cleaned, false, false)
}

pub fn scriptable_docs_dir() -> Option<PathBuf> {
    #[cfg(target_os = "macos")]
    {
        let home = dirs::home_dir()?;
        let p = home
            .join("Library")
            .join("Mobile Documents")
            .join("iCloud~dk~simonbs~Scriptable")
            .join("Documents");
        if p.exists() {
            return Some(p);
        }
    }
    None
}

pub fn active_sync_root(cfg: &AppConfig) -> Option<PathBuf> {
    match &cfg.sync_folder {
        None => detect_icloud_dir(),
        Some(s) if s.trim().is_empty() => None,
        Some(s) => Some(expand_tilde(s.trim())),
    }
}

pub fn expand_tilde(path_str: &str) -> PathBuf {
    if let Some(rest) = path_str.strip_prefix("~/") {
        if let Some(home) = dirs::home_dir() {
            return home.join(rest);
        }
    } else if path_str == "~" {
        if let Some(home) = dirs::home_dir() {
            return home;
        }
    }
    PathBuf::from(path_str)
}

pub fn active_sheets_dir(store: Option<&Value>, cfg: &AppConfig) -> PathBuf {
    if let Some(st) = store {
        let custom = st
            .get("settings")
            .and_then(|s| s.get("bvSheetsDir"))
            .and_then(|x| x.as_str())
            .unwrap_or("")
            .trim();
        if !custom.is_empty()
            && !custom.to_lowercase().starts_with("http://")
            && !custom.to_lowercase().starts_with("https://")
        {
            return expand_tilde(custom);
        }
    }
    if let Some(sync_root) = active_sync_root(cfg) {
        return sync_root.join("sheets");
    }
    app_data_dir().join("sheets")
}

pub fn profile_xlsx_path(store: &Value, cfg: &AppConfig, pid: &str, pname: &str) -> PathBuf {
    let safe_name = safe_cal_filename(if pname.is_empty() { pid } else { pname });
    active_sheets_dir(Some(store), cfg).join(format!("BonusVault - {safe_name}.xlsx"))
}

pub fn save_safety_backup(pid: &str, label: &str, store: &Value) -> Result<PathBuf, String> {
    let bdir = app_data_dir().join("backups").join(safe_profile_id(pid));
    fs::create_dir_all(&bdir).map_err(|e| e.to_string())?;
    let ts = Local::now().format("%Y-%m-%d_%H%M%S");
    let bpath = bdir.join(format!("{label}-{ts}.json"));
    let mut snap = store.clone();
    if let Some(m) = snap.as_object_mut() {
        m.insert("backupVersion".to_string(), json!(10));
        m.insert("safetyLabel".to_string(), json!(label));
        m.insert("savedAt".to_string(), json!(crate::models::now_iso()));
    }
    write_json_atomic(&bpath, &snap)?;

    // Keep newest 10 safety snapshots
    if let Ok(entries) = fs::read_dir(&bdir) {
        let mut files: Vec<_> = entries
            .filter_map(|e| e.ok())
            .map(|e| e.path())
            .filter(|p| p.extension().and_then(|x| x.to_str()) == Some("json"))
            .collect();
        files.sort_by_key(|p| {
            std::cmp::Reverse(
                fs::metadata(p)
                    .and_then(|m| m.modified())
                    .unwrap_or(std::time::SystemTime::UNIX_EPOCH),
            )
        });
        for old in files.into_iter().skip(10) {
            let _ = fs::remove_file(old);
        }
    }
    Ok(bpath)
}

pub fn load_dashboard_layout_raw() -> Value {
    let p = dashboard_layout_file();
    let default_order = ["accounts", "bonuses", "interventions"];
    if !p.exists() {
        return default_dashboard_layout();
    }
    let raw: Value = fs::read_to_string(&p)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_else(default_dashboard_layout);
    let mut order: Vec<String> = raw
        .get("order")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|x| x.as_str())
                .filter(|k| default_order.contains(k))
                .map(|s| s.to_string())
                .collect()
        })
        .unwrap_or_default();
    for k in default_order {
        if !order.iter().any(|x| x == k) {
            order.push(k.to_string());
        }
    }
    let cbp = raw
        .get("collapsedByProfile")
        .filter(|v| v.is_object())
        .cloned()
        .unwrap_or_else(|| json!({}));
    json!({
        "order": order,
        "collapsedByProfile": cbp
    })
}

pub fn get_dashboard_layout(pid: &str) -> Value {
    let raw = load_dashboard_layout_raw();
    let default_order = ["accounts", "bonuses", "interventions"];
    let prof_col = raw["collapsedByProfile"].get(pid);
    let mut collapsed = serde_json::Map::new();
    for k in default_order {
        let v = prof_col
            .and_then(|c| c.get(k))
            .and_then(|x| x.as_bool())
            .unwrap_or(false);
        collapsed.insert(k.to_string(), Value::Bool(v));
    }
    json!({
        "order": raw["order"],
        "collapsed": Value::Object(collapsed)
    })
}

pub fn save_dashboard_layout(pid: &str, patch: &Value) -> Result<Value, String> {
    let default_order = ["accounts", "bonuses", "interventions"];
    let mut raw = load_dashboard_layout_raw();
    if let Some(arr) = patch.get("order").and_then(|v| v.as_array()) {
        let mut order: Vec<String> = arr
            .iter()
            .filter_map(|x| x.as_str())
            .filter(|k| default_order.contains(k))
            .map(|s| s.to_string())
            .collect();
        for k in default_order {
            if !order.iter().any(|x| x == k) {
                order.push(k.to_string());
            }
        }
        raw["order"] = json!(order);
    }
    if let Some(col_patch) = patch.get("collapsed").and_then(|v| v.as_object()) {
        let cbp = raw["collapsedByProfile"].as_object_mut().unwrap();
        let mut cur = cbp
            .get(pid)
            .and_then(|v| v.as_object())
            .cloned()
            .unwrap_or_default();
        for k in default_order {
            if let Some(b) = col_patch.get(k).and_then(|x| x.as_bool()) {
                cur.insert(k.to_string(), Value::Bool(b));
            }
        }
        cbp.insert(pid.to_string(), Value::Object(cur));
    }
    write_json_atomic(&dashboard_layout_file(), &raw)?;
    Ok(get_dashboard_layout(pid))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalize_sync_folder_nests_cloud_and_user_roots() {
        let (p, is_icloud, nested) = normalize_sync_folder(Path::new(
            "/Users/alice/Library/Mobile Documents/com~apple~CloudDocs",
        ));
        assert_eq!(
            p,
            PathBuf::from("/Users/alice/Library/Mobile Documents/com~apple~CloudDocs/BonusVault")
        );
        assert!(is_icloud);
        assert!(nested);

        let (p2, is_icloud2, nested2) = normalize_sync_folder(Path::new(
            "/Users/alice/Library/Mobile Documents/com~apple~CloudDocs/BonusVault",
        ));
        assert_eq!(
            p2,
            PathBuf::from("/Users/alice/Library/Mobile Documents/com~apple~CloudDocs/BonusVault")
        );
        assert!(is_icloud2);
        assert!(!nested2);

        let (p3, is_icloud3, nested3) = normalize_sync_folder(Path::new("/Users/alice/Dropbox"));
        assert_eq!(p3, PathBuf::from("/Users/alice/Dropbox/BonusVault"));
        assert!(!is_icloud3);
        assert!(nested3);

        let (p4, is_icloud4, nested4) =
            normalize_sync_folder(Path::new("/Users/alice/Sync/MyCustomVault"));
        assert_eq!(p4, PathBuf::from("/Users/alice/Sync/MyCustomVault"));
        assert!(!is_icloud4);
        assert!(!nested4);
    }
}
