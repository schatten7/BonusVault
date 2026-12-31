use crate::logic::{bv_cycle, parse_day};
use crate::models::{as_bool, as_f64, as_i64, as_str, now_iso};
use chrono::{Duration, Local, NaiveDate, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::path::Path;

pub const GOOGLE_CALENDAR_IMPORT_URL: &str =
    "https://calendar.google.com/calendar/u/0/r/settings/export";

pub const BV_MARKER_PREFIX: &str = "[BonusVault ID: ";

const LEGACY_BV_PREFIXES: &[&str] = &[
    "BonusVault DD:",
    "BonusVault Fee Waiver:",
    "BonusVault Close:",
    "BonusVault Bonus Expected:",
    "BonusVault Re-eligible:",
    "BonusVault Transfer:",
];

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

#[derive(Debug, Default)]
pub struct ParsedIcs {
    pub managed_uids: Vec<String>,
    pub managed_notes: Vec<(String, String)>,
    pub custom_events: Vec<Value>,
}

#[derive(Debug, Default)]
pub struct SafeSyncResult {
    pub managed_count: usize,
    pub added: usize,
    pub updated: usize,
    pub removed_managed: usize,
    pub custom_events: Vec<Value>,
    pub user_notes: BTreeMap<String, String>,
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

pub fn extract_bv_uid(description: &str) -> Option<String> {
    for line in description.lines() {
        let trimmed = line.trim();
        let lower = trimmed.to_lowercase();
        let prefix_lower = BV_MARKER_PREFIX.to_lowercase();
        if let Some(idx) = lower.find(&prefix_lower) {
            let rest = &trimmed[idx + BV_MARKER_PREFIX.len()..];
            if let Some(end) = rest.find(']') {
                let raw = rest[..end].trim();
                let clean = raw
                    .strip_suffix("@bonusvault.local")
                    .unwrap_or(raw)
                    .trim();
                if !clean.is_empty() {
                    return Some(clean.to_string());
                }
            }
        }
    }
    None
}

pub fn is_legacy_bv_title(title: &str) -> bool {
    let t = title.trim();
    LEGACY_BV_PREFIXES.iter().any(|p| t.starts_with(p))
}

pub fn compose_description(base_notes: &str, user_notes: &str, uid: &str) -> String {
    let mut parts: Vec<String> = Vec::new();
    let base = base_notes.trim();
    let extra = user_notes.trim();
    if !base.is_empty() {
        parts.push(base.to_string());
    }
    if !extra.is_empty() {
        parts.push(extra.to_string());
    }
    parts.push(format!("{BV_MARKER_PREFIX}{uid}]"));
    parts.join("\n\n")
}

/// Extract any extra user-typed notes from a BonusVault-managed event description,
/// stripping the marker line and the auto-generated `base_notes` (if known).
pub fn extract_user_notes(description: &str, base_notes: Option<&str>) -> String {
    let without_marker: Vec<&str> = description
        .lines()
        .filter(|l| !l.trim().to_lowercase().contains(&BV_MARKER_PREFIX.to_lowercase()))
        .collect();
    let mut cleaned = without_marker.join("\n").trim().to_string();
    if let Some(base) = base_notes {
        let b = base.trim();
        if !b.is_empty() {
            if cleaned == b {
                return String::new();
            }
            if let Some(pos) = cleaned.find(b) {
                let before = cleaned[..pos].trim();
                let after = cleaned[pos + b.len()..].trim();
                cleaned = match (before.is_empty(), after.is_empty()) {
                    (true, true) => String::new(),
                    (true, false) => after.to_string(),
                    (false, true) => before.to_string(),
                    (false, false) => format!("{before}\n\n{after}"),
                };
            }
        }
    }
    cleaned.trim().to_string()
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

            let fee_req_str = as_str(acc, "feeRequirement").trim().to_string();
            let has_fee_req = !fee_req_str.is_empty()
                && fee_req_str != "0"
                && !fee_req_str.eq_ignore_ascii_case("none");
            if has_fee_req
                && !as_bool(acc, "feeSatisfied")
                && !as_bool(acc, "feeManuallySatisfied")
                && !as_bool(acc, "feeOverdueDismissed")
            {
                if let Some(cycle) = bv_cycle(acc, true, today) {
                    let freq = {
                        let f = as_str(acc, "feeFrequency");
                        if f.is_empty() { "monthly" } else { f }
                    };
                    let fee_label = match crate::logic::parse_pure_amount(&fee_req_str) {
                        Some(amt) => fmt_money0(amt),
                        None => fee_req_str.clone(),
                    };
                    let note_body = match crate::logic::parse_pure_amount(&fee_req_str) {
                        Some(amt) => format!(
                            "Deposit/activity requirement of ${amt:.2} to waive fee on {name} ({freq}, day {}).",
                            as_str(acc, "feeRange")
                        ),
                        None => format!(
                            "Fee requirement \"{fee_req_str}\" on {name} ({freq}, day {}).",
                            as_str(acc, "feeRange")
                        ),
                    };
                    events.push(make_event(
                        format!("bv-fee-{acc_id}-{}", cycle.due.format("%Y-%m-%d")),
                        cycle.due,
                        format_title(
                            profile_prefix,
                            format!("Waive Fee: {display_name} ({fee_label})"),
                        ),
                        note_body,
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

fn ics_unesc(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        if c == '\\' {
            match chars.next() {
                Some('n' | 'N') => out.push('\n'),
                Some(',') => out.push(','),
                Some(';') => out.push(';'),
                Some('\\') => out.push('\\'),
                Some(other) => {
                    out.push('\\');
                    out.push(other);
                }
                None => out.push('\\'),
            }
        } else {
            out.push(c);
        }
    }
    out
}

fn unfold_ics_lines(content: &str) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    for raw in content.lines() {
        let line = raw.strip_suffix('\r').unwrap_or(raw);
        if (line.starts_with(' ') || line.starts_with('\t')) && !lines.is_empty() {
            lines.last_mut().unwrap().push_str(&line[1..]);
        } else {
            lines.push(line.to_string());
        }
    }
    lines
}

fn parse_ics_dt(val: &str) -> (String, String, bool) {
    let v = val.trim();
    if v.len() >= 8 && v[..8].chars().all(|c| c.is_ascii_digit()) {
        let date = format!("{}-{}-{}", &v[0..4], &v[4..6], &v[6..8]);
        if v.len() >= 15 && v.as_bytes()[8] == b'T' {
            let time = format!("{}:{}:{}", &v[9..11], &v[11..13], &v[13..15]);
            return (date, time, false);
        }
        return (date, String::new(), true);
    }
    (v.to_string(), String::new(), true)
}

/// Parse an RFC 5545 `.ics` file into BonusVault-managed events (with preserved user notes)
/// and user-added custom events (untouched, ready to sync to the cloud).
pub fn parse_ics(content: &str, source: &str) -> ParsedIcs {
    let mut parsed = ParsedIcs::default();
    let lines = unfold_ics_lines(content);
    let mut in_event = false;
    let mut fields: HashMap<String, String> = HashMap::new();
    let ts = now_iso();

    for line in lines {
        let upper = line.to_uppercase();
        if upper == "BEGIN:VEVENT" {
            in_event = true;
            fields.clear();
            continue;
        }
        if upper == "END:VEVENT" {
            if in_event {
                let uid = fields.get("UID").cloned().unwrap_or_default();
                let summary = fields.get("SUMMARY").map(|s| ics_unesc(s)).unwrap_or_default();
                let desc = fields.get("DESCRIPTION").map(|s| ics_unesc(s)).unwrap_or_default();
                let raw_start = fields.get("DTSTART").cloned().unwrap_or_default();
                let raw_end = fields.get("DTEND").cloned().unwrap_or_default();
                let (date, start_time, all_day) = parse_ics_dt(&raw_start);
                let (end_date, end_time, _) = parse_ics_dt(&raw_end);

                if let Some(bv_uid) = extract_bv_uid(&desc)
                    .or_else(|| uid.strip_suffix("@bonusvault.local").map(String::from))
                {
                    let extra = extract_user_notes(&desc, None);
                    parsed.managed_uids.push(bv_uid.clone());
                    parsed.managed_notes.push((bv_uid, extra));
                } else if !summary.trim().is_empty() && !is_legacy_bv_title(&summary) && !date.is_empty() {
                    let ext_id = if !uid.trim().is_empty() {
                        uid.trim().to_string()
                    } else {
                        let mut h = Sha256::new();
                        h.update(summary.as_bytes());
                        h.update(b"|");
                        h.update(date.as_bytes());
                        format!("custom_{}", &hex::encode(h.finalize())[..12])
                    };
                    parsed.custom_events.push(json!({
                        "id": ext_id,
                        "uid": uid.trim(),
                        "title": summary.trim(),
                        "date": date,
                        "endDate": end_date,
                        "allDay": all_day,
                        "startTime": start_time,
                        "endTime": end_time,
                        "notes": desc.trim(),
                        "source": source,
                        "updatedAt": ts
                    }));
                }
            }
            in_event = false;
            continue;
        }
        if !in_event {
            continue;
        }
        if let Some((key_part, val_part)) = line.split_once(':') {
            let base_key = key_part
                .split(';')
                .next()
                .unwrap_or(key_part)
                .trim()
                .to_uppercase();
            fields.insert(base_key, val_part.to_string());
        }
    }
    parsed
}

fn append_vevent(lines: &mut Vec<String>, ev: &CalendarEvent, stamp: &str, user_notes: &str) {
    let Some(d) = parse_day(&ev.date) else { return };
    let d_str = d.format("%Y%m%d").to_string();
    let d_end = (d + Duration::days(1)).format("%Y%m%d").to_string();
    let summary = ics_esc(&ev.title);
    let desc = ics_esc(&compose_description(&ev.notes, user_notes, &ev.uid));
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

fn append_custom_vevent(lines: &mut Vec<String>, ev: &Value, stamp: &str) {
    let title = as_str(ev, "title");
    let date_s = as_str(ev, "date");
    if title.is_empty() || date_s.is_empty() {
        return;
    }
    let Some(d) = parse_day(date_s) else { return };
    let uid = {
        let u = as_str(ev, "uid");
        if !u.is_empty() { u } else { as_str(ev, "id") }
    };
    let all_day = ev.get("allDay").and_then(|x| x.as_bool()).unwrap_or(true);
    let start_time = as_str(ev, "startTime");
    let end_time = as_str(ev, "endTime");
    let end_date = parse_day(as_str(ev, "endDate")).unwrap_or_else(|| d + Duration::days(1));

    lines.push("BEGIN:VEVENT".to_string());
    lines.push(format!("UID:{uid}"));
    lines.push(format!("DTSTAMP:{stamp}"));
    if all_day || start_time.is_empty() {
        lines.push(format!("DTSTART;VALUE=DATE:{}", d.format("%Y%m%d")));
        lines.push(format!("DTEND;VALUE=DATE:{}", end_date.format("%Y%m%d")));
    } else {
        let st = start_time.replace(':', "");
        let et = if end_time.is_empty() { st.clone() } else { end_time.replace(':', "") };
        lines.push(format!("DTSTART:{}T{}", d.format("%Y%m%d"), if st.len() == 4 { format!("{st}00") } else { st }));
        lines.push(format!("DTEND:{}T{}", end_date.format("%Y%m%d"), if et.len() == 4 { format!("{et}00") } else { et }));
    }
    lines.push(format!("SUMMARY:{}", ics_esc(title)));
    let notes = as_str(ev, "notes");
    if !notes.is_empty() {
        lines.push(format!("DESCRIPTION:{}", ics_esc(notes)));
    }
    lines.push("END:VEVENT".to_string());
}

pub fn render_single_vevent_ics(ev: &CalendarEvent, user_notes: &str) -> String {
    let stamp = Utc::now().format("%Y%m%dT%H%M%SZ").to_string();
    let mut lines = vec![
        "BEGIN:VCALENDAR".to_string(),
        "VERSION:2.0".to_string(),
        "PRODID:-//BonusVault//Desktop//EN".to_string(),
        "CALSCALE:GREGORIAN".to_string(),
    ];
    append_vevent(&mut lines, ev, &stamp, user_notes);
    lines.push("END:VCALENDAR".to_string());
    lines.join("\r\n") + "\r\n"
}

pub fn write_ics_with_custom(
    events: &[CalendarEvent],
    custom_events: &[Value],
    user_notes: &Map<String, Value>,
    out_path: &Path,
    calendar_name: &str,
) -> Result<String, String> {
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
        let extra = user_notes
            .get(&ev.uid)
            .and_then(|v| v.as_str())
            .unwrap_or("");
        append_vevent(&mut lines, ev, &stamp, extra);
    }
    for cev in custom_events {
        append_custom_vevent(&mut lines, cev, &stamp);
    }
    lines.push("END:VCALENDAR".to_string());
    let content = lines.join("\r\n") + "\r\n";
    let tmp = out_path.with_extension("ics.tmp");
    fs::write(&tmp, content.as_bytes()).map_err(|e| e.to_string())?;
    fs::rename(&tmp, out_path).map_err(|e| e.to_string())?;
    Ok(out_path.to_string_lossy().to_string())
}

pub fn write_ics(events: &[CalendarEvent], out_path: &Path, calendar_name: &str) -> Result<String, String> {
    let empty = Map::new();
    write_ics_with_custom(events, &[], &empty, out_path, calendar_name)
}

fn custom_event_fingerprint(ev: &Value) -> (String, String) {
    (
        as_str(ev, "title").trim().to_lowercase(),
        as_str(ev, "date").trim().to_string(),
    )
}

/// Merge newly captured custom events into `store["customCalendarEvents"]` without losing older ones.
/// Deduplicates by `id`/`uid` AND normalized `(title, date)` so importing the same event
/// from both `.ics` and Apple Calendar never creates duplicates.
pub fn merge_captured_custom_events(store: &mut Value, captured: &[Value]) -> usize {
    if captured.is_empty() {
        return 0;
    }
    if !store.get("customCalendarEvents").map(|v| v.is_array()).unwrap_or(false) {
        store["customCalendarEvents"] = json!([]);
    }
    let arr = store["customCalendarEvents"].as_array_mut().unwrap();
    let mut added_or_updated = 0usize;
    for cev in captured {
        let id = as_str(cev, "id");
        let fp = custom_event_fingerprint(cev);
        if id.is_empty() && fp.0.is_empty() {
            continue;
        }
        let match_idx = arr.iter().position(|x| {
            (!id.is_empty() && as_str(x, "id") == id)
                || (!fp.0.is_empty() && !fp.1.is_empty() && custom_event_fingerprint(x) == fp)
        });
        if let Some(idx) = match_idx {
            let existing = &mut arr[idx];
            let ex_notes = as_str(existing, "notes");
            let new_notes = as_str(cev, "notes");
            if as_str(existing, "title") != as_str(cev, "title")
                || as_str(existing, "date") != as_str(cev, "date")
                || (new_notes.len() > ex_notes.len() && !new_notes.trim().is_empty())
            {
                let mut merged = cev.clone();
                if new_notes.trim().is_empty() && !ex_notes.trim().is_empty() {
                    merged["notes"] = json!(ex_notes);
                }
                *existing = merged;
                added_or_updated += 1;
            }
        } else {
            arr.push(cev.clone());
            added_or_updated += 1;
        }
    }
    if added_or_updated > 0 {
        store["updatedAt"] = json!(now_iso());
    }
    added_or_updated
}

/// Merge captured user notes on BonusVault-managed events into `store["calendarEventNotes"]`.
pub fn merge_captured_user_notes(store: &mut Value, notes: &BTreeMap<String, String>) -> usize {
    if notes.is_empty() {
        return 0;
    }
    if !store.get("calendarEventNotes").map(|v| v.is_object()).unwrap_or(false) {
        store["calendarEventNotes"] = json!({});
    }
    let map = store["calendarEventNotes"].as_object_mut().unwrap();
    let mut changed = 0usize;
    for (uid, extra) in notes {
        let trimmed = extra.trim();
        if trimmed.is_empty() {
            continue;
        }
        let cur = map.get(uid).and_then(|v| v.as_str()).unwrap_or("");
        if cur != trimmed {
            map.insert(uid.clone(), json!(trimmed));
            changed += 1;
        }
    }
    if changed > 0 {
        store["calendarEventNotesUpdatedAt"] = json!(now_iso());
        store["updatedAt"] = json!(now_iso());
    }
    changed
}

#[cfg(target_os = "macos")]
fn applescript_str_expr(s: &str) -> String {
    let cleaned = s.replace('\r', "");
    let escaped_parts: Vec<String> = cleaned
        .split('\n')
        .map(|part| {
            let e = part.replace('\\', "\\\\").replace('"', "\\\"");
            format!("\"{e}\"")
        })
        .collect();
    if escaped_parts.is_empty() {
        "\"\"".to_string()
    } else {
        escaped_parts.join(" & linefeed & ")
    }
}

/// Non-destructive in-place Apple Calendar sync (macOS only):
/// - Processes EVERY writable calendar matching `calendar_name`.
/// - Deduplicates duplicate BonusVault-managed events by `bv_uid` (keeping 1, deleting extras).
/// - Deduplicates captured custom events by normalized `(title, date)`.
/// - Uses real AppleScript `linefeed` newlines in event descriptions.
/// - Never deletes or overwrites any user-added event!
#[cfg(target_os = "macos")]
pub fn sync_apple_calendar_safe(
    events: &[CalendarEvent],
    calendar_name: &str,
    existing_user_notes: &Map<String, Value>,
) -> Result<SafeSyncResult, String> {
    use chrono::Datelike;
    use std::process::Command;

    let esc_single = |s: &str| s.replace('\\', "\\\\").replace('"', "\\\"");
    let cal_esc = esc_single(calendar_name);

    // Step 1: Ensure at least one calendar exists & read all events from ALL matching writable calendars.
    let read_script = format!(
        r#"set US to ASCII character 31
set RS to ASCII character 30
tell application "Calendar"
  set targetCals to {{}}
  repeat with c in calendars
    if (name of c) is "{cal_esc}" and (writable of c) then
      set end of targetCals to c
    end if
  end repeat
  if (count of targetCals) is 0 then
    set newCal to make new calendar with properties {{name:"{cal_esc}", description:"BonusVault bank bonus deadlines"}}
    set end of targetCals to newCal
  end if
  set out to ""
  set calIdx to 0
  repeat with targetCal in targetCals
    set calIdx to calIdx + 1
    repeat with e in (events of targetCal)
      set evUid to ""
      try
        set evUid to uid of e as string
      end try
      set evSum to ""
      try
        set evSum to summary of e as string
      end try
      set evDesc to ""
      try
        set evDesc to description of e as string
      end try
      if evDesc is "missing value" then set evDesc to ""
      set evAllDay to "false"
      try
        if allday event of e then set evAllDay to "true"
      end try
      set sd to start date of e
      set y1 to year of sd as integer
      set m1 to (month of sd as integer)
      set d1 to day of sd as integer
      set ed to end date of e
      set y2 to year of ed as integer
      set m2 to (month of ed as integer)
      set d2 to day of ed as integer
      set out to out & calIdx & US & evUid & US & evSum & US & evDesc & US & evAllDay & US & y1 & "-" & m1 & "-" & d1 & US & y2 & "-" & m2 & "-" & d2 & RS
    end repeat
  end repeat
  return (count of targetCals as string) & RS & out
end tell"#
    );

    let read_out = Command::new("/usr/bin/osascript")
        .arg("-e")
        .arg(&read_script)
        .output()
        .map_err(|e| format!("Failed to invoke osascript (read): {e}"))?;
    if !read_out.status.success() {
        let err = String::from_utf8_lossy(&read_out.stderr).trim().to_string();
        return Err(if err.is_empty() {
            "AppleScript Calendar read failed".to_string()
        } else {
            err
        });
    }

    let raw_listing = String::from_utf8_lossy(&read_out.stdout);
    let desired_by_uid: HashMap<&str, &CalendarEvent> =
        events.iter().map(|ev| (ev.uid.as_str(), ev)).collect();
    let desired_fps: std::collections::HashSet<(String, String)> = events
        .iter()
        .map(|ev| (ev.title.trim().to_lowercase(), ev.date.clone()))
        .collect();

    let mut result = SafeSyncResult {
        managed_count: events.len(),
        ..Default::default()
    };

    for (k, v) in existing_user_notes {
        if let Some(s) = v.as_str() {
            if !s.trim().is_empty() {
                result.user_notes.insert(k.clone(), s.to_string());
            }
        }
    }

    let mut recs = raw_listing.split('\u{001e}');
    let cal_count: usize = recs
        .next()
        .and_then(|s| s.trim().parse::<usize>().ok())
        .unwrap_or(1)
        .max(1);

    // Per-calendar tracking: cal_idx (1-based) -> (managed map, delete list)
    let mut existing_managed_by_cal: HashMap<usize, HashMap<String, String>> = HashMap::new();
    let mut deletes_by_cal: HashMap<usize, Vec<String>> = HashMap::new();
    let mut seen_custom_fps: std::collections::HashSet<(String, String)> =
        std::collections::HashSet::new();
    let ts = now_iso();

    let parse_ymd = |s: &str| -> String {
        let p: Vec<&str> = s.trim().split('-').collect();
        if p.len() == 3 {
            if let (Ok(y), Ok(m), Ok(d)) = (
                p[0].parse::<i32>(),
                p[1].parse::<u32>(),
                p[2].parse::<u32>(),
            ) {
                return format!("{y:04}-{m:02}-{d:02}");
            }
        }
        String::new()
    };

    for rec in recs {
        let rec = rec.trim();
        if rec.is_empty() {
            continue;
        }
        let cols: Vec<&str> = rec.split('\u{001f}').collect();
        if cols.len() < 7 {
            continue;
        }
        let cal_idx: usize = cols[0].trim().parse::<usize>().unwrap_or(1).max(1);
        let apple_uid = cols[1].trim().to_string();
        let summary = cols[2].to_string();
        let desc = cols[3].to_string();
        let all_day = cols[4].trim() == "true";
        let start_iso = parse_ymd(cols[5]);
        let end_iso = parse_ymd(cols[6]);

        if let Some(bv_uid) = extract_bv_uid(&desc) {
            let base_ref = desired_by_uid.get(bv_uid.as_str()).map(|e| e.notes.as_str());
            let extra = extract_user_notes(&desc, base_ref);
            if !extra.is_empty() {
                result.user_notes.entry(bv_uid.clone()).or_insert(extra);
            }
            if desired_by_uid.contains_key(bv_uid.as_str()) {
                let cal_map = existing_managed_by_cal.entry(cal_idx).or_default();
                if cal_map.contains_key(&bv_uid) {
                    // Duplicate copy of the same BonusVault event — remove the extra!
                    deletes_by_cal.entry(cal_idx).or_default().push(apple_uid);
                    result.removed_managed += 1;
                } else {
                    cal_map.insert(bv_uid, apple_uid);
                }
            } else {
                deletes_by_cal.entry(cal_idx).or_default().push(apple_uid);
                result.removed_managed += 1;
            }
        } else if is_legacy_bv_title(&summary)
            || desired_fps.contains(&(summary.trim().to_lowercase(), start_iso.clone()))
        {
            deletes_by_cal.entry(cal_idx).or_default().push(apple_uid);
            result.removed_managed += 1;
        } else if !summary.trim().is_empty() && !start_iso.is_empty() {
            let fp = (summary.trim().to_lowercase(), start_iso.clone());
            if seen_custom_fps.insert(fp) {
                result.custom_events.push(json!({
                    "id": apple_uid,
                    "uid": apple_uid,
                    "title": summary.trim(),
                    "date": start_iso,
                    "endDate": end_iso,
                    "allDay": all_day,
                    "startTime": "",
                    "endTime": "",
                    "notes": desc.trim(),
                    "source": "apple-calendar",
                    "updatedAt": ts
                }));
            }
        }
    }

    // Step 2: Apply targeted deletes, in-place updates, and new creates per matching calendar (NO `delete events`!)
    let mut lines = vec![
        "tell application \"Calendar\"".to_string(),
        "  set targetCals to {}".to_string(),
        "  repeat with c in calendars".to_string(),
        format!("    if (name of c) is \"{cal_esc}\" and (writable of c) then"),
        "      set end of targetCals to c".to_string(),
        "    end if".to_string(),
        "  end repeat".to_string(),
        "  if (count of targetCals) is 0 then return 0".to_string(),
    ];

    for cal_idx in 1..=cal_count {
        lines.push(format!("  if (count of targetCals) >= {cal_idx} then"));
        lines.push(format!("    tell item {cal_idx} of targetCals"));

        if let Some(dels) = deletes_by_cal.get(&cal_idx) {
            for au in dels {
                lines.push("      try".to_string());
                lines.push(format!("        delete (first event whose uid is \"{}\")", esc_single(au)));
                lines.push("      end try".to_string());
            }
        }

        let cal_map = existing_managed_by_cal.get(&cal_idx);
        for ev in events {
            let Some(d) = parse_day(&ev.date) else { continue };
            let extra = result.user_notes.get(&ev.uid).map(String::as_str).unwrap_or("");
            let full_desc_expr = applescript_str_expr(&compose_description(&ev.notes, extra, &ev.uid));
            let title_expr = applescript_str_expr(&ev.title);

            if let Some(au) = cal_map.and_then(|m| m.get(&ev.uid)) {
                lines.extend([
                    "      set startDate to current date".to_string(),
                    format!("      set year of startDate to {}", d.year()),
                    format!("      set month of startDate to {}", d.month()),
                    format!("      set day of startDate to {}", d.day()),
                    "      set hours of startDate to 9".to_string(),
                    "      set minutes of startDate to 0".to_string(),
                    "      set seconds of startDate to 0".to_string(),
                    "      set endDate to startDate + (30 * minutes)".to_string(),
                    "      try".to_string(),
                    format!("        set existingEv to first event whose uid is \"{}\"", esc_single(au)),
                    format!("        set summary of existingEv to {title_expr}"),
                    format!("        set description of existingEv to {full_desc_expr}"),
                    "        set start date of existingEv to startDate".to_string(),
                    "        set end date of existingEv to endDate".to_string(),
                    "      end try".to_string(),
                ]);
                if cal_idx == 1 {
                    result.updated += 1;
                }
            } else {
                lines.extend([
                    "      set startDate to current date".to_string(),
                    format!("      set year of startDate to {}", d.year()),
                    format!("      set month of startDate to {}", d.month()),
                    format!("      set day of startDate to {}", d.day()),
                    "      set hours of startDate to 9".to_string(),
                    "      set minutes of startDate to 0".to_string(),
                    "      set seconds of startDate to 0".to_string(),
                    "      set endDate to startDate + (30 * minutes)".to_string(),
                    format!("      set newEv to make new event at end with properties {{summary:{title_expr}, description:{full_desc_expr}, start date:startDate, end date:endDate, allday event:false}}"),
                    "      tell newEv".to_string(),
                    "        make new display alarm at end with properties {trigger interval:0}".to_string(),
                    "        make new display alarm at end with properties {trigger interval:-1440}".to_string(),
                    "      end tell".to_string(),
                ]);
                if cal_idx == 1 {
                    result.added += 1;
                }
            }
        }

        lines.push("    end tell".to_string());
        lines.push("  end if".to_string());
    }

    lines.extend([
        "  try".to_string(),
        "    reload calendars".to_string(),
        "  end try".to_string(),
        "end tell".to_string(),
    ]);

    let out = Command::new("/usr/bin/osascript")
        .arg("-e")
        .arg(lines.join("\n"))
        .output()
        .map_err(|e| format!("Failed to invoke osascript (write): {e}"))?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
        return Err(if err.is_empty() {
            "AppleScript Calendar sync failed".to_string()
        } else {
            err
        });
    }
    Ok(result)
}

#[cfg(not(target_os = "macos"))]
pub fn sync_apple_calendar_safe(
    _events: &[CalendarEvent],
    _calendar_name: &str,
    _existing_user_notes: &Map<String, Value>,
) -> Result<SafeSyncResult, String> {
    Err("Direct Apple Calendar sync is macOS-only. Use CalDAV, Import/Export .ics, or Google Calendar links instead.".to_string())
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
        let _ = std::process::Command::new("explorer").arg(arg).spawn();
    }
    #[cfg(target_os = "linux")]
    {
        let target = path.parent().unwrap_or(path);
        let _ = std::process::Command::new("xdg-open").arg(target).spawn();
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
    fn marker_and_user_notes_round_trip() {
        let desc = compose_description(
            "Direct deposit of $1500.00 required.",
            "Remember to double-check payroll routing.",
            "bv-dd-a1-2026-06-15",
        );
        assert_eq!(extract_bv_uid(&desc).as_deref(), Some("bv-dd-a1-2026-06-15"));
        let extra = extract_user_notes(&desc, Some("Direct deposit of $1500.00 required."));
        assert_eq!(extra, "Remember to double-check payroll routing.");
        assert!(is_legacy_bv_title("BonusVault DD: Old Bank ($500)"));
        assert!(!is_legacy_bv_title("Call bank branch"));
    }

    #[test]
    fn strips_trailing_open_date_and_formats_profile_prefix() {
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
    fn parses_ics_separating_managed_and_custom_events() {
        let ics = "BEGIN:VCALENDAR\r\n\
VERSION:2.0\r\n\
BEGIN:VEVENT\r\n\
UID:bv-dd-a1-2026-06-15@bonusvault.local\r\n\
DTSTART;VALUE=DATE:20260615\r\n\
DTEND;VALUE=DATE:20260616\r\n\
SUMMARY:Direct Deposit: Acme Checking ($500)\r\n\
DESCRIPTION:My personal note\\n\\n[BonusVault ID: bv-dd-a1-2026-06-15]\r\n\
END:VEVENT\r\n\
BEGIN:VEVENT\r\n\
UID:user-evt-99@example.com\r\n\
DTSTART;VALUE=DATE:20260620\r\n\
DTEND;VALUE=DATE:20260621\r\n\
SUMMARY:Call bank\\, ask about waiver\r\n\
DESCRIPTION:Branch hours 9-5\r\n\
END:VEVENT\r\n\
END:VCALENDAR\r\n";

        let parsed = parse_ics(ics, "ics");
        assert_eq!(parsed.managed_uids, vec!["bv-dd-a1-2026-06-15"]);
        assert_eq!(parsed.managed_notes[0].1, "My personal note");
        assert_eq!(parsed.custom_events.len(), 1);
        assert_eq!(parsed.custom_events[0]["title"], "Call bank, ask about waiver");
        assert_eq!(parsed.custom_events[0]["date"], "2026-06-20");
    }

    #[test]
    fn dedupes_custom_events_by_title_and_date() {
        let mut st = json!({
            "customCalendarEvents": [{
                "id": "apple-uid-1",
                "title": "Call bank branch",
                "date": "2026-06-20",
                "notes": ""
            }]
        });
        let incoming = vec![json!({
            "id": "ics-uid-99",
            "title": "call bank branch",
            "date": "2026-06-20",
            "notes": "Ask about waiver"
        })];
        let changed = merge_captured_custom_events(&mut st, &incoming);
        assert_eq!(changed, 1);
        assert_eq!(st["customCalendarEvents"].as_array().unwrap().len(), 1);
        assert_eq!(st["customCalendarEvents"][0]["notes"], "Ask about waiver");
    }

    #[test]
    fn writes_valid_ics_with_marker_and_custom_events() {
        let tmp = std::env::temp_dir().join("bv_test_custom.ics");
        let evs = vec![make_event(
            "uid1".to_string(),
            NaiveDate::from_ymd_opt(2026, 6, 15).unwrap(),
            "Direct Deposit: Acme Checking ($500)".to_string(),
            "Note, with; punctuation".to_string(),
            "Direct Deposit",
        )];
        let custom = vec![json!({
            "id": "cust1",
            "uid": "cust1",
            "title": "My Custom Reminder",
            "date": "2026-06-22",
            "allDay": true,
            "notes": "Do not overwrite"
        })];
        let mut user_notes = Map::new();
        user_notes.insert("uid1".to_string(), json!("Extra user line"));
        write_ics_with_custom(&evs, &custom, &user_notes, &tmp, "BonusVault - Test").unwrap();
        let text = fs::read_to_string(&tmp).unwrap();
        assert!(text.contains("BEGIN:VCALENDAR"));
        assert!(text.contains("[BonusVault ID: uid1]"));
        assert!(text.contains("Extra user line"));
        assert!(text.contains("SUMMARY:My Custom Reminder"));
        assert!(text.contains("DTSTART;VALUE=DATE:20260622"));
        let _ = fs::remove_file(&tmp);
    }
}
