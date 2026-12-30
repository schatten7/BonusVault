use chrono::{Local, SecondsFormat, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};

pub fn now_iso() -> String {
    Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true)
}

pub fn today_iso() -> String {
    Local::now().format("%Y-%m-%d").to_string()
}

pub fn local_hm() -> String {
    Local::now().format("%Y-%m-%d %H:%M").to_string()
}

pub fn now_millis() -> i64 {
    Utc::now().timestamp_millis()
}

pub fn safe_filename(raw: &str) -> String {
    let base = std::path::Path::new(raw)
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .trim();
    let cleaned: String = base
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '.' || c == '_' || c == '-' {
                c
            } else {
                '_'
            }
        })
        .collect();
    if cleaned.is_empty() || cleaned == "." || cleaned == ".." {
        "file".to_string()
    } else {
        cleaned
    }
}

pub fn safe_profile_id(raw: &str) -> String {
    let cleaned: String = raw
        .trim()
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
        .collect();
    if cleaned.is_empty() {
        "default".to_string()
    } else {
        cleaned
    }
}

pub fn safe_cal_filename(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|c| match c {
            '\\' | '/' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '-',
            _ => c,
        })
        .collect();
    let trimmed = cleaned.trim();
    if trimmed.is_empty() {
        "Default".to_string()
    } else {
        trimmed.to_string()
    }
}

pub fn slugify(name: &str) -> String {
    let mut out = String::new();
    let mut prev_dash = false;
    for c in name.trim().to_lowercase().chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c);
            prev_dash = false;
        } else if !prev_dash && !out.is_empty() {
            out.push('-');
            prev_dash = true;
        }
    }
    let trimmed = out.trim_matches('-').to_string();
    if trimmed.is_empty() {
        "profile".to_string()
    } else {
        trimmed
    }
}

pub fn as_str<'a>(v: &'a Value, key: &str) -> &'a str {
    v.get(key).and_then(|x| x.as_str()).unwrap_or("")
}

pub fn as_f64(v: &Value, key: &str) -> f64 {
    match v.get(key) {
        Some(Value::Number(n)) => n.as_f64().unwrap_or(0.0),
        Some(Value::String(s)) => s.trim().parse::<f64>().unwrap_or(0.0),
        Some(Value::Bool(b)) => {
            if *b {
                1.0
            } else {
                0.0
            }
        }
        _ => 0.0,
    }
}

pub fn as_i64(v: &Value, key: &str) -> i64 {
    match v.get(key) {
        Some(Value::Number(n)) => n.as_i64().unwrap_or_else(|| n.as_f64().unwrap_or(0.0) as i64),
        Some(Value::String(s)) => s.trim().parse::<f64>().unwrap_or(0.0) as i64,
        _ => 0,
    }
}

pub fn as_bool(v: &Value, key: &str) -> bool {
    match v.get(key) {
        Some(Value::Bool(b)) => *b,
        Some(Value::String(s)) => matches!(s.trim().to_lowercase().as_str(), "true" | "1" | "yes"),
        Some(Value::Number(n)) => n.as_f64().unwrap_or(0.0) != 0.0,
        _ => false,
    }
}

pub fn stamp_updated(obj: &mut Value) {
    if let Some(map) = obj.as_object_mut() {
        map.insert("updatedAt".to_string(), Value::String(now_iso()));
    }
}

pub fn record_timestamp(v: &Value) -> String {
    for k in ["updatedAt", "lastEditedAt", "deletedAt", "doneAt", "createdAt"] {
        if let Some(s) = v.get(k).and_then(|x| x.as_str()) {
            let t = s.trim();
            if !t.is_empty() {
                return t.to_string();
            }
        }
    }
    String::new()
}

