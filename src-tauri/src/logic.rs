use crate::models::{as_bool, as_f64, as_i64, as_str, today_iso};
use chrono::{Datelike, Duration, Local, NaiveDate};
use serde_json::Value;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cycle {
    pub start: NaiveDate,
    pub due: NaiveDate,
    pub key: String,
    pub recurring: bool,
}

pub fn parse_day(val: &str) -> Option<NaiveDate> {
    let s = val.trim();
    if s.is_empty() {
        return None;
    }
    if s.len() >= 10 {
        let prefix = &s[..10];
        if let Ok(d) = NaiveDate::parse_from_str(prefix, "%Y-%m-%d") {
            return Some(d);
        }
        if let Ok(d) = NaiveDate::parse_from_str(prefix, "%m/%d/%Y") {
            return Some(d);
        }
    }
    // Support single-digit M/D/YYYY (e.g. "7/1/2026")
    let date_part = s.split(' ').next().unwrap_or(s);
    if date_part.contains('/') {
        let parts: Vec<&str> = date_part.split('/').collect();
        if parts.len() == 3 {
            if let (Ok(m), Ok(d), Ok(y)) = (
                parts[0].trim().parse::<u32>(),
                parts[1].trim().parse::<u32>(),
                parts[2].trim().parse::<i32>(),
            ) {
                if let Some(nd) = NaiveDate::from_ymd_opt(y, m, d) {
                    return Some(nd);
                }
            }
        }
    }
    if let Ok(dt) = chrono::DateTime::parse_from_rfc3339(s) {
        return Some(dt.date_naive());
    }
    None
}

/// Strictly parse a pure numeric deposit/fee requirement (e.g. "250", "$1,500.00").
/// Returns None for descriptive text like "Waive 15 efe" or "Maintain $1,500 balance"
/// so random deposits never falsely auto-satisfy non-deposit rules.
pub fn parse_pure_amount(raw: &str) -> Option<f64> {
    let s = raw.trim();
    if s.is_empty() {
        return None;
    }
    let cleaned = s.trim_start_matches('$').replace(',', "").trim().to_string();
    if cleaned.is_empty() {
        return None;
    }
    if !cleaned
        .chars()
        .all(|c| c.is_ascii_digit() || c == '.')
    {
        return None;
    }
    let v = cleaned.parse::<f64>().ok()?;
    if v > 0.0 { Some(v) } else { None }
}

/// Extract the first positive day number from strings like "15", "1-5", "1–5", "day 15", "15th".
fn parse_first_day_num(rng: &str) -> u32 {
    let mut buf = String::new();
    for ch in rng.chars() {
        if ch.is_ascii_digit() {
            buf.push(ch);
        } else if !buf.is_empty() {
            break;
        }
    }
    buf.parse::<u32>().unwrap_or(1).clamp(1, 31)
}

pub fn days_in_month(year: i32, month: u32) -> u32 {
    let (ny, nm) = if month == 12 {
        (year + 1, 1)
    } else {
        (year, month + 1)
    };
    NaiveDate::from_ymd_opt(ny, nm, 1)
        .unwrap()
        .pred_opt()
        .unwrap()
        .day()
}

pub fn month_day(year: i32, month: u32, day: u32) -> NaiveDate {
    let last = days_in_month(year, month);
    NaiveDate::from_ymd_opt(year, month, day.min(last).max(1)).unwrap()
}

pub fn add_months(d: NaiveDate, months: i32) -> NaiveDate {
    let total = d.year() * 12 + (d.month() as i32 - 1) + months;
    let y = total.div_euclid(12);
    let m = (total.rem_euclid(12) + 1) as u32;
    month_day(y, m, d.day())
}

pub fn account_name_for(acc: &Value, existing: Option<&Value>) -> String {
    let raw_open = {
        let o = as_str(acc, "openDate");
        if !o.is_empty() {
            o.to_string()
        } else if let Some(ex) = existing {
            let eo = as_str(ex, "openDate");
            if !eo.is_empty() {
                eo.to_string()
            } else {
                today_iso()
            }
        } else {
            today_iso()
        }
    };
    let compact = raw_open.replace('-', "");
    let bank = {
        let b = as_str(acc, "bank");
        if b.is_empty() { "Unknown" } else { b }
    };
    let acc_type = {
        let t = as_str(acc, "type");
        if t.is_empty() { "Account" } else { t }
    };
    format!("{bank} {acc_type} {compact}")
}

