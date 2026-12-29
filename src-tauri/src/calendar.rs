use crate::logic::{bv_cycle, parse_day};
use crate::models::{as_bool, as_f64, as_i64, as_str};
use chrono::{Duration, Local, NaiveDate, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::fs;
use std::path::Path;

pub const GOOGLE_CALENDAR_IMPORT_URL: &str =
    "https://calendar.google.com/calendar/u/0/r/settings/export";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CalendarEvent {
    pub uid: String,
    pub date: String,
    pub title: String,
    pub notes: String,
    pub kind: String,
    pub google_url: String,
}

fn fmt_money0(val: f64) -> String {
    let rounded = val.round() as i64;
    let s = rounded.abs().to_string();
    let mut out = String::new();
    for (i, ch) in s.chars().rev().enumerate() {
        if i > 0 && i % 3 == 0 {
            out.push(',');
        }
        out.push(ch);
    }
    let formatted: String = out.chars().rev().collect();
    if rounded < 0 {
        format!("-${formatted}")
    } else {
        format!("${formatted}")
    }
}

pub fn google_calendar_event_url(title: &str, date_iso: &str, notes: &str) -> String {
    let Some(d) = parse_day(date_iso) else {
        return GOOGLE_CALENDAR_IMPORT_URL.to_string();
    };
    let start = d.format("%Y%m%d").to_string();
    let end = (d + Duration::days(1)).format("%Y%m%d").to_string();
    format!(
        "https://calendar.google.com/calendar/render?action=TEMPLATE&text={}&dates={}/{}&details={}",
        urlencoding::encode(title),
        start,
        end,
        urlencoding::encode(notes)
    )
}

fn make_event(uid: String, d: NaiveDate, title: String, notes: String, kind: &str) -> CalendarEvent {
    let date_iso = d.format("%Y-%m-%d").to_string();
    let google_url = google_calendar_event_url(&title, &date_iso, &notes);
    CalendarEvent {
        uid,
        date: date_iso,
        title,
        notes,
        kind: kind.to_string(),
        google_url,
    }
}

/// Strip a trailing ` YYYYMMDD` open-date suffix appended by BonusVault account naming.
pub fn clean_display_name(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.len() > 9 {
        let split_at = trimmed.len() - 8;
        let tail = &trimmed[split_at..];
        let head = &trimmed[..split_at];
        if tail.chars().all(|c| c.is_ascii_digit())
            && head.ends_with(|c: char| c.is_ascii_whitespace())
        {
            return head.trim_end().to_string();
        }
    }
    trimmed.to_string()
}

fn format_title(profile_prefix: Option<&str>, action_title: String) -> String {
    match profile_prefix.map(str::trim).filter(|s| !s.is_empty()) {
        Some(p) => format!("{p} — {action_title}"),
        None => action_title,
    }
}

pub fn collect_events(store: &Value, profile_prefix: Option<&str>) -> Vec<CalendarEvent> {
    let today = Local::now().date_naive();
    let mut events = Vec::new();
    let accounts = store
        .get("accounts")
        .and_then(|v| v.as_array())
        .map(|a| a.as_slice())
        .unwrap_or(&[]);

    for acc in accounts {
        let name = {
            let n = as_str(acc, "accountName");
            if !n.is_empty() {
                n
            } else {
                let b = as_str(acc, "bank");
                if !b.is_empty() { b } else { "Account" }
            }
        };
        let display_name = clean_display_name(name);
        let acc_id = as_str(acc, "id");

        if as_str(acc, "status") == "active" {
            let dd_req = as_f64(acc, "directDepositRequired");
            if dd_req > 0.0
                && !as_str(acc, "directDepositDeadline").is_empty()
                && !as_bool(acc, "directDepositSatisfied")
                && !as_bool(acc, "directDepositManuallySatisfied")
            {
                if let Some(d) = parse_day(as_str(acc, "directDepositDeadline")) {
                    events.push(make_event(
                        format!("bv-dd-{acc_id}-{}", d.format("%Y-%m-%d")),
                        d,
                        format_title(
                            profile_prefix,
                            format!("Direct Deposit: {display_name} ({})", fmt_money0(dd_req)),
                        ),
                        format!("Direct deposit of ${dd_req:.2} required for {name}."),
                        "Direct Deposit",
                    ));
                }
            }

            let fee_req = as_f64(acc, "feeRequirement");
            if fee_req > 0.0
                && !as_bool(acc, "feeSatisfied")
                && !as_bool(acc, "feeManuallySatisfied")
                && !as_bool(acc, "feeOverdueDismissed")
            {
                if let Some(cycle) = bv_cycle(acc, true, today) {
                    let freq = {
                        let f = as_str(acc, "feeFrequency");
                        if f.is_empty() { "monthly" } else { f }
                    };
                    events.push(make_event(
                        format!("bv-fee-{acc_id}-{}", cycle.due.format("%Y-%m-%d")),
                        cycle.due,
                        format_title(
                            profile_prefix,
                            format!("Waive Fee: {display_name} ({})", fmt_money0(fee_req)),
                        ),
                        format!(
                            "Deposit/activity requirement of ${fee_req:.2} to waive fee on {name} ({freq}, day {}).",
                            as_str(acc, "feeRange")
                        ),
                        "Fee",
                    ));
                }
            }

            if !as_str(acc, "closeDate").is_empty() && as_str(acc, "actualCloseDate").is_empty() {
                if let Some(d) = parse_day(as_str(acc, "closeDate")) {
                    events.push(make_event(
                        format!("bv-close-{acc_id}-{}", d.format("%Y-%m-%d")),
                        d,
                        format_title(profile_prefix, format!("Close {display_name}")),
                        format!("Planned close date for {name}."),
                        "Account Close",
                    ));
                }
            }

            if !as_str(acc, "expectedBonusDate").is_empty() && !as_bool(acc, "bonusReceived") {
                if let Some(d) = parse_day(as_str(acc, "expectedBonusDate")) {
                    let bonus = as_f64(acc, "promoBonus")
                        + as_f64(acc, "interest")
                        + as_f64(acc, "otherTaxable");
                    events.push(make_event(
                        format!("bv-bonus-{acc_id}-{}", d.format("%Y-%m-%d")),
                        d,
                        format_title(
                            profile_prefix,
                            format!("Bonus Expected: {display_name} ({})", fmt_money0(bonus)),
                        ),
                        format!("Expected bonus payout for {name}."),
                        "Bonus",
                    ));
                }
            }
        }

        // Re-eligibility applies to both active and closed accounts
        if as_bool(acc, "reEligible") {
            let mode = as_str(acc, "reEligibleMode").to_lowercase();
            let wait_days = as_i64(acc, "reEligibleWaitDays");
            let mut re_date: Option<NaiveDate> = None;
            let mut note = String::new();

            if mode == "manual" {
                if let Some(d) = parse_day(as_str(acc, "reEligibleDate")) {
                    re_date = Some(d);
                    note = format!("Re-eligible to open {name} again (manual date).");
                }
            } else if mode == "after_close" {
                if wait_days > 0 {
                    if let Some(closed) = parse_day(as_str(acc, "actualCloseDate")) {
                        re_date = Some(closed + Duration::days(wait_days));
                        note = format!(
                            "Re-eligible to open {name} again ({wait_days} days after actual close {}).",
                            closed.format("%Y-%m-%d")
                        );
                    }
                }
            } else if wait_days > 0 {
                let actual = parse_day(as_str(acc, "actualCloseDate"));
                let base = actual
                    .or_else(|| parse_day(as_str(acc, "closeDate")))
                    .or_else(|| parse_day(as_str(acc, "openDate")));
                if let Some(b) = base {
                    re_date = Some(b + Duration::days(wait_days));
                    let kind_lbl = if actual.is_some() {
                        "actual close"
                    } else if !as_str(acc, "closeDate").is_empty() {
                        "planned close"
                    } else {
                        "open date"
                    };
                    note = format!(
                        "Re-eligible to open {name} again ({wait_days} days after {kind_lbl} {}).",
                        b.format("%Y-%m-%d")
                    );
                }
            }

            if let Some(d) = re_date {
                events.push(make_event(
                    format!("bv-reelig-{acc_id}-{}", d.format("%Y-%m-%d")),
                    d,
                    format_title(profile_prefix, format!("Re-eligible: {display_name}")),
                    note,
                    "Re-eligibility",
                ));
            }
        }
    }

    if let Some(transfers) = store.get("monthlyTransfers").and_then(|v| v.as_array()) {
        for mt in transfers {
            if as_bool(mt, "satisfied")
                || as_bool(mt, "manuallySatisfied")
                || as_bool(mt, "overdueDismissed")
            {
                continue;
            }
            if let Some(cycle) = bv_cycle(mt, false, today) {
                let amt = as_f64(mt, "amount");
                let label = {
                    let d = as_str(mt, "description");
                    if !d.is_empty() {
                        d
                    } else {
                        let t = as_str(mt, "toName");
                        if !t.is_empty() {
                            t
                        } else {
                            let to = as_str(mt, "to");
                            if !to.is_empty() { to } else { "Transfer" }
                        }
                    }
                };
                let clean_label = clean_display_name(label);
                let amt_str = if amt > 0.0 {
                    format!(" ({})", fmt_money0(amt))
                } else {
                    String::new()
                };
                let to_disp = {
                    let tn = as_str(mt, "toName");
                    if !tn.is_empty() { tn } else { as_str(mt, "to") }
                };
                events.push(make_event(
                    format!("bv-mt-{}-{}", as_str(mt, "id"), cycle.due.format("%Y-%m-%d")),
                    cycle.due,
                    format_title(profile_prefix, format!("Transfer: {clean_label}{amt_str}")),
                    format!("{} -> {}", as_str(mt, "from"), to_disp).trim().to_string(),
                    "Transfer",
                ));
            }
        }
    }

    events.sort_by(|a, b| a.date.cmp(&b.date).then_with(|| a.title.cmp(&b.title)));
    events
}

pub fn events_hash(events: &[CalendarEvent]) -> String {
    let mut hasher = Sha256::new();
    for ev in events {
        hasher.update(ev.uid.as_bytes());
        hasher.update(b"|");
        hasher.update(ev.date.as_bytes());
        hasher.update(b"|");
        hasher.update(ev.title.as_bytes());
        hasher.update(b"|");
        hasher.update(ev.notes.as_bytes());
        hasher.update(b"\n");
    }
    hex::encode(hasher.finalize())
}

fn ics_esc(s: &str) -> String {
    s.replace('\\', "\\\\")
        .replace(';', "\\;")
        .replace(',', "\\,")
        .replace('\r', "")
        .replace('\n', "\\n")
}

pub fn write_ics(events: &[CalendarEvent], out_path: &Path, calendar_name: &str) -> Result<String, String> {
    if let Some(parent) = out_path.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let stamp = Utc::now().format("%Y%m%dT%H%M%SZ").to_string();
    let mut lines = vec![
        "BEGIN:VCALENDAR".to_string(),
        "VERSION:2.0".to_string(),
        "PRODID:-//BonusVault//Desktop//EN".to_string(),
        format!("X-WR-CALNAME:{}", ics_esc(calendar_name)),
        "CALSCALE:GREGORIAN".to_string(),
        "METHOD:PUBLISH".to_string(),
    ];
    for ev in events {
        let Some(d) = parse_day(&ev.date) else { continue };
        let d_str = d.format("%Y%m%d").to_string();
        let d_end = (d + Duration::days(1)).format("%Y%m%d").to_string();
        let summary = ics_esc(&ev.title);
        let desc = ics_esc(&ev.notes);
        lines.extend([
            "BEGIN:VEVENT".to_string(),
            format!("UID:{}@bonusvault.local", ev.uid),
            format!("DTSTAMP:{stamp}"),
            format!("DTSTART;VALUE=DATE:{d_str}"),
            format!("DTEND;VALUE=DATE:{d_end}"),
            format!("SUMMARY:{summary}"),
            format!("DESCRIPTION:{desc}"),
            "BEGIN:VALARM".to_string(),
            "ACTION:DISPLAY".to_string(),
            "TRIGGER:-P1D".to_string(),
            format!("DESCRIPTION:Tomorrow: {summary}"),
            "END:VALARM".to_string(),
            "BEGIN:VALARM".to_string(),
            "ACTION:DISPLAY".to_string(),
            "TRIGGER:PT9H".to_string(),
            format!("DESCRIPTION:Today: {summary}"),
            "END:VALARM".to_string(),
            "END:VEVENT".to_string(),
        ]);
    }
    lines.push("END:VCALENDAR".to_string());
    let content = lines.join("\r\n") + "\r\n";
    let tmp = out_path.with_extension("ics.tmp");
    fs::write(&tmp, content.as_bytes()).map_err(|e| e.to_string())?;
    fs::rename(&tmp, out_path).map_err(|e| e.to_string())?;
    Ok(out_path.to_string_lossy().to_string())
}

#[cfg(target_os = "macos")]
pub fn sync_apple_calendar(events: &[CalendarEvent], calendar_name: &str) -> Result<usize, String> {
    use chrono::Datelike;
    use std::process::Command;

    let esc_as = |s: &str| s.replace('\\', "\\\\").replace('"', "\\\"");
    let cal_esc = esc_as(calendar_name);
    let mut lines = vec![
        "tell application \"Calendar\"".to_string(),
        "  set targetCals to {}".to_string(),
        "  repeat with c in calendars".to_string(),
        format!("    if (name of c) is \"{cal_esc}\" and (writable of c) then"),
        "      set end of targetCals to c".to_string(),
        "    end if".to_string(),
        "  end repeat".to_string(),
        "  if (count of targetCals) is 0 then".to_string(),
        format!("    set newCal to make new calendar with properties {{name:\"{cal_esc}\", description:\"BonusVault bank bonus deadlines\"}}"),
        "    set end of targetCals to newCal".to_string(),
        "  end if".to_string(),
        "  set calCount to count of targetCals".to_string(),
        "  repeat with targetCal in targetCals".to_string(),
        "    tell targetCal".to_string(),
        "      delete events".to_string(),
    ];
    for ev in events {
        let Some(d) = parse_day(&ev.date) else { continue };
        let title = esc_as(&ev.title);
        let notes = esc_as(&ev.notes);
        lines.extend([
            "      set startDate to current date".to_string(),
            format!("      set year of startDate to {}", d.year()),
            format!("      set month of startDate to {}", d.month()),
            format!("      set day of startDate to {}", d.day()),
            "      set hours of startDate to 9".to_string(),
            "      set minutes of startDate to 0".to_string(),
            "      set seconds of startDate to 0".to_string(),
            "      set endDate to startDate + (30 * minutes)".to_string(),
            format!("      set newEv to make new event at end with properties {{summary:\"{title}\", description:\"{notes}\", start date:startDate, end date:endDate, allday event:false}}"),
            "      tell newEv".to_string(),
            "        make new display alarm at end with properties {trigger interval:0}".to_string(),
            "        make new display alarm at end with properties {trigger interval:-1440}".to_string(),
            "      end tell".to_string(),
        ]);
    }
    lines.extend([
        "    end tell".to_string(),
        "  end repeat".to_string(),
        "  try".to_string(),
        "    reload calendars".to_string(),
        "  end try".to_string(),
        "  return calCount".to_string(),
        "end tell".to_string(),
    ]);

    let out = Command::new("/usr/bin/osascript")
        .arg("-e")
        .arg(lines.join("\n"))
        .output()
        .map_err(|e| format!("Failed to invoke osascript: {e}"))?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
        return Err(if err.is_empty() {
            "AppleScript Calendar sync failed".to_string()
        } else {
            err
        });
    }
    Ok(events.len())
}