pub fn default_store_value() -> Value {
    json!({
        "backupVersion": 10,
        "updatedAt": now_iso(),
        "accounts": [],
        "transactions": [],
        "monthlyTransfers": [],
        "planningEntries": [],
        "incomeEntries": [],
        "incomeArchive": [],
        "portalOffers": [],
        "portalOffersArchive": [],
        "inbox": [],
        "inbox_trash": [],
        "customCalendarEvents": [],
        "calendarEventNotes": {},
        "tombstones": {
            "accounts": {},
            "transactions": {},
            "monthlyTransfers": {},
            "planningEntries": {},
            "incomeEntries": {},
            "incomeArchive": {},
            "portalOffers": {},
            "portalOffersArchive": {},
            "inbox": {},
            "customCalendarEvents": {}
        },
        "settings": {
            "upcomingDaysThreshold": 10,
            "showDismissedInUpcoming": true,
            "hideEmptyFeeRequirements": false,
            "bonusVaultViewMode": "simple",
            "bvWebsiteName": "BonusVault",
            "bvTutorialCompleted": true,
            "bvHistorySpreadsheetId": "local-desktop-ledger"
        },
        "themeSettings": {
            "accentColor": "#00ff9d",
            "useAccentForAccountNames": true,
            "appearance": "dark",
            "mode": "custom"
        },
        "interventionColors": {
            "mode": "default",
            "typeColors": {
                "Fee": "#ff6b6b",
                "Transfer": "#4ecdc4",
                "Direct Deposit": "#2ed573",
                "Account Close": "#a29bfe"
            },
            "statusColors": {
                "today": "#ffaa00",
                "soon": "#ffd93d",
                "far": "#aaaaaa",
                "overdue": "#ff5555"
            }
        }
    })
}

pub fn ensure_store_defaults(store: &mut Value) {
    let base = default_store_value();
    if !store.is_object() {
        *store = base;
        return;
    }
    let map = store.as_object_mut().unwrap();
    if let Some(base_map) = base.as_object() {
        for (k, v) in base_map {
            if !map.contains_key(k) {
                map.insert(k.clone(), v.clone());
            }
        }
    }
    if !map.get("tombstones").map(|v| v.is_object()).unwrap_or(false) {
        map.insert("tombstones".to_string(), json!({}));
    }
}

pub fn default_profiles_meta() -> Value {
    let ts = now_iso();
    json!({
        "activeProfile": "default",
        "activeProfileUpdatedAt": ts,
        "profiles": [
            {
                "id": "default",
                "name": "Default",
                "calendarName": "BonusVault",
                "updatedAt": ts
            }
        ],
        "deletedProfiles": {}
    })
}

pub fn ensure_profiles_meta(meta: &mut Value) {
    let base = default_profiles_meta();
    if !meta.is_object() {
        *meta = base;
        return;
    }
    let map = meta.as_object_mut().unwrap();
    let has_profiles = map
        .get("profiles")
        .and_then(|v| v.as_array())
        .map(|a| !a.is_empty())
        .unwrap_or(false);
    if !has_profiles {
        *meta = base;
        return;
    }
    if !map.contains_key("activeProfile") {
        let first_id = map["profiles"][0]
            .get("id")
            .and_then(|x| x.as_str())
            .unwrap_or("default")
            .to_string();
        map.insert("activeProfile".to_string(), Value::String(first_id));
    }
    if !map.contains_key("activeProfileUpdatedAt") {
        map.insert("activeProfileUpdatedAt".to_string(), Value::String(now_iso()));
    }
    if !map.get("deletedProfiles").map(|v| v.is_object()).unwrap_or(false) {
        map.insert("deletedProfiles".to_string(), json!({}));
    }
    // Ensure every profile has updatedAt and calendarName
    if let Some(arr) = map.get_mut("profiles").and_then(|v| v.as_array_mut()) {
        for p in arr.iter_mut() {
            if let Some(pm) = p.as_object_mut() {
                if !pm.contains_key("calendarName") {
                    let pid = pm.get("id").and_then(|x| x.as_str()).unwrap_or("default");
                    let pname = pm.get("name").and_then(|x| x.as_str()).unwrap_or("Default");
                    let cal = if pid == "default" {
                        "BonusVault".to_string()
                    } else {
                        format!("BonusVault - {pname}")
                    };
                    pm.insert("calendarName".to_string(), Value::String(cal));
                }
                if !pm.contains_key("updatedAt") {
                    pm.insert("updatedAt".to_string(), Value::String(String::new()));
                }
            }
        }
    }
}

pub fn default_dashboard_layout() -> Value {
    json!({
        "order": ["accounts", "bonuses", "interventions"],
        "collapsedByProfile": {}
    })
}