pub fn apply_after_close_reeligibility(acc: &mut Value) {
    if !as_bool(acc, "reEligible") {
        return;
    }
    let mode = as_str(acc, "reEligibleMode").to_lowercase();
    if mode != "after_close" {
        return;
    }
    let wait_days = as_i64(acc, "reEligibleWaitDays");
    let closed = parse_day(as_str(acc, "actualCloseDate"));
    if let Some(map) = acc.as_object_mut() {
        if let (Some(c), true) = (closed, wait_days > 0) {
            let d = c + Duration::days(wait_days);
            map.insert("reEligibleDate".to_string(), Value::String(d.format("%Y-%m-%d").to_string()));
        } else {
            map.insert("reEligibleDate".to_string(), Value::String(String::new()));
        }
    }
}

pub fn bv_cycle(entry: &Value, is_fee: bool, today: NaiveDate) -> Option<Cycle> {
    let freq = {
        let f = as_str(entry, "frequency");
        if !f.is_empty() {
            f.to_lowercase()
        } else if is_fee {
            let ff = as_str(entry, "feeFrequency");
            if !ff.is_empty() { ff.to_lowercase() } else { "monthly".to_string() }
        } else {
            "monthly".to_string()
        }
    };
    let rng = if is_fee {
        as_str(entry, "feeRange").trim()
    } else {
        as_str(entry, "range").trim()
    };
    let anchor = if is_fee {
        parse_day(as_str(entry, "openDate"))
    } else {
        let s = as_str(entry, "startDate");
        if !s.is_empty() {
            parse_day(s)
        } else {
            parse_day(as_str(entry, "createdAt"))
        }
    };

    if freq == "once" {
        let exact = as_str(entry, "exactDate");
        let due = if !exact.is_empty() {
            parse_day(exact)
        } else {
            parse_day(as_str(entry, "endDate"))
        }?;
        return Some(Cycle {
            start: anchor.unwrap_or_else(|| NaiveDate::from_ymd_opt(1970, 1, 1).unwrap()),
            due,
            key: due.format("%Y-%m-%d").to_string(),
            recurring: false,
        });
    }

    if freq == "custom" {
        let mut dates: Vec<NaiveDate> = entry
            .get("customDates")
            .and_then(|v| v.as_array())
            .map(|arr| {
                arr.iter()
                    .filter_map(|x| x.as_str().and_then(parse_day))
                    .collect()
            })
            .unwrap_or_default();
        if dates.is_empty() {
            return None;
        }
        dates.sort();
        let due = dates
            .iter()
            .copied()
            .find(|d| *d >= today)
            .unwrap_or_else(|| *dates.last().unwrap());
        let idx = dates.iter().position(|d| *d == due).unwrap_or(0);
        let start = if idx > 0 {
            dates[idx - 1] + Duration::days(1)
        } else {
            anchor.unwrap_or_else(|| NaiveDate::from_ymd_opt(1970, 1, 1).unwrap())
        };
        return Some(Cycle {
            start,
            due,
            key: due.format("%Y-%m-%d").to_string(),
            recurring: true,
        });
    }

    if rng.is_empty() {
        return None;
    }
    let day_num: u32 = parse_first_day_num(rng);

    if freq == "monthly" {
        let mut due = month_day(today.year(), today.month(), day_num);
        if due < today {
            due = add_months(due, 1);
        }
        let prev = add_months(due, -1);
        let mut start = prev + Duration::days(1);
        if let Some(a) = anchor {
            if a > start {
                start = a;
            }
        }
        return Some(Cycle {
            start,
            due,
            key: due.format("%Y-%m-%d").to_string(),
            recurring: true,
        });
    }

    let interval = match freq.as_str() {
        "weekly" => 7,
        "bi-weekly" => 14,
        _ => 21,
    };
    let mut first = anchor.unwrap_or_else(|| month_day(today.year(), today.month(), day_num));
    if anchor.is_none() && first > today {
        first = add_months(first, -1);
    }
    let mut due = first;
    while due < today {
        due += Duration::days(interval);
    }
    let prev = due - Duration::days(interval);
    let mut start = prev + Duration::days(1);
    if let Some(a) = anchor {
        if a > start {
            start = a;
        }
    }
    Some(Cycle {
        start,
        due,
        key: due.format("%Y-%m-%d").to_string(),
        recurring: true,
    })
}