#[cfg(not(target_os = "macos"))]
pub fn sync_apple_calendar(_events: &[CalendarEvent], _calendar_name: &str) -> Result<usize, String> {
    Err("Direct Apple Calendar sync is macOS-only. Use Export .ics, Open in Calendar App, or Google Calendar links instead.".to_string())
}

pub fn reveal_in_file_manager(path: &Path) {
    #[cfg(target_os = "macos")]
    {
        let _ = std::process::Command::new("/usr/bin/open")
            .arg("-R")
            .arg(path)
            .spawn();
    }
    #[cfg(target_os = "windows")]
    {
        let arg = format!("/select,{}", path.to_string_lossy());
        let _ = std::process::Command::new("explorer")
            .arg(arg)
            .spawn();
    }
    #[cfg(target_os = "linux")]
    {
        let target = path.parent().unwrap_or(path);
        let _ = std::process::Command::new("xdg-open")
            .arg(target)
            .spawn();
    }
}

pub fn open_folder(path: &Path) {
    #[cfg(target_os = "macos")]
    {
        let _ = std::process::Command::new("/usr/bin/open").arg(path).spawn();
    }
    #[cfg(target_os = "windows")]
    {
        let _ = std::process::Command::new("explorer").arg(path).spawn();
    }
    #[cfg(target_os = "linux")]
    {
        let _ = std::process::Command::new("xdg-open").arg(path).spawn();
    }
}

