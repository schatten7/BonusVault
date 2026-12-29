use crate::models::{as_str, now_iso, AppConfig};
use crate::calendar::{self, CalendarEvent};
use serde_json::{Map, Value};
use std::collections::{BTreeMap, HashMap};

fn basic_auth(username: &str, password: &str) -> String {
    use base64::Engine;
    let raw = format!("{username}:{password}");
    format!("Basic {}", base64::engine::general_purpose::STANDARD.encode(raw.as_bytes()))
}

fn ensure_trailing_slash(url: &str) -> String {
    let t = url.trim();
    if t.ends_with('/') {
        t.to_string()
    } else {
        format!("{t}/")
    }
}

fn resolve_href(base_url: &str, href: &str) -> String {
    let h = href.trim();
    if h.starts_with("http://") || h.starts_with("https://") {
        return h.to_string();
    }
    if let Ok(parsed) = url_origin(base_url) {
        if h.starts_with('/') {
            return format!("{parsed}{h}");
        }
    }
    format!("{}{}", ensure_trailing_slash(base_url), h.trim_start_matches('/'))
}

fn url_origin(url: &str) -> Result<String, String> {
    let (scheme, rest) = url
        .split_once("://")
        .ok_or_else(|| "Invalid CalDAV URL (must start with https:// or http://)".to_string())?;
    let host = rest.split('/').next().unwrap_or("");
    if host.is_empty() {
        return Err("Invalid CalDAV URL host".to_string());
    }
    Ok(format!("{scheme}://{host}"))
}

/// Extract `.ics` hrefs from a WebDAV/CalDAV PROPFIND XML multistatus response.
pub fn parse_propfind_ics_hrefs(xml: &str) -> Vec<String> {
    let mut hrefs = Vec::new();
    let lower = xml.to_lowercase();
    let mut search_from = 0usize;
    while let Some(rel_start) = lower[search_from..].find("href>") {
        let content_start = search_from + rel_start + 5;
        let Some(rel_end) = lower[content_start..].find("</") else {
            break;
        };
        let raw_href = xml[content_start..content_start + rel_end].trim();
        search_from = content_start + rel_end + 2;
        if raw_href.to_lowercase().ends_with(".ics") {
            let unesc = raw_href
                .replace("&amp;", "&")
                .replace("&lt;", "<")
                .replace("&gt;", ">");
            if !hrefs.contains(&unesc) {
                hrefs.push(unesc);
            }
        }
    }
    hrefs
}

#[derive(Debug, Default)]
pub struct CaldavSyncResult {
    pub uploaded: usize,
    pub updated: usize,
    pub removed_managed: usize,
    pub custom_captured: usize,
    pub notes_preserved: usize,
}

