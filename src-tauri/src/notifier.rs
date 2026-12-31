use crate::logic::{bv_cycle, parse_day};
use crate::models::{as_bool, as_f64, as_str, today_iso, AppConfig};
use crate::store;
use chrono::Local;
use serde_json::{json, Value};
use std::collections::HashSet;
use std::fs;
use tauri::AppHandle;
use tauri_plugin_notification::NotificationExt;

#[derive(Debug, Clone)]
pub struct AlertItem {
    pub key: String,
    pub title: String,
    pub message: String,
}

pub fn collect_alerts(store_val: &Value, days_ahead: i64) -> Vec<AlertItem> {
    let today = Local::now().date_naive();
    let mut alerts = Vec::new();

    if let Some(accounts) = store_val.get("accounts").and_then(|v| v.as_array()) {
        for acc in accounts {
            if as_str(acc, "status") != "active" {
                continue;
            }
            let name = {
                let n = as_str(acc, "accountName");
                if !n.is_empty() { n } else { as_str(acc, "bank") }
            };
            let acc_id = as_str(acc, "id");

            let dd_req = as_f64(acc, "directDepositRequired");
            if dd_req > 0.0
                && !as_str(acc, "directDepositDeadline").is_empty()
                && !as_bool(acc, "directDepositSatisfied")
                && !as_bool(acc, "directDepositManuallySatisfied")
            {
                if let Some(dl) = parse_day(as_str(acc, "directDepositDeadline")) {
                    let diff = (dl - today).num_days();
                    if diff <= days_ahead {
                        let when = if diff < 0 {
                            "OVERDUE".to_string()
                        } else if diff == 0 {
                            "due TODAY".to_string()
                        } else {
                            format!("due in {diff}d")
                        };
                        alerts.push(AlertItem {
                            key: format!("dd_{acc_id}_{}", dl.format("%Y-%m-%d")),
                            title: format!("Direct Deposit {when}"),
                            message: format!("{name} — ${:.0} required", dd_req),
                        });
                    }
                }
            }

            if !as_str(acc, "closeDate").is_empty() && as_str(acc, "actualCloseDate").is_empty() {
                if let Some(cd) = parse_day(as_str(acc, "closeDate")) {
                    let diff = (cd - today).num_days();
                    if diff <= days_ahead {
                        let when = if diff < 0 {
                            "OVERDUE".to_string()
                        } else if diff == 0 {
                            "TODAY".to_string()
                        } else {
                            format!("in {diff}d")
                        };
                        alerts.push(AlertItem {
                            key: format!("close_{acc_id}_{}", cd.format("%Y-%m-%d")),
                            title: format!("Account Close {when}"),
                            message: name.to_string(),
                        });
                    }
                }
            }

            let fee_req_str = as_str(acc, "feeRequirement").trim();
            let has_fee_req = !fee_req_str.is_empty()
                && fee_req_str != "0"
                && !fee_req_str.eq_ignore_ascii_case("none");
            if has_fee_req
                && !as_bool(acc, "feeSatisfied")
                && !as_bool(acc, "feeManuallySatisfied")
                && !as_bool(acc, "feeOverdueDismissed")
            {
                if let Some(cycle) = bv_cycle(acc, true, today) {
                    let diff = (cycle.due - today).num_days();
                    if diff <= days_ahead {
                        let when = if diff < 0 {
                            "OVERDUE".to_string()
                        } else if diff == 0 {
                            "due TODAY".to_string()
                        } else {
                            format!("due in {diff}d")
                        };
                        alerts.push(AlertItem {
                            key: format!("fee_{acc_id}_{}", cycle.due.format("%Y-%m-%d")),
                            title: format!("Fee Requirement {when}"),
                            message: format!("{name} — {fee_req_str}"),
                        });
                    }
                }
            }
        }
    }

    if let Some(transfers) = store_val.get("monthlyTransfers").and_then(|v| v.as_array()) {
        for mt in transfers {
            if as_bool(mt, "satisfied")
                || as_bool(mt, "manuallySatisfied")
                || as_bool(mt, "overdueDismissed")
            {
                continue;
            }
            if let Some(cycle) = bv_cycle(mt, false, today) {
                let diff = (cycle.due - today).num_days();
                if diff <= days_ahead {
                    let when = if diff < 0 {
                        "OVERDUE".to_string()
                    } else if diff == 0 {
                        "TODAY".to_string()
                    } else {
                        format!("in {diff}d")
                    };
                    let label = {
                        let d = as_str(mt, "description");
                        if !d.is_empty() { d } else { "Transfer" }
                    };
                    alerts.push(AlertItem {
                        key: format!("mt_{}_{}", as_str(mt, "id"), cycle.due.format("%Y-%m-%d")),
                        title: format!("Transfer {when}"),
                        message: format!("{label} (${:.0})", as_f64(mt, "amount")),
                    });
                }
            }
        }
    }

    alerts
}

pub fn send_os_notification(app: &AppHandle, title: &str, body: &str) {
    let _ = app
        .notification()
        .builder()
        .title(format!("BonusVault: {title}"))
        .body(body)
        .show();
}

pub fn send_ntfy_push(topic: &str, title: &str, body: &str) {
    let clean = topic.trim();
    if clean.is_empty() {
        return;
    }
    let url = format!("https://ntfy.sh/{clean}");
    let header_title = format!("BonusVault: {title}");
    let _ = ureq::post(&url)
        .set("Title", &header_title)
        .set("Priority", "default")
        .timeout(std::time::Duration::from_secs(8))
        .send_string(body);
}

pub fn run_notification_check(app: &AppHandle, cfg: &AppConfig) {
    if !cfg.notifications_enabled {
        return;
    }
    let state_path = store::notifier_state_file();
    let state: Value = fs::read_to_string(&state_path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_else(|| json!({}));

    let today_str = today_iso();
    let mut sent_today: HashSet<String> = if state.get("date").and_then(|x| x.as_str()) == Some(&today_str) {
        state
            .get("sent")
            .and_then(|v| v.as_array())
            .map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect())
            .unwrap_or_default()
    } else {
        HashSet::new()
    };

    let meta = store::load_profiles_meta();
    let profiles = meta
        .get("profiles")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();
    let multi = profiles.len() > 1;
    let mut sent_any = false;

    for prof in profiles {
        let pid = as_str(&prof, "id");
        let pname = as_str(&prof, "name");
        let st = store::load_store(pid);
        for alert in collect_alerts(&st, cfg.notify_days_ahead) {
            let full_key = format!("{pid}:{}", alert.key);
            if sent_today.contains(&full_key) {
                continue;
            }
            let disp_title = if multi {
                format!("{pname} · {}", alert.title)
            } else {
                alert.title
            };
            send_os_notification(app, &disp_title, &alert.message);
            if !cfg.ntfy_topic.trim().is_empty() {
                send_ntfy_push(&cfg.ntfy_topic, &disp_title, &alert.message);
            }
            sent_today.insert(full_key);
            sent_any = true;
        }
    }

    if sent_any {
        let mut sorted: Vec<String> = sent_today.into_iter().collect();
        sorted.sort();
        let next = json!({
            "date": today_str,
            "sent": sorted
        });
        let _ = store::write_json_atomic(&state_path, &next);
    }
}