pub fn merge_maps_shallow(base: &mut Map<String, Value>, patch: &Map<String, Value>) {
    for (k, v) in patch {
        base.insert(k.clone(), v.clone());
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppConfig {
    /// None = auto-detect iCloud Drive; Some("") = local-only; Some(path) = custom sync folder
    pub sync_folder: Option<String>,
    pub onboarding_completed: bool,
    pub tray_enabled: bool,
    pub notifications_enabled: bool,
    pub notify_days_ahead: i64,
    pub ntfy_topic: String,
    pub legacy_prompt_dismissed: bool,
    #[serde(default)]
    pub caldav_enabled: bool,
    #[serde(default)]
    pub caldav_url: String,
    #[serde(default)]
    pub caldav_username: String,
    #[serde(default)]
    pub caldav_password: String,
    /// None = not asked yet; Some("auto") = check on startup; Some("manual") = manual only
    #[serde(default)]
    pub auto_update_mode: Option<String>,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            sync_folder: None,
            onboarding_completed: false,
            tray_enabled: true,
            notifications_enabled: true,
            notify_days_ahead: 3,
            ntfy_topic: String::new(),
            legacy_prompt_dismissed: false,
            caldav_enabled: false,
            caldav_url: String::new(),
            caldav_username: String::new(),
            caldav_password: String::new(),
            auto_update_mode: None,
        }
    }
}