/// Non-destructive 2-way CalDAV sync:
/// - Reads existing `.ics` items from the linked CalDAV calendar.
/// - Preserves ALL user-added events and captures them into `custom_events`.
/// - Preserves any extra user notes typed on BonusVault-managed events.
/// - Upserts ONLY BonusVault-managed events (`bv-*.ics`) and deletes ONLY stale BonusVault-managed events.
pub fn sync_caldav(
    cfg: &AppConfig,
    bv_events: &[CalendarEvent],
    existing_user_notes: &Map<String, Value>,
) -> Result<(CaldavSyncResult, Vec<Value>, BTreeMap<String, String>), String> {
    let base_url = ensure_trailing_slash(&cfg.caldav_url);
    if !(base_url.starts_with("https://") || base_url.starts_with("http://")) {
        return Err("CalDAV URL must start with https:// or http://".to_string());
    }
    if cfg.caldav_username.trim().is_empty() || cfg.caldav_password.is_empty() {
        return Err("CalDAV username and app password are required.".to_string());
    }

    let auth = basic_auth(cfg.caldav_username.trim(), &cfg.caldav_password);
    let propfind_body = r#"<?xml version="1.0" encoding="utf-8"?>
<d:propfind xmlns:d="DAV:">
  <d:prop><d:getetag/><d:resourcetype/></d:prop>
</d:propfind>"#;

    let resp = ureq::request("PROPFIND", &base_url)
        .set("Authorization", &auth)
        .set("Depth", "1")
        .set("Content-Type", "application/xml; charset=utf-8")
        .timeout(std::time::Duration::from_secs(15))
        .send_string(propfind_body)
        .map_err(|e| format!("CalDAV PROPFIND failed: {e}"))?;
    let xml = resp.into_string().map_err(|e| e.to_string())?;
    let hrefs = parse_propfind_ics_hrefs(&xml);

    let mut remote_managed: HashMap<String, (String, String)> = HashMap::new(); // bv_uid -> (url, raw_ics)
    let mut captured_custom: Vec<Value> = Vec::new();
    let mut captured_notes: BTreeMap<String, String> = BTreeMap::new();

    for href in hrefs {
        let full_url = resolve_href(&base_url, &href);
        let Ok(r) = ureq::get(&full_url)
            .set("Authorization", &auth)
            .timeout(std::time::Duration::from_secs(12))
            .call()
        else {
            continue;
        };
        let Ok(ics_text) = r.into_string() else {
            continue;
        };
        let parsed = calendar::parse_ics(&ics_text, "caldav");
        for (bv_uid, extra_note) in parsed.managed_notes {
            remote_managed.insert(bv_uid.clone(), (full_url.clone(), ics_text.clone()));
            if !extra_note.is_empty() {
                captured_notes.insert(bv_uid, extra_note);
            }
        }
        // Track managed events even when they have no extra note
        for raw_uid in parsed.managed_uids {
            remote_managed
                .entry(raw_uid)
                .or_insert_with(|| (full_url.clone(), ics_text.clone()));
        }
        for ev in parsed.custom_events {
            captured_custom.push(ev);
        }
    }

    // Build merged notes map (newly captured remote notes override older empty entries)
    let mut merged_notes: BTreeMap<String, String> = BTreeMap::new();
    for (k, v) in existing_user_notes {
        if let Some(s) = v.as_str() {
            if !s.trim().is_empty() {
                merged_notes.insert(k.clone(), s.to_string());
            }
        }
    }
    for (k, v) in &captured_notes {
        if !v.trim().is_empty() {
            merged_notes.insert(k.clone(), v.clone());
        }
    }

    let mut result = CaldavSyncResult {
        custom_captured: captured_custom.len(),
        notes_preserved: merged_notes.len(),
        ..Default::default()
    };

    let mut desired_uids: HashMap<String, &CalendarEvent> = HashMap::new();
    for ev in bv_events {
        desired_uids.insert(ev.uid.clone(), ev);
        let extra = merged_notes.get(&ev.uid).map(String::as_str).unwrap_or("");
        let single_ics = calendar::render_single_vevent_ics(ev, extra);
        let put_url = remote_managed
            .get(&ev.uid)
            .map(|(u, _)| u.clone())
            .unwrap_or_else(|| format!("{base_url}{}.ics", ev.uid));

        let needs_put = match remote_managed.get(&ev.uid) {
            Some((_, prev_ics)) => {
                // Skip redundant PUT when title, date, and description match
                !(prev_ics.contains(&ev.title)
                    && prev_ics.contains(&ev.date.replace('-', ""))
                    && (extra.is_empty() || prev_ics.contains(extra)))
            }
            None => true,
        };
        if needs_put {
            let is_update = remote_managed.contains_key(&ev.uid);
            ureq::put(&put_url)
                .set("Authorization", &auth)
                .set("Content-Type", "text/calendar; charset=utf-8")
                .timeout(std::time::Duration::from_secs(12))
                .send_string(&single_ics)
                .map_err(|e| format!("CalDAV PUT failed for {}: {e}", ev.uid))?;
            if is_update {
                result.updated += 1;
            } else {
                result.uploaded += 1;
            }
        }
    }

    // Delete ONLY stale BonusVault-managed events (never delete user-added resources!)
    for (bv_uid, (url, _)) in remote_managed {
        if !desired_uids.contains_key(&bv_uid) && bv_uid.starts_with("bv-") {
            let _ = ureq::delete(&url)
                .set("Authorization", &auth)
                .timeout(std::time::Duration::from_secs(12))
                .call();
            result.removed_managed += 1;
        }
    }

    // Stamp updatedAt on captured custom events
    let ts = now_iso();
    for ev in &mut captured_custom {
        if let Some(m) = ev.as_object_mut() {
            if as_str(&Value::Object(m.clone()), "updatedAt").is_empty() {
                m.insert("updatedAt".to_string(), Value::String(ts.clone()));
            }
        }
    }

    Ok((result, captured_custom, merged_notes))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_propfind_ics_hrefs() {
        let xml = r#"<d:multistatus xmlns:d="DAV:">
            <d:response><d:href>/cal/</d:href></d:response>
            <d:response><d:href>/cal/bv-dd-1.ics</d:href></d:response>
            <d:response><d:href>/cal/user-dentist.ics</d:href></d:response>
        </d:multistatus>"#;
        let hrefs = parse_propfind_ics_hrefs(xml);
        assert_eq!(hrefs, vec!["/cal/bv-dd-1.ics", "/cal/user-dentist.ics"]);
    }
}