pub fn open_file_default(path: &Path) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("/usr/bin/open")
            .arg(path)
            .spawn()
            .map_err(|e| e.to_string())?;
    }
    #[cfg(target_os = "windows")]
    {
        std::process::Command::new("cmd")
            .args(["/C", "start", ""])
            .arg(path)
            .spawn()
            .map_err(|e| e.to_string())?;
    }
    #[cfg(target_os = "linux")]
    {
        std::process::Command::new("xdg-open")
            .arg(path)
            .spawn()
            .map_err(|e| e.to_string())?;
    }
    Ok(())
}

pub fn open_url(url: &str) -> Result<(), String> {
    if !(url.starts_with("https://") || url.starts_with("http://")) {
        return Err("Only http(s) URLs are allowed.".to_string());
    }
    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("/usr/bin/open")
            .arg(url)
            .spawn()
            .map_err(|e| e.to_string())?;
    }
    #[cfg(target_os = "windows")]
    {
        std::process::Command::new("cmd")
            .args(["/C", "start", "", url])
            .spawn()
            .map_err(|e| e.to_string())?;
    }
    #[cfg(target_os = "linux")]
    {
        std::process::Command::new("xdg-open")
            .arg(url)
            .spawn()
            .map_err(|e| e.to_string())?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn google_calendar_url_formats_all_day_event() {
        let u = google_calendar_event_url("Close Northstar Checking", "2026-05-10", "Close checking");
        assert!(u.starts_with("https://calendar.google.com/calendar/render?action=TEMPLATE"));
        assert!(u.contains("dates=20260510/20260511"));
        assert!(u.contains("Close%20Northstar"));
    }

    #[test]
    fn strips_trailing_open_date_and_formats_profile_prefix() {
        use serde_json::json;
        assert_eq!(clean_display_name("Northstar Bank Checking 20261114"), "Northstar Bank Checking");
        assert_eq!(clean_display_name("Credit Union 1 Checking"), "Credit Union 1 Checking");

        let st = json!({
            "accounts": [{
                "id": "a1",
                "accountName": "Northstar Bank Checking 20261114",
                "bank": "Northstar Bank",
                "status": "active",
                "directDepositRequired": 1500,
                "directDepositDeadline": "2026-06-15",
                "closeDate": "2026-09-01",
                "expectedBonusDate": "2026-07-01",
                "promoBonus": 400,
                "reEligible": true,
                "reEligibleMode": "manual",
                "reEligibleDate": "2027-09-01"
            }],
            "monthlyTransfers": []
        });

        let single = collect_events(&st, None);
        assert!(single.iter().any(|e| e.title == "Direct Deposit: Northstar Bank Checking ($1,500)"));
        assert!(single.iter().any(|e| e.title == "Close Northstar Bank Checking"));
        assert!(single.iter().any(|e| e.title == "Bonus Expected: Northstar Bank Checking ($400)"));
        assert!(single.iter().any(|e| e.title == "Re-eligible: Northstar Bank Checking"));
        assert!(single.iter().all(|e| !e.title.contains("BonusVault")));
        assert!(single.iter().any(|e| e.notes.contains("Northstar Bank Checking 20261114")));

        let multi = collect_events(&st, Some("Partner"));
        assert!(multi.iter().any(|e| e.title == "Partner — Direct Deposit: Northstar Bank Checking ($1,500)"));
    }

    #[test]
    fn writes_valid_ics_with_alarms() {
        let tmp = std::env::temp_dir().join("bv_test.ics");
        let evs = vec![make_event(
            "uid1".to_string(),
            NaiveDate::from_ymd_opt(2026, 6, 15).unwrap(),
            "Direct Deposit: Acme Checking ($500)".to_string(),
            "Note, with; punctuation".to_string(),
            "Direct Deposit",
        )];
        write_ics(&evs, &tmp, "BonusVault - Test").unwrap();
        let text = fs::read_to_string(&tmp).unwrap();
        assert!(text.contains("BEGIN:VCALENDAR"));
        assert!(text.contains("X-WR-CALNAME:BonusVault - Test"));
        assert!(text.contains("SUMMARY:Direct Deposit: Acme Checking ($500)"));
        assert!(text.contains("DTSTART;VALUE=DATE:20260615"));
        assert!(text.contains("DTEND;VALUE=DATE:20260616"));
        assert!(text.contains("Note\\, with\\; punctuation"));
        assert!(text.contains("TRIGGER:-P1D"));
        let _ = fs::remove_file(&tmp);
    }
}