/// Clean fictional sample data for the first-run "Try Sample Data" action.
pub fn sample_store_value() -> Value {
    let today = chrono::Local::now().date_naive();
    let d_minus_45 = (today - chrono::Duration::days(45)).format("%Y-%m-%d").to_string();
    let d_minus_30 = (today - chrono::Duration::days(30)).format("%Y-%m-%d").to_string();
    let d_minus_120 = (today - chrono::Duration::days(120)).format("%Y-%m-%d").to_string();
    let d_minus_20 = (today - chrono::Duration::days(20)).format("%Y-%m-%d").to_string();
    let d_plus_15 = (today + chrono::Duration::days(15)).format("%Y-%m-%d").to_string();
    let d_plus_45 = (today + chrono::Duration::days(45)).format("%Y-%m-%d").to_string();
    let d_plus_60 = (today + chrono::Duration::days(60)).format("%Y-%m-%d").to_string();
    let year = today.format("%Y").to_string().parse::<i64>().unwrap_or(2026);
    let ts = now_iso();
    let open1_compact = d_minus_45.replace('-', "");
    let open2_compact = d_minus_120.replace('-', "");

    let mut store = default_store_value();
    store["accounts"] = json!([
        {
            "id": "acc_sample_1",
            "accountName": format!("Northstar Bank Checking {open1_compact}"),
            "bank": "Northstar Bank",
            "type": "Checking",
            "status": "active",
            "openDate": d_minus_45,
            "closeDate": d_plus_45,
            "actualCloseDate": "",
            "planToClose": true,
            "promoBonus": 400,
            "interest": 0,
            "otherTaxable": 0,
            "expectedBonusDate": d_plus_15,
            "bonusReceived": false,
            "bonusReceivedDate": "",
            "directDepositRequired": 1500,
            "directDepositDeadline": d_plus_15,
            "directDepositSatisfied": false,
            "directDepositManuallySatisfied": false,
            "directDepositSatisfiedDate": "",
            "fakeDD": false,
            "fakeDDSource": "",
            "feeRequirement": "500",
            "feeFrequency": "monthly",
            "feeRange": "1-15",
            "feeSatisfied": false,
            "feeManuallySatisfied": false,
            "feeSatisfiedDate": "",
            "feeSatisfiedPeriod": "",
            "feeOverdueDismissed": false,
            "minimumBalance": 0,
            "reEligible": true,
            "reEligibleMode": "after_close",
            "reEligibleWaitDays": 365,
            "reEligibleDate": "",
            "usesChexSystems": true,
            "usesEWS": false,
            "doctorOfCreditLink": "",
            "notes": "Sample checking bonus — $1,500 direct deposit required within 60 days.",
            "createdAt": ts,
            "updatedAt": ts
        },
        {
            "id": "acc_sample_2",
            "accountName": format!("Harbor Credit Union Savings {open2_compact}"),
            "bank": "Harbor Credit Union",
            "type": "Savings",
            "status": "inactive",
            "openDate": d_minus_120,
            "closeDate": d_minus_20,
            "actualCloseDate": d_minus_20,
            "planToClose": true,
            "promoBonus": 250,
            "interest": 18.42,
            "otherTaxable": 0,
            "expectedBonusDate": d_minus_30,
            "bonusReceived": true,
            "bonusReceivedDate": d_minus_30,
            "directDepositRequired": 0,
            "directDepositDeadline": "",
            "directDepositSatisfied": false,
            "directDepositManuallySatisfied": false,
            "feeRequirement": "",
            "feeFrequency": "monthly",
            "feeRange": "",
            "minimumBalance": 0,
            "reEligible": true,
            "reEligibleMode": "after_close",
            "reEligibleWaitDays": 180,
            "reEligibleDate": (today + chrono::Duration::days(160)).format("%Y-%m-%d").to_string(),
            "usesChexSystems": false,
            "usesEWS": false,
            "notes": "Sample closed account showing automatic after-close re-eligibility date.",
            "createdAt": ts,
            "updatedAt": ts
        }
    ]);
    store["transactions"] = json!([
        {
            "id": "txn_sample_1",
            "accountId": "acc_sample_1",
            "date": d_minus_30,
            "type": "Direct Deposit",
            "amount": 750,
            "notes": "Sample payroll deposit (1 of 2)",
            "updatedAt": ts
        }
    ]);
    store["monthlyTransfers"] = json!([
        {
            "id": "mt_sample_1",
            "description": "Fee waiver ACH push",
            "from": "Main Checking",
            "to": "acc_sample_1",
            "toName": format!("Northstar Bank Checking {open1_compact}"),
            "amount": 500,
            "frequency": "monthly",
            "range": "10",
            "exactDate": "",
            "customDates": [],
            "category": "Monthly Service Fee",
            "satisfied": false,
            "manuallySatisfied": false,
            "satisfiedPeriod": "",
            "overdueDismissed": false,
            "createdAt": ts,
            "updatedAt": ts
        }
    ]);
    store["planningEntries"] = json!([
        {
            "id": "plan_sample_1",
            "bank": "Summit National Bank",
            "bonusAmount": 350,
            "openDate": d_plus_60,
            "keepOpenDays": 90,
            "closeDate": (today + chrono::Duration::days(150)).format("%Y-%m-%d").to_string(),
            "expectedBonusDate": (today + chrono::Duration::days(120)).format("%Y-%m-%d").to_string(),
            "reEligible": true,
            "reEligibleWaitDays": 365,
            "usesChexSystems": true,
            "usesEWS": false,
            "hasMonthlyFee": true,
            "avoidFeeMethod": "$500/mo direct deposit or $1,500 daily balance",
            "earlyTerminationFee": 0,
            "fakeDD": false,
            "fakeDDSource": "",
            "doctorOfCreditLink": "",
            "notes": "Sample planned offer — safe to edit or delete anytime.",
            "createdAt": ts,
            "updatedAt": ts
        }
    ]);
    store["incomeEntries"] = json!([
        {
            "id": "bvi_sample_1",
            "tab": "Bonuses & Referrals",
            "bank": "Harbor Credit Union",
            "accountId": "acc_sample_2",
            "transactionId": "",
            "origin": "Sample Data",
            "category": "Bank bonus",
            "amount": 250,
            "countedIncome": 250,
            "status": "Received",
            "taxYear": year,
            "taxForm": "1099-INT",
            "receivedDate": d_minus_30,
            "expectedDate": "",
            "notes": "Sample received bonus.",
            "updatedAt": ts
        },
        {
            "id": "bvi_sample_2",
            "tab": "Bonuses & Referrals",
            "bank": "Northstar Bank",
            "accountId": "acc_sample_1",
            "transactionId": "",
            "origin": "Sample Data",
            "category": "Bank bonus",
            "amount": 400,
            "countedIncome": 0,
            "status": "Expected",
            "taxYear": year,
            "taxForm": "1099-INT",
            "receivedDate": "",
            "expectedDate": d_plus_15,
            "notes": "Sample pending bonus (not counted until received).",
            "updatedAt": ts
        },
        {
            "id": "bvi_sample_3",
            "tab": "Interest & Rewards",
            "bank": "Harbor Credit Union",
            "accountId": "acc_sample_2",
            "transactionId": "",
            "origin": "Sample Data",
            "category": "Normal interest",
            "amount": 18.42,
            "countedIncome": 18.42,
            "status": "Received",
            "taxYear": year,
            "taxForm": "1099-INT",
            "receivedDate": d_minus_20,
            "expectedDate": "",
            "notes": "Sample savings interest.",
            "updatedAt": ts
        }
    ]);
    store["portalOffers"] = json!([
        {
            "id": "portal_sample_1",
            "portal": "CashbackHub",
            "bankOffer": "Northstar Bank",
            "accountId": "acc_sample_1",
            "amount": 75,
            "status": "Expected",
            "startedDate": d_minus_45,
            "expectedDate": d_plus_15,
            "receivedDate": "",
            "category": "Portal bonus",
            "taxForm": "Unknown",
            "terms": "Open account via portal link and complete 1 qualifying deposit.",
            "notes": "Sample portal offer.",
            "url": "",
            "incomeEntryId": "",
            "updatedAt": ts
        }
    ]);
    store
}