pub fn bv_current_manual(
    entry: &mut Value,
    cycle: &Cycle,
    flag_key: &str,
    date_key: &str,
    period_key: &str,
) -> bool {
    if !as_bool(entry, flag_key) {
        return false;
    }
    let d = parse_day(as_str(entry, date_key));
    let pk = as_str(entry, period_key).to_string();
    if d.is_none() && pk.is_empty() {
        return false;
    }
    if pk == cycle.key {
        return true;
    }
    if let Some(day) = d {
        if cycle.start <= day && day <= cycle.due {
            if let Some(m) = entry.as_object_mut() {
                m.insert(period_key.to_string(), Value::String(cycle.key.clone()));
            }
            return true;
        }
    }
    false
}

fn is_general_deposit(tx_type: &str) -> bool {
    matches!(tx_type, "Deposit" | "Direct Deposit" | "Fake DD" | "Real DD")
}

fn is_strict_dd(tx_type: &str) -> bool {
    matches!(tx_type, "Direct Deposit" | "Fake DD" | "Real DD")
}

pub fn check_auto_satisfaction(store: &mut Value) {
    let today = Local::now().date_naive();
    check_auto_satisfaction_on(store, today);
}

pub fn check_auto_satisfaction_on(store: &mut Value, today: NaiveDate) {
    let txns: Vec<Value> = store
        .get("transactions")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();

    let amount_in_cycle = |account_id: &str, strict: bool, cycle: &Cycle| -> f64 {
        let mut total = 0.0;
        for t in &txns {
            if as_str(t, "accountId") != account_id {
                continue;
            }
            let ttype = as_str(t, "type");
            let qualifies = if strict {
                is_strict_dd(ttype)
            } else {
                is_general_deposit(ttype)
            };
            if !qualifies {
                continue;
            }
            if let Some(d) = parse_day(as_str(t, "date")) {
                if cycle.start <= d && d <= cycle.due && d <= today {
                    total += as_f64(t, "amount");
                }
            }
        }
        total
    };

    let today_str = today.format("%Y-%m-%d").to_string();

    if let Some(accounts) = store.get_mut("accounts").and_then(|v| v.as_array_mut()) {
        for acc in accounts.iter_mut() {
            // Fee waiver satisfaction (active accounts only)
            if as_str(acc, "status") == "active" {
                let cycle = bv_cycle(acc, true, today);
                let req_str = as_str(acc, "feeRequirement").trim().to_string();
                let req_num = parse_pure_amount(&req_str);
                let acc_id = as_str(acc, "id").to_string();
                if let Some(cycle) = cycle {
                    let manual = bv_current_manual(
                        acc,
                        &cycle,
                        "feeManuallySatisfied",
                        "feeSatisfiedDate",
                        "feeSatisfiedPeriod",
                    );
                    // Only auto-satisfy via deposits when feeRequirement is a pure numeric dollar amount.
                    // Descriptive text rules (e.g. "Waive 15 efe") respect manual satisfaction strictly.
                    let auto = match req_num {
                        Some(req) => amount_in_cycle(&acc_id, false, &cycle) >= req,
                        None => false,
                    };
                    if let Some(m) = acc.as_object_mut() {
                        m.insert("feeSatisfied".to_string(), Value::Bool(manual || auto));
                        if manual {
                            m.insert("feeSatisfiedPeriod".to_string(), Value::String(cycle.key.clone()));
                        } else if auto {
                            m.insert("feeSatisfiedDate".to_string(), Value::String(today_str.clone()));
                            m.insert("feeSatisfiedPeriod".to_string(), Value::String(cycle.key.clone()));
                        } else {
                            if let Some(prev) = m.get("feeSatisfiedDate").cloned() {
                                if prev.as_str().map(|s| !s.is_empty()).unwrap_or(false) {
                                    m.insert("lastFeeSatisfiedDate".to_string(), prev);
                                    if let Some(pp) = m.get("feeSatisfiedPeriod").cloned() {
                                        m.insert("lastFeeSatisfiedPeriod".to_string(), pp);
                                    }
                                }
                            }
                            m.insert("feeSatisfiedDate".to_string(), Value::Null);
                            m.insert("feeSatisfiedPeriod".to_string(), Value::Null);
                        }
                        if !manual {
                            m.insert("feeManuallySatisfied".to_string(), Value::Bool(false));
                        }
                        let dismissed_period = m
                            .get("feeOverdueDismissedPeriod")
                            .and_then(|x| x.as_str())
                            .unwrap_or("");
                        if !dismissed_period.is_empty() && dismissed_period != cycle.key {
                            m.insert("feeOverdueDismissed".to_string(), Value::Bool(false));
                        }
                    }
                } else if let Some(m) = acc.as_object_mut() {
                    // No recurring cycle/range configured: never clobber an explicit manual checkmark!
                    let manual = as_bool(&Value::Object(m.clone()), "feeManuallySatisfied");
                    m.insert("feeSatisfied".to_string(), Value::Bool(manual));
                    if manual {
                        let has_date = m
                            .get("feeSatisfiedDate")
                            .and_then(|x| x.as_str())
                            .map(|s| !s.is_empty())
                            .unwrap_or(false);
                        if !has_date {
                            m.insert("feeSatisfiedDate".to_string(), Value::String(today_str.clone()));
                        }
                    }
                }
            }

            // Direct Deposit requirement satisfaction
            if as_bool(acc, "directDepositManuallySatisfied") {
                if let Some(m) = acc.as_object_mut() {
                    m.insert("directDepositSatisfied".to_string(), Value::Bool(true));
                    let has_date = m
                        .get("directDepositSatisfiedDate")
                        .and_then(|x| x.as_str())
                        .map(|s| !s.is_empty())
                        .unwrap_or(false);
                    if !has_date {
                        m.insert("directDepositSatisfiedDate".to_string(), Value::String(today_str.clone()));
                    }
                }
                continue;
            }
            let req_dd = as_f64(acc, "directDepositRequired");
            let dl_str = as_str(acc, "directDepositDeadline").to_string();
            if req_dd <= 0.0 || dl_str.is_empty() {
                continue;
            }
            if let Some(deadline) = parse_day(&dl_str) {
                let opened = parse_day(as_str(acc, "openDate"))
                    .unwrap_or_else(|| NaiveDate::from_ymd_opt(1970, 1, 1).unwrap());
                let acc_id = as_str(acc, "id").to_string();
                let mut total = 0.0;
                for t in &txns {
                    if as_str(t, "accountId") == acc_id && is_strict_dd(as_str(t, "type")) {
                        if let Some(d) = parse_day(as_str(t, "date")) {
                            if opened <= d && d <= deadline && d <= today {
                                total += as_f64(t, "amount");
                            }
                        }
                    }
                }
                let satisfied = total >= req_dd;
                if let Some(m) = acc.as_object_mut() {
                    m.insert("directDepositSatisfied".to_string(), Value::Bool(satisfied));
                    if satisfied {
                        let has_date = m
                            .get("directDepositSatisfiedDate")
                            .and_then(|x| x.as_str())
                            .map(|s| !s.is_empty())
                            .unwrap_or(false);
                        if !has_date {
                            m.insert("directDepositSatisfiedDate".to_string(), Value::String(today_str.clone()));
                        }
                    } else {
                        m.insert("directDepositSatisfiedDate".to_string(), Value::Null);
                    }
                }
            }
        }
    }

    if let Some(transfers) = store.get_mut("monthlyTransfers").and_then(|v| v.as_array_mut()) {
        for tr in transfers.iter_mut() {
            let cycle = bv_cycle(tr, false, today);
            let amt = as_f64(tr, "amount");
            let Some(cycle) = cycle else {
                // No cycle/date configured yet: never clobber an explicit manual checkmark!
                let manual = as_bool(tr, "manuallySatisfied");
                if let Some(m) = tr.as_object_mut() {
                    m.insert("satisfied".to_string(), Value::Bool(manual));
                    if manual {
                        let has_date = m
                            .get("satisfiedDate")
                            .and_then(|x| x.as_str())
                            .map(|s| !s.is_empty())
                            .unwrap_or(false);
                        if !has_date {
                            m.insert("satisfiedDate".to_string(), Value::String(today_str.clone()));
                        }
                    }
                }
                continue;
            };
            let manual = bv_current_manual(
                tr,
                &cycle,
                "manuallySatisfied",
                "satisfiedDate",
                "satisfiedPeriod",
            ) || as_bool(tr, "manuallySatisfied") && cycle.start > today;
            let cat = as_str(tr, "category");
            let is_dd = matches!(cat, "Direct Deposit" | "Direct Deposit - Bonus");
            let to_id = as_str(tr, "to").to_string();
            let auto = if amt > 0.0 && cycle.start <= today {
                amount_in_cycle(&to_id, is_dd, &cycle) >= amt
            } else {
                false
            };
            if let Some(m) = tr.as_object_mut() {
                m.insert("satisfied".to_string(), Value::Bool(manual || auto));
                if manual {
                    m.insert("satisfiedPeriod".to_string(), Value::String(cycle.key.clone()));
                } else if auto {
                    m.insert("satisfiedDate".to_string(), Value::String(today_str.clone()));
                    m.insert("satisfiedPeriod".to_string(), Value::String(cycle.key.clone()));
                } else {
                    if let Some(prev) = m.get("satisfiedDate").cloned() {
                        if prev.as_str().map(|s| !s.is_empty()).unwrap_or(false) {
                            m.insert("lastSatisfiedDate".to_string(), prev);
                            if let Some(pp) = m.get("satisfiedPeriod").cloned() {
                                m.insert("lastSatisfiedPeriod".to_string(), pp);
                            }
                        }
                    }
                    m.insert("satisfiedDate".to_string(), Value::Null);
                    m.insert("satisfiedPeriod".to_string(), Value::Null);
                }
                if !manual {
                    m.insert("manuallySatisfied".to_string(), Value::Bool(false));
                }
                let dismissed_period = m
                    .get("overdueDismissedPeriod")
                    .and_then(|x| x.as_str())
                    .unwrap_or("");
                if !dismissed_period.is_empty() && dismissed_period != cycle.key {
                    m.insert("overdueDismissed".to_string(), Value::Bool(false));
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn account_naming_compacts_open_date() {
        let acc = json!({"bank": "Acme", "type": "Checking", "openDate": "2026-04-15"});
        assert_eq!(account_name_for(&acc, None), "Acme Checking 20260415");
    }

    #[test]
    fn after_close_reeligibility_waits_for_actual_close() {
        let mut acc = json!({
            "reEligible": true,
            "reEligibleMode": "after_close",
            "reEligibleWaitDays": 365,
            "actualCloseDate": "",
            "reEligibleDate": "2027-01-01"
        });
        apply_after_close_reeligibility(&mut acc);
        assert_eq!(acc["reEligibleDate"], "");

        acc["actualCloseDate"] = json!("2026-01-01");
        apply_after_close_reeligibility(&mut acc);
        assert_eq!(acc["reEligibleDate"], "2027-01-01");
    }

    #[test]
    fn monthly_cycle_clamps_end_of_month() {
        let entry = json!({"feeFrequency": "monthly", "feeRange": "31", "openDate": "2025-01-01"});
        let today = NaiveDate::from_ymd_opt(2026, 2, 10).unwrap();
        let cycle = bv_cycle(&entry, true, today).unwrap();
        assert_eq!(cycle.due, NaiveDate::from_ymd_opt(2026, 2, 28).unwrap());
    }

    #[test]
    fn manual_satisfaction_is_scoped_to_period() {
        let mut entry = json!({
            "feeManuallySatisfied": true,
            "feeSatisfiedDate": "2026-01-15",
            "feeSatisfiedPeriod": "2026-01-20"
        });
        let feb = Cycle {
            start: NaiveDate::from_ymd_opt(2026, 1, 21).unwrap(),
            due: NaiveDate::from_ymd_opt(2026, 2, 20).unwrap(),
            key: "2026-02-20".to_string(),
            recurring: true,
        };
        assert!(!bv_current_manual(
            &mut entry,
            &feb,
            "feeManuallySatisfied",
            "feeSatisfiedDate",
            "feeSatisfiedPeriod"
        ));
    }

    #[test]
    fn fee_accepts_deposit_but_dd_rejects_plain_deposit() {
        let today = NaiveDate::from_ymd_opt(2026, 3, 10).unwrap();
        let mut store = json!({
            "accounts": [{
                "id": "a1",
                "status": "active",
                "openDate": "2026-03-01",
                "feeRequirement": "500",
                "feeFrequency": "monthly",
                "feeRange": "25",
                "directDepositRequired": 500,
                "directDepositDeadline": "2026-04-01"
            }],
            "transactions": [{
                "id": "t1",
                "accountId": "a1",
                "date": "2026-03-05",
                "type": "Deposit",
                "amount": 500
            }],
            "monthlyTransfers": []
        });
        check_auto_satisfaction_on(&mut store, today);
        assert_eq!(store["accounts"][0]["feeSatisfied"], true);
        assert_ne!(store["accounts"][0]["directDepositSatisfied"], true);
    }

    #[test]
    fn text_fee_requirement_preserves_manual_and_ignores_auto() {
        let today = NaiveDate::from_ymd_opt(2026, 12, 30).unwrap();
        let mut store = json!({
            "accounts": [{
                "id": "a1",
                "status": "active",
                "openDate": "2026-12-16",
                "feeRequirement": "Waive 15 efe",
                "feeFrequency": "monthly",
                "feeRange": "15",
                "feeManuallySatisfied": true,
                "feeSatisfied": true,
                "feeSatisfiedDate": "2026-12-30",
                "feeSatisfiedPeriod": null
            }, {
                "id": "a2",
                "status": "active",
                "openDate": "2026-12-01",
                "feeRequirement": "Waive 15 efe",
                "feeFrequency": "monthly",
                "feeRange": "25",
                "feeManuallySatisfied": false,
                "feeSatisfied": false
            }],
            "transactions": [{
                "id": "t1",
                "accountId": "a2",
                "date": "2026-12-10",
                "type": "Deposit",
                "amount": 15
            }],
            "monthlyTransfers": []
        });
        check_auto_satisfaction_on(&mut store, today);
        assert_eq!(store["accounts"][0]["feeSatisfied"], true);
        assert_eq!(store["accounts"][0]["feeManuallySatisfied"], true);
        assert_eq!(store["accounts"][0]["feeSatisfiedPeriod"], "2027-01-15");
        assert_eq!(store["accounts"][1]["feeSatisfied"], false);
    }

    #[test]
    fn manual_satisfaction_preserved_without_range_or_exact_date() {
        let today = NaiveDate::from_ymd_opt(2026, 12, 30).unwrap();
        let mut store = json!({
            "accounts": [{
                "id": "a1",
                "status": "active",
                "openDate": "2026-06-19",
                "feeRequirement": "Keep open",
                "feeFrequency": "monthly",
                "feeRange": "",
                "feeManuallySatisfied": true,
                "feeSatisfied": true,
                "feeSatisfiedDate": "7/1/2026"
            }],
            "transactions": [],
            "monthlyTransfers": [{
                "id": "mt1",
                "amount": 69,
                "frequency": "once",
                "exactDate": "",
                "manuallySatisfied": true,
                "satisfied": true
            }]
        });
        check_auto_satisfaction_on(&mut store, today);
        assert_eq!(store["accounts"][0]["feeSatisfied"], true);
        assert_eq!(store["monthlyTransfers"][0]["satisfied"], true);
    }

    #[test]
    fn parse_day_and_range_handle_flexible_formats() {
        assert_eq!(parse_day("7/1/2026"), NaiveDate::from_ymd_opt(2026, 7, 1));
        assert_eq!(parse_day("2026-12-30"), NaiveDate::from_ymd_opt(2026, 12, 30));
        let entry = json!({"feeFrequency": "monthly", "feeRange": "day 15", "openDate": "2026-01-01"});
        let cycle = bv_cycle(&entry, true, NaiveDate::from_ymd_opt(2026, 12, 10).unwrap()).unwrap();
        assert_eq!(cycle.due, NaiveDate::from_ymd_opt(2026, 12, 15).unwrap());
    }
}
