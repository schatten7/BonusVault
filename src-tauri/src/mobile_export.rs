use crate::calendar::collect_events;
use crate::models::{as_bool, as_f64, as_str, now_iso, safe_filename, safe_profile_id, AppConfig};
use crate::store;
use chrono::Local;
use serde_json::{json, Value};
use std::collections::HashSet;
use std::fs;
use std::path::Path;
use std::sync::{Mutex, OnceLock};

fn export_lock() -> &'static Mutex<()> {
    static LOCK: OnceLock<Mutex<()>> = OnceLock::new();
    LOCK.get_or_init(|| Mutex::new(()))
}

const INDEX_HTML: &str = include_str!("../../frontend/index.html");
const ENH_CSS: &str = include_str!("../../frontend/desktop-enhancements.css");
const MOBILE_CSS: &str = include_str!("../../frontend/mobile.css");
const ENH_JS: &str = include_str!("../../frontend/desktop-enhancements.js");

fn html_esc(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

fn fmt_money0(n: f64) -> String {
    let r = n.round() as i64;
    let abs = r.abs().to_string();
    let mut rev = String::new();
    for (i, ch) in abs.chars().rev().enumerate() {
        if i > 0 && i % 3 == 0 {
            rev.push(',');
        }
        rev.push(ch);
    }
    let body: String = rev.chars().rev().collect();
    if r < 0 { format!("-${body}") } else { format!("${body}") }
}

/// Mirror local 900px thumbnails into Scriptable's iCloud folder (if present on macOS).
pub fn sync_mobile_thumbs(meta: &Value) -> usize {
    let Some(scr_dir) = store::scriptable_docs_dir() else {
        return 0;
    };
    let src_root = store::local_thumbs_root();
    let dst_root = scr_dir.join("BonusVault-thumbs");
    if fs::create_dir_all(&dst_root).is_err() {
        return 0;
    }

    let mut copied = 0usize;
    let profiles = meta
        .get("profiles")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();
    for p in profiles {
        let pid = safe_profile_id(as_str(&p, "id"));
        let st = store::load_store(&pid);
        let mut wanted: HashSet<String> = HashSet::new();
        if let Some(items) = st.get("inbox").and_then(|v| v.as_array()) {
            for it in items {
                let raw_fn = as_str(it, "thumbName");
                let fname = if !raw_fn.is_empty() {
                    safe_filename(raw_fn)
                } else {
                    let f = as_str(it, "filename");
                    if f.is_empty() {
                        continue;
                    }
                    let stem = Path::new(f)
                        .file_stem()
                        .and_then(|s| s.to_str())
                        .unwrap_or("thumb");
                    format!("{}.jpg", safe_filename(stem))
                };
                wanted.insert(fname.clone());
                let src = src_root.join(&pid).join(&fname);
                if !src.is_file() {
                    continue;
                }
                let dst_dir = dst_root.join(&pid);
                let _ = fs::create_dir_all(&dst_dir);
                let dst = dst_dir.join(&fname);
                let need = match (fs::metadata(&src), fs::metadata(&dst)) {
                    (Ok(sm), Ok(dm)) => {
                        sm.len() != dm.len()
                            || sm.modified().ok() > dm.modified().ok()
                    }
                    (Ok(_), Err(_)) => true,
                    _ => false,
                };
                if need {
                    let tmp = dst_dir.join(format!(".{fname}.syncing"));
                    if fs::copy(&src, &tmp).is_ok() && fs::rename(&tmp, &dst).is_ok() {
                        copied += 1;
                    } else {
                        let _ = fs::remove_file(&tmp);
                    }
                }
            }
        }
        // Prune removed thumbnails
        let dst_dir = dst_root.join(&pid);
        if let Ok(entries) = fs::read_dir(&dst_dir) {
            for e in entries.flatten() {
                let name = e.file_name().to_string_lossy().to_string();
                if !name.starts_with('.') && !wanted.contains(&name) && e.path().is_file() {
                    let _ = fs::remove_file(e.path());
                }
            }
        }
    }
    copied
}

fn sanitize_stores_for_mobile(meta: &Value) -> Value {
    let mut stores = serde_json::Map::new();
    let profiles = meta
        .get("profiles")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();
    for p in profiles {
        let pid = safe_profile_id(as_str(&p, "id"));
        let mut st = store::load_store(&pid);
        if let Some(m) = st.as_object_mut() {
            m.remove("inbox_trash");
        }
        let clean_inbox: Vec<Value> = st
            .get("inbox")
            .and_then(|v| v.as_array())
            .map(|arr| {
                arr.iter()
                    .filter(|it| it.is_object())
                    .filter_map(|it| {
                        let fname = safe_filename(as_str(it, "filename"));
                        if fname == "file" && as_str(it, "filename").is_empty() {
                            return None;
                        }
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
                        let captured = {
                            let c = as_str(it, "capturedAt");
                            if c.is_empty() { as_str(it, "createdAt") } else { c }
                        };
                        let date_source = {
                            let d = as_str(it, "dateSource");
                            if d.is_empty() { "import" } else { d }
                        };
                        Some(json!({
                            "id": as_str(it, "id"),
                            "filename": fname,
                            "thumbName": tname,
                            "thumbKey": format!("{pid}/{tname}"),
                            "profileId": pid,
                            "originalName": as_str(it, "originalName"),
                            "note": as_str(it, "note"),
                            "done": as_bool(it, "done"),
                            "doneAt": as_str(it, "doneAt"),
                            "createdAt": as_str(it, "createdAt"),
                            "capturedAt": captured,
                            "dateSource": date_source,
                            "accountIds": it.get("accountIds").cloned().unwrap_or_else(|| json!([])),
                            "storage": "archive_mobile",
                            "readOnlyArchive": true,
                            "updatedAt": as_str(it, "updatedAt")
                        }))
                    })
                    .collect()
            })
            .unwrap_or_default();
        st["inbox"] = Value::Array(clean_inbox);
        stores.insert(pid, st);
    }
    Value::Object(stores)
}

const OFFLINE_RPC_TEMPLATE: &str = r##"<script>
(function() {
  window.__bvOfflineApp = true;
  const BOOT = __BV_OFFLINE_BOOT__;
  const STORE_KEY = "bv_offline_app_state_v2";
  const QUEUE_KEY = "bv_offline_app_queue_v2";
  const NOW = () => new Date().toISOString();
  const TODAY = () => new Date().toISOString().slice(0, 10);
  const UID = (p) => p + "_" + Date.now() + "_" + Math.random().toString(36).slice(2, 6);

  let state = null;
  try {
    const saved = JSON.parse(localStorage.getItem(STORE_KEY) || "null");
    if (saved && saved.generatedAt === BOOT.generatedAt && saved.stores) state = saved;
  } catch (_) {}
  if (!state) {
    state = {
      generatedAt: BOOT.generatedAt,
      meta: JSON.parse(JSON.stringify(BOOT.meta)),
      stores: JSON.parse(JSON.stringify(BOOT.stores))
    };
  }
  let queue = [];
  try { queue = JSON.parse(localStorage.getItem(QUEUE_KEY) || "[]") || []; } catch (_) { queue = []; }

  function activePid() { return (state.meta && state.meta.activeProfile) || "default"; }
  function store() {
    const pid = activePid();
    if (!state.stores[pid]) {
      state.stores[pid] = {
        backupVersion: 10, updatedAt: NOW(),
        accounts: [], transactions: [], monthlyTransfers: [], planningEntries: [],
        incomeEntries: [], incomeArchive: [], portalOffers: [], portalOffersArchive: [],
        inbox: [], tombstones: {}, settings: { bonusVaultViewMode: "simple", bvWebsiteName: "BonusVault" },
        themeSettings: { appearance: "dark", mode: "custom", accentColor: "#00ff9d" },
        interventionColors: { mode: "default" }
      };
    }
    return state.stores[pid];
  }
  function addTombstone(col, id) {
    const s = store(); s.tombstones = s.tombstones || {};
    s.tombstones[col] = s.tombstones[col] || {};
    s.tombstones[col][id] = NOW();
  }
  function persist() {
    try { localStorage.setItem(STORE_KEY, JSON.stringify(state)); } catch (_) {}
    try { localStorage.setItem(QUEUE_KEY, JSON.stringify(queue)); } catch (_) {}
  }
  let autoTimer = null;
  function queueFullProfile(reason) {
    const pid = activePid();
    const s = store();
    s.updatedAt = NOW();
    const snap = Object.assign({}, s);
    delete snap.inbox;
    queue.push({ kind: "full_profile_replace", profileId: pid, reason: reason || "mobile_edit", at: NOW(), data: JSON.parse(JSON.stringify(snap)) });
    persist();
    if (window.__bvScriptable) {
      clearTimeout(autoTimer);
      autoTimer = setTimeout(() => window.__bvSaveOfflineQueue(), 250);
    }
  }
  window.__bvSaveOfflineQueue = function() {
    if (!queue.length) return;
    const ts = NOW().replace(/[:.]/g, "-").slice(0, 19);
    const name = "bv-app-edits-" + ts + ".json";
    const latestByProf = {};
    queue.forEach(op => { if (op.kind === "full_profile_replace") latestByProf[op.profileId] = op; });
    const json = JSON.stringify({ version: 3, exportedAt: NOW(), meta: state.meta, edits: Object.values(latestByProf) }, null, 2);
    if (window.__bvScriptable) {
      const a = document.createElement("a");
      a.href = "bvsave://" + encodeURIComponent(name) + "#" + encodeURIComponent(json);
      document.body.appendChild(a); a.click(); a.remove();
      queue = []; persist(); return;
    }
    const blob = new Blob([json], { type: "application/json" });
    const url = URL.createObjectURL(blob);
    const a = document.createElement("a"); a.href = url; a.download = name; document.body.appendChild(a); a.click(); a.remove();
    setTimeout(() => URL.revokeObjectURL(url), 1000);
    queue = []; persist();
  };
  function calcAfterClose(acc) {
    if (!acc || !acc.reEligible || acc.reEligibleMode !== "after_close") return;
    const days = parseInt(acc.reEligibleWaitDays || 0, 10) || 0;
    if (acc.actualCloseDate && days > 0) {
      const d = new Date(acc.actualCloseDate + "T00:00:00");
      if (!isNaN(d.getTime())) { d.setDate(d.getDate() + days); acc.reEligibleDate = d.toISOString().slice(0, 10); }
    } else acc.reEligibleDate = "";
  }
  window.__bvShowSyncToast = function(msg, ms) {
    const dur = Math.max(2500, Number(ms) || 6000);
    const t = document.getElementById("toast");
    if (!t) return;
    t.textContent = msg;
    t.style.display = "block";
    clearTimeout(window.__bvSyncToastTimer);
    window.__bvSyncToastTimer = setTimeout(() => { t.style.display = "none"; }, dur);
  };
  window.__bvImgQueue = window.__bvImgQueue || [];
  window.__bvImgSending = false;
  window.__bvFlushImgQueue = function() {
    if (!window.__bvScriptable || window.__bvImgSending || !window.__bvImgQueue.length) return;
    window.__bvImgSending = true;
    const a = document.createElement("a");
    a.href = "bvsaveimg://flush";
    document.body.appendChild(a); a.click(); a.remove();
  };
  function persistMetaEdit(reason) {
    state.meta.activeProfileUpdatedAt = state.meta.activeProfileUpdatedAt || NOW();
    persist();
    if (window.__bvScriptable) {
      clearTimeout(autoTimer);
      autoTimer = setTimeout(() => window.__bvSaveOfflineQueue(reason), 250);
    }
  }
  const LOCAL_RPC = {
    getUpcomingInterventionsData: () => { const s = store(), st = s.settings || {}; return { threshold: st.upcomingDaysThreshold ?? 10, showDismissed: st.showDismissedInUpcoming ?? true, hideEmptyFeeRequirements: !!st.hideEmptyFeeRequirements, interventionColors: s.interventionColors || { mode: "default" }, theme: s.themeSettings || { appearance: "dark" } }; },
    saveUpcomingDaysThreshold: (days) => { const s = store(); s.settings = s.settings || {}; const n = Math.max(0, Math.min(365, parseInt(days, 10) || 0)); s.settings.upcomingDaysThreshold = n; s.settingsUpdatedAt = NOW(); queueFullProfile("saveUpcomingDaysThreshold"); return n; },
    saveShowDismissedInUpcoming: (show) => { const s = store(); s.settings = s.settings || {}; s.settings.showDismissedInUpcoming = !!show; s.settingsUpdatedAt = NOW(); queueFullProfile("saveShowDismissedInUpcoming"); return !!show; },
    getAllAccounts: () => store().accounts || [],
    createAccount: (acc) => { const s = store(); s.accounts = s.accounts || []; acc.id = acc.id || UID("acc"); acc.createdAt = NOW(); acc.updatedAt = NOW(); acc.accountName = ((acc.bank || "Unknown") + " " + (acc.type || "Account") + " " + (acc.openDate || TODAY()).replace(/-/g, "")); calcAfterClose(acc); s.accounts.push(acc); queueFullProfile("createAccount"); return acc; },
    updateAccount: (upd) => { const s = store(); s.accounts = s.accounts || []; const i = s.accounts.findIndex(a => a.id === upd.id); if (i >= 0) { const m = Object.assign({}, s.accounts[i], upd, { updatedAt: NOW() }); m.accountName = ((m.bank || "Unknown") + " " + (m.type || "Account") + " " + (m.openDate || TODAY()).replace(/-/g, "")); calcAfterClose(m); s.accounts[i] = m; queueFullProfile("updateAccount"); return m; } return upd; },
    deleteAccount: (id) => { const s = store(); addTombstone("accounts", id); s.accounts = (s.accounts || []).filter(a => a.id !== id); s.transactions = (s.transactions || []).filter(t => { if (t.accountId === id) { addTombstone("transactions", t.id); return false; } return true; }); queueFullProfile("deleteAccount"); return true; },
    getAllTransactions: () => store().transactions || [],
    createTransaction: (t) => { const s = store(); s.transactions = s.transactions || []; t.id = t.id || UID("txn"); t.date = t.date || TODAY(); t.updatedAt = NOW(); s.transactions.push(t); queueFullProfile("createTransaction"); return t; },
    updateTransaction: (t) => { const s = store(); s.transactions = (s.transactions || []).map(x => x.id === t.id ? Object.assign({}, x, t, { updatedAt: NOW() }) : x); queueFullProfile("updateTransaction"); return t; },
    deleteTransaction: (id) => { const s = store(); addTombstone("transactions", id); s.transactions = (s.transactions || []).filter(x => x.id !== id); queueFullProfile("deleteTransaction"); return true; },
    getAllMonthlyTransfers: () => store().monthlyTransfers || [],
    createMonthlyTransfer: (mt) => { const s = store(); s.monthlyTransfers = s.monthlyTransfers || []; mt.id = mt.id || UID("mt"); mt.createdAt = NOW(); mt.updatedAt = NOW(); s.monthlyTransfers.push(mt); queueFullProfile("createMonthlyTransfer"); return mt; },
    updateMonthlyTransfer: (mt) => { const s = store(); s.monthlyTransfers = (s.monthlyTransfers || []).map(x => x.id === mt.id ? Object.assign({}, x, mt, { updatedAt: NOW() }) : x); queueFullProfile("updateMonthlyTransfer"); return mt; },
    deleteMonthlyTransfer: (id) => { const s = store(); addTombstone("monthlyTransfers", id); s.monthlyTransfers = (s.monthlyTransfers || []).filter(x => x.id !== id); queueFullProfile("deleteMonthlyTransfer"); return true; },
    checkAutoSatisfaction: () => "ok",
    getAllPlanningEntries: () => store().planningEntries || [],
    createPlanningEntry: (e) => { const s = store(); s.planningEntries = s.planningEntries || []; e.id = e.id || UID("plan"); e.createdAt = NOW(); e.updatedAt = NOW(); s.planningEntries.push(e); queueFullProfile("createPlanningEntry"); return e; },
    updatePlanningEntry: (e) => { const s = store(); s.planningEntries = (s.planningEntries || []).map(x => x.id === e.id ? Object.assign({}, x, e, { updatedAt: NOW() }) : x); queueFullProfile("updatePlanningEntry"); return e; },
    deletePlanningEntry: (id) => { const s = store(); addTombstone("planningEntries", id); s.planningEntries = (s.planningEntries || []).filter(x => x.id !== id); queueFullProfile("deletePlanningEntry"); return true; },
    getBonusVaultIncomeEntries: () => ({ entries: store().incomeEntries || [], ok: true }),
    saveBonusVaultIncomeEntry: (e) => { const s = store(); s.incomeEntries = s.incomeEntries || []; e.id = e.id || UID("bvi"); e.updatedAt = NOW(); e.countedIncome = e.status === "Received" ? (Number(e.amount) || 0) : 0; const i = s.incomeEntries.findIndex(x => x.id === e.id); if (i >= 0) s.incomeEntries[i] = Object.assign({}, s.incomeEntries[i], e); else s.incomeEntries.push(e); queueFullProfile("saveBonusVaultIncomeEntry"); return { id: e.id, ok: true }; },
    deleteBonusVaultIncomeEntry: (id) => { const s = store(); const t = (s.incomeEntries || []).find(x => x.id === id); if (t) { s.incomeArchive = s.incomeArchive || []; s.incomeArchive.unshift(Object.assign({}, t, { deletedAt: NOW(), updatedAt: NOW() })); } addTombstone("incomeEntries", id); s.incomeEntries = (s.incomeEntries || []).filter(x => x.id !== id); queueFullProfile("deleteBonusVaultIncomeEntry"); return { ok: true }; },
    bvIncomeArchiveList: () => store().incomeArchive || [],
    restoreBonusVaultIncomeEntry: (id) => { const s = store(); const t = (s.incomeArchive || []).find(x => x.id === id); if (t) { const c = Object.assign({}, t, { updatedAt: NOW() }); delete c.deletedAt; s.incomeEntries.push(c); addTombstone("incomeArchive", id); s.incomeArchive = s.incomeArchive.filter(x => x.id !== id); queueFullProfile("restoreBonusVaultIncomeEntry"); } return { ok: true }; },
    getAllPortalOffers: () => store().portalOffers || [],
    saveBonusVaultPortalOffer: (o) => { const s = store(); s.portalOffers = s.portalOffers || []; o.id = o.id || UID("portal"); o.updatedAt = NOW(); const i = s.portalOffers.findIndex(x => x.id === o.id); if (i >= 0) s.portalOffers[i] = Object.assign({}, s.portalOffers[i], o); else s.portalOffers.push(o); queueFullProfile("saveBonusVaultPortalOffer"); return o; },
    deleteBonusVaultPortalOffer: (id) => { const s = store(); addTombstone("portalOffers", id); s.portalOffers = (s.portalOffers || []).filter(x => x.id !== id); queueFullProfile("deleteBonusVaultPortalOffer"); return { ok: true }; },
    getThemeSettings: () => store().themeSettings || { appearance: "dark", mode: "custom", accentColor: "#00ff9d" },
    saveThemeSettings: (t) => { store().themeSettings = Object.assign({}, store().themeSettings || {}, t); store().themeUpdatedAt = NOW(); queueFullProfile("saveThemeSettings"); return store().themeSettings; },
    getInterventionColors: () => store().interventionColors || { mode: "default" },
    saveInterventionColors: (c) => { store().interventionColors = c; store().colorsUpdatedAt = NOW(); queueFullProfile("saveInterventionColors"); return c; },
    getBonusVaultViewMode: () => (store().settings && store().settings.bonusVaultViewMode) || "simple",
    saveBonusVaultViewMode: (m) => { store().settings = store().settings || {}; store().settings.bonusVaultViewMode = m; store().settingsUpdatedAt = NOW(); queueFullProfile("saveBonusVaultViewMode"); return m; },
    getHideEmptyFeeRequirements: () => !!(store().settings && store().settings.hideEmptyFeeRequirements),
    saveHideEmptyFeeRequirements: (v) => { store().settings = store().settings || {}; store().settings.hideEmptyFeeRequirements = !!v; store().settingsUpdatedAt = NOW(); queueFullProfile("saveHideEmptyFeeRequirements"); return !!v; },
    bvGetWebsiteName: () => (store().settings && store().settings.bvWebsiteName) || "BonusVault",
    bvSaveWebsiteName: (n) => { store().settings = store().settings || {}; store().settings.bvWebsiteName = n; store().settingsUpdatedAt = NOW(); queueFullProfile("bvSaveWebsiteName"); return { name: n }; },
    bvGetTutorialState: () => ({ completed: true }),
    bvSetTutorialCompleted: () => ({ completed: true }),
    bvGetSpreadsheetSettings: () => ({ url: "Offline mobile snapshot", connected: false }),
    bvInboxList: () => (store().inbox || []).map(it => Object.assign({}, it, { dataUrl: it.dataUrl || it.thumbUrl || "" })),
    bvInboxSave: (payload) => {
      const s = store();
      s.inbox = s.inbox || [];
      const pid = activePid();
      const id = UID("inb_mob");
      const rawName = String((payload && payload.originalName) || ("shot_" + Date.now() + ".jpg"));
      const extMatch = rawName.match(/\.(png|jpe?g|webp|heic|gif)$/i);
      const ext = extMatch ? extMatch[1].toLowerCase().replace("jpeg", "jpg") : "jpg";
      const fname = "inb_mob_" + Date.now() + "_" + Math.random().toString(36).slice(2, 8) + "." + ext;
      const nowHm = NOW().slice(0, 16).replace("T", " ");
      const item = {
        id,
        profileId: pid,
        filename: fname,
        originalName: rawName,
        note: (payload && payload.note) || "",
        done: false,
        doneAt: "",
        createdAt: nowHm,
        capturedAt: nowHm,
        dateSource: "mobile",
        accountIds: Array.isArray(payload && payload.accountIds) ? payload.accountIds.slice() : [],
        queuedMobile: true,
        readOnlyArchive: false,
        dataUrl: (payload && payload.dataUrl) || "",
        thumbUrl: (payload && payload.dataUrl) || "",
        updatedAt: NOW()
      };
      s.inbox.unshift(item);
      persist();
      if (window.__bvScriptable && payload && payload.dataUrl) {
        window.__bvImgQueue.push(item);
        window.__bvFlushImgQueue();
        window.__bvShowSyncToast("Photo queued on iPhone — may take a moment to sync to iCloud", 6000);
      } else {
        window.__bvShowSyncToast("Photo queued locally (open in Scriptable to sync to iCloud)", 6000);
      }
      return { ok: true, id, item };
    },
    bvInboxUpdateNote: (id, note) => {
      const s = store();
      (s.inbox || []).forEach(it => { if (it.id === id) { it.note = String(note || ""); it.updatedAt = NOW(); } });
      queueFullProfile("bvInboxUpdateNote");
      return { ok: true };
    },
    bvInboxUpdateAccounts: (id, accountIds) => {
      const s = store();
      const clean = Array.isArray(accountIds) ? Array.from(new Set(accountIds.filter(Boolean))) : [];
      (s.inbox || []).forEach(it => { if (it.id === id) { it.accountIds = clean; it.updatedAt = NOW(); } });
      queueFullProfile("bvInboxUpdateAccounts");
      return { ok: true, id, accountIds: clean };
    },
    bvInboxUpdateDate: (id, rawDt) => {
      const s = store();
      const val = String(rawDt || "").trim().replace("T", " ").slice(0, 16);
      let cap = "", src = "import";
      (s.inbox || []).forEach(it => {
        if (it.id === id) {
          if (!val) { it.capturedAt = it.createdAt; it.dateSource = "import"; }
          else { it.capturedAt = val; it.dateSource = "manual"; }
          it.updatedAt = NOW();
          cap = it.capturedAt; src = it.dateSource;
        }
      });
      queueFullProfile("bvInboxUpdateDate");
      return { ok: true, id, capturedAt: cap, dateSource: src };
    },
    bvInboxToggleDone: (id, done) => {
      const s = store();
      (s.inbox || []).forEach(it => { if (it.id === id) { it.done = !!done; it.doneAt = done ? NOW().slice(0, 16).replace("T", " ") : ""; it.updatedAt = NOW(); } });
      queueFullProfile("bvInboxToggleDone");
      return { ok: true };
    },
    bvInboxRestore: (id) => {
      const s = store();
      const trash = s.inbox_trash || [];
      const found = trash.find(it => it.id === id);
      if (found) {
        s.inbox = s.inbox || [];
        s.inbox.unshift(Object.assign({}, found, { updatedAt: NOW() }));
        s.inbox_trash = trash.filter(it => it.id !== id);
        queueFullProfile("bvInboxRestore");
      }
      return { ok: true };
    },
    bvInboxCountsByAccount: () => { const c = {}; (store().inbox || []).forEach(it => (it.accountIds || []).forEach(aid => { c[aid] = (c[aid] || 0) + 1; })); return c; },
    bvPollSyncNow: () => ({ ok: true, changed: false, edits: 0, shots: 0, icloudWaiting: 0, lastCheck: "", error: "" }),
    bvProfilesList: () => state.meta,
    bvProfileSwitch: (pid) => { state.meta.activeProfile = pid; state.meta.activeProfileUpdatedAt = NOW(); persist(); return { ok: true, activeProfile: pid, profiles: state.meta.profiles }; },
    bvProfileCreate: (name) => { const pid = UID("prof"); const p = { id: pid, name, calendarName: "BonusVault - " + name, updatedAt: NOW() }; state.meta.profiles.push(p); state.stores[pid] = { backupVersion: 10, updatedAt: NOW(), accounts: [], transactions: [], monthlyTransfers: [], planningEntries: [], incomeEntries: [], incomeArchive: [], portalOffers: [], portalOffersArchive: [], inbox: [], tombstones: {}, settings: { bvWebsiteName: "BonusVault", bonusVaultViewMode: "simple", upcomingDaysThreshold: 10, showDismissedInUpcoming: true }, themeSettings: { appearance: "dark", mode: "custom", accentColor: "#00ff9d" }, interventionColors: { mode: "default" } }; persistMetaEdit("bvProfileCreate"); return { ok: true, profile: p, profiles: state.meta.profiles, activeProfile: state.meta.activeProfile }; },
    bvProfileRename: (pid, newName) => {
      const name = String(newName || "").trim();
      if (!name) throw new Error("Profile name is required.");
      let matched = null;
      (state.meta.profiles || []).forEach(p => {
        if (p.id === pid) {
          p.name = name;
          p.calendarName = (pid === "default" && name.toLowerCase() === "default") ? "BonusVault" : ("BonusVault - " + name);
          p.updatedAt = NOW();
          matched = p;
        }
      });
      if (!matched) throw new Error("Profile not found.");
      persistMetaEdit("bvProfileRename");
      return { ok: true, profile: matched, profiles: state.meta.profiles, activeProfile: state.meta.activeProfile };
    },
    bvProfileDelete: (pid) => {
      if (pid === "default") throw new Error("The Default profile cannot be deleted.");
      const before = (state.meta.profiles || []).length;
      state.meta.profiles = (state.meta.profiles || []).filter(p => p.id !== pid);
      if (state.meta.profiles.length === before) throw new Error("Profile not found.");
      state.meta.deletedProfiles = state.meta.deletedProfiles || {};
      state.meta.deletedProfiles[pid] = NOW();
      if (state.meta.activeProfile === pid) {
        state.meta.activeProfile = "default";
        state.meta.activeProfileUpdatedAt = NOW();
      }
      persistMetaEdit("bvProfileDelete");
      return { ok: true, profiles: state.meta.profiles, activeProfile: state.meta.activeProfile };
    },
    linkBonusVaultPortalIncome: (offerId, entryId) => {
      const s = store();
      (s.portalOffers || []).forEach(o => { if (o.id === offerId) { o.incomeEntryId = entryId; o.updatedAt = NOW(); } });
      (s.incomeEntries || []).forEach(e => { if (e.id === entryId) { e.accountId = offerId; e.updatedAt = NOW(); } });
      queueFullProfile("linkBonusVaultPortalIncome");
      return { ok: true };
    },
    convertLegacyAccountToPortal: (accId, portal, bankOffer) => {
      const s = store();
      const acc = (s.accounts || []).find(a => a.id === accId);
      if (!acc) throw new Error("Legacy account not found");
      const oid = UID("portal");
      const amt = (Number(acc.otherTaxable) || 0) > 0 ? Number(acc.otherTaxable) : (Number(acc.promoBonus) || 0);
      const offer = {
        id: oid, portal, bankOffer, amount: amt,
        status: acc.bonusReceived ? "Received" : "Expected",
        startedDate: acc.openDate || "", expectedDate: acc.expectedBonusDate || "", receivedDate: acc.bonusReceivedDate || "",
        category: "Portal bonus", taxForm: "Unknown",
        notes: (acc.notes || "") + " [Imported from legacy " + accId + "]",
        updatedAt: NOW()
      };
      s.portalOffers = s.portalOffers || [];
      s.portalOffers.push(offer);
      acc.portalOfferId = oid;
      acc.recordKind = "legacyPortal";
      acc.updatedAt = NOW();
      queueFullProfile("convertLegacyAccountToPortal");
      return { ok: true, offer };
    },
    resetAllData: () => {
      const s = store();
      ["accounts","transactions","monthlyTransfers","planningEntries","incomeEntries","portalOffers"].forEach(col => {
        (s[col] || []).forEach(x => { if (x && x.id) addTombstone(col, x.id); });
        s[col] = [];
      });
      queueFullProfile("resetAllData");
      return { ok: true };
    },
    bvGetDashboardLayout: () => {
      let order = ["interventions", "bonuses", "accounts"];
      let collapsed = { accounts: false, bonuses: false, interventions: false };
      try { const o = JSON.parse(localStorage.getItem("bv_dash_order_v1") || "null"); if (Array.isArray(o) && o.length) order = o; } catch (_) {}
      try { const c = JSON.parse(localStorage.getItem("bv_dash_collapsed_v1") || "null"); if (c && typeof c === "object") collapsed = Object.assign(collapsed, c); } catch (_) {}
      return { order, collapsed };
    },
    bvSaveDashboardLayout: (patch) => {
      let order = ["interventions", "bonuses", "accounts"];
      let collapsed = { accounts: false, bonuses: false, interventions: false };
      try { const o = JSON.parse(localStorage.getItem("bv_dash_order_v1") || "null"); if (Array.isArray(o) && o.length) order = o; } catch (_) {}
      try { const c = JSON.parse(localStorage.getItem("bv_dash_collapsed_v1") || "null"); if (c && typeof c === "object") collapsed = Object.assign(collapsed, c); } catch (_) {}
      if (patch && Array.isArray(patch.order)) order = patch.order.slice();
      if (patch && patch.collapsed && typeof patch.collapsed === "object") collapsed = Object.assign(collapsed, patch.collapsed);
      try { localStorage.setItem("bv_dash_order_v1", JSON.stringify(order)); localStorage.setItem("bv_dash_collapsed_v1", JSON.stringify(collapsed)); } catch (_) {}
      return { order, collapsed };
    },
    bvGetOnboardingState: () => ({ onboardingCompleted: true }),
    bvGetCalendarInfo: () => ({ os: "ios", appleCalendarSupported: false, events: [], googleImportUrl: "https://calendar.google.com/calendar/u/0/r/settings/export" }),
    bvGetSyncSettings: () => ({ activeFolder: "iCloud Drive (offline)", autoDetectedIcloud: "", isLocalOnly: false }),
    bvGetNotifierSettings: () => ({ notificationsEnabled: false, trayEnabled: false, notifyDaysAhead: 3, ntfyTopic: "" }),
    exportAllData: () => Object.assign({ backupVersion: 10, profileId: activePid(), exportedAt: NOW() }, store())
  };
  function makeRunner(ok, fail, obj) {
    return new Proxy({}, {
      get(_, prop) {
        if (prop === "withSuccessHandler") return cb => makeRunner(cb, fail, obj);
        if (prop === "withFailureHandler") return cb => makeRunner(ok, cb, obj);
        if (prop === "withUserObject") return u => makeRunner(ok, fail, u);
        return (...args) => {
          const fn = LOCAL_RPC[String(prop)];
          if (!fn) { if (typeof ok === "function") setTimeout(() => ok(null, obj), 0); return; }
          try { const res = fn(...args); if (typeof ok === "function") setTimeout(() => ok(res, obj), 0); }
          catch (err) { if (typeof fail === "function") setTimeout(() => fail(err, obj), 0); }
        };
      }
    });
  }
  window.__bvThumbCache = window.__bvThumbCache || {};
  window.__bvThumbMissing = window.__bvThumbMissing || {};
  window.__bvThumbQueue = window.__bvThumbQueue || [];
  window.__bvThumbInFlight = window.__bvThumbInFlight || {};
  window.__bvThumbLoading = false;
  let thumbFlushTimer = null;
  function applyThumbToDom(key, dataUrl) {
    document.querySelectorAll("img[data-bv-thumb]").forEach(img => {
      if (img.getAttribute("data-bv-thumb") !== key) return;
      if (dataUrl) {
        img.src = dataUrl;
        img.setAttribute("data-bv-loaded", "1");
        img.removeAttribute("data-bv-missing");
      } else {
        img.setAttribute("data-bv-missing", "1");
      }
      const wrap = img.closest(".bv-inbox-thumb-wrap");
      if (wrap) {
        wrap.classList.remove("bv-thumb-is-loading");
        wrap.classList.toggle("bv-thumb-is-missing", !dataUrl);
      }
    });
  }
  window.__bvFlushThumbQueue = function() {
    if (!window.__bvScriptable || window.__bvThumbLoading || !window.__bvThumbQueue.length) return;
    window.__bvThumbLoading = true;
    const a = document.createElement("a");
    a.href = "bvthumb://drain";
    document.body.appendChild(a); a.click(); a.remove();
  };
  window.__bvReceiveThumb = function(key, dataUrl) {
    delete window.__bvThumbInFlight[key];
    if (dataUrl) {
      delete window.__bvThumbMissing[key];
      window.__bvThumbCache[key] = dataUrl;
    } else {
      window.__bvThumbMissing[key] = true;
    }
    applyThumbToDom(key, dataUrl || "");
  };
  window.__bvRequestThumb = function(pid, thumbName) {
    if (!pid || !thumbName) return;
    const key = pid + "/" + thumbName;
    if (window.__bvThumbCache[key]) {
      applyThumbToDom(key, window.__bvThumbCache[key]);
      return;
    }
    document.querySelectorAll("img[data-bv-thumb]").forEach(img => {
      if (img.getAttribute("data-bv-thumb") !== key) return;
      const wrap = img.closest(".bv-inbox-thumb-wrap");
      if (wrap) wrap.classList.add("bv-thumb-is-loading");
    });
    if (window.__bvThumbInFlight[key]) return;
    if (!window.__bvScriptable) return;
    window.__bvThumbInFlight[key] = true;
    window.__bvThumbQueue.push({ pid, thumbName });
    clearTimeout(thumbFlushTimer);
    thumbFlushTimer = setTimeout(() => window.__bvFlushThumbQueue(), 16);
  };
  window.__bvRetryAllVisibleThumbs = function() {
    if (!window.__bvScriptable) return;
    document.querySelectorAll("img[data-bv-thumb]:not([data-bv-loaded='1'])").forEach(img => {
      const key = img.getAttribute("data-bv-thumb") || "";
      const slash = key.indexOf("/");
      if (slash > 0) window.__bvRequestThumb(key.slice(0, slash), key.slice(slash + 1));
    });
  };
  window.google = { script: { run: makeRunner(null, null, undefined) } };
  window.__bvReloadActiveProfile = function() { if (typeof loadData === "function") loadData(() => { if (typeof renderPage === "function") renderPage(typeof currentPage !== "undefined" ? currentPage : "dashboard"); }); };
  window.__bvLoadPersistedProfiles = function(raw) {
    try {
      const payload = typeof raw === "string" ? JSON.parse(raw) : raw;
      if (!payload || !Array.isArray(payload.edits) || !payload.edits.length) return;
      if (payload.exportedAt && BOOT.generatedAt && String(payload.exportedAt) <= String(BOOT.generatedAt)) return;
      let applied = false;
      payload.edits.forEach(op => {
        if (op && op.kind === "full_profile_replace" && op.profileId && op.data) {
          const cur = state.stores[op.profileId];
          const curTs = (cur && cur.updatedAt) || "";
          const newTs = op.data.updatedAt || op.at || "";
          if (!cur || !curTs || newTs >= curTs) {
            const prevInbox = (cur && cur.inbox) || [];
            state.stores[op.profileId] = Object.assign({}, op.data, { inbox: prevInbox });
            applied = true;
          }
        }
      });
      if (payload.meta && Array.isArray(payload.meta.profiles) && payload.meta.profiles.length) {
        if (!state.meta.activeProfileUpdatedAt || (payload.meta.activeProfileUpdatedAt || "") >= state.meta.activeProfileUpdatedAt) {
          state.meta = Object.assign({}, state.meta, payload.meta);
        }
      }
      if (applied) { persist(); if (window.__bvReloadActiveProfile) window.__bvReloadActiveProfile(); }
    } catch (_) {}
  };
  window.__bvLoadPersistedInbox = function(raw) {
    try {
      const arr = typeof raw === "string" ? JSON.parse(raw) : raw;
      if (!Array.isArray(arr) || !arr.length) return;
      arr.forEach(it => {
        const pid = (it && it.profileId) || activePid();
        if (!state.stores[pid]) return;
        const inbox = state.stores[pid].inbox || [];
        if (!inbox.some(x => x.id === it.id || (it.filename && x.filename === it.filename))) {
          inbox.unshift(it);
          state.stores[pid].inbox = inbox;
        }
      });
      persist();
    } catch (_) {}
  };
})();
</script>"##;

pub fn export_offline_app(cfg: &AppConfig) -> Result<String, String> {
    let _guard = export_lock().lock().unwrap_or_else(|e| e.into_inner());
    let meta = store::load_profiles_meta();
    let stores = sanitize_stores_for_mobile(&meta);
    let boot = json!({
        "generatedAt": now_iso(),
        "meta": meta,
        "stores": stores
    });
    let boot_json = serde_json::to_string(&boot)
        .map_err(|e| e.to_string())?
        .replace("</", "<\\/");
    let offline_js = OFFLINE_RPC_TEMPLATE.replace("__BV_OFFLINE_BOOT__", &boot_json);

    let mut html = INDEX_HTML.to_string();
    // Strip desktop-only tauri-shim.js & external css/js links when bundling standalone HTML
    html = html.replace(r#"<script src="tauri-shim.js"></script>"#, "");
    html = html.replace(r#"<link rel="stylesheet" href="desktop-enhancements.css" />"#, "");
    html = html.replace(r#"<link rel="stylesheet" href="mobile.css" />"#, "");
    html = html.replace(r#"<script src="desktop-enhancements.js"></script>"#, "");

    let head_inject = format!(
        "<meta name=\"viewport\" content=\"width=device-width, initial-scale=1.0, viewport-fit=cover, maximum-scale=1.0\" />\n<style>\n{ENH_CSS}\n{MOBILE_CSS}\n</style>\n{offline_js}"
    );
    if let Some(pos) = html.find("</head>") {
        html.insert_str(pos, &format!("{head_inject}\n"));
    } else {
        html = format!("{head_inject}\n{html}");
    }

    let enh_safe = ENH_JS.replace("</script>", "<\\/script>");
    let body_inject = format!("<script>\n{enh_safe}\n</script>");
    if let Some(pos) = html.find("</body>") {
        html.insert_str(pos, &format!("{body_inject}\n"));
    } else {
        html.push_str(&body_inject);
    }

    let mut out_path_str = String::new();
    if let Some(sync_root) = store::active_sync_root(cfg) {
        let _ = fs::create_dir_all(&sync_root);
        let out = sync_root.join("BonusVault-App.html");
        let tmp = sync_root.join("BonusVault-App.html.tmp");
        fs::write(&tmp, html.as_bytes()).map_err(|e| e.to_string())?;
        fs::rename(&tmp, &out).map_err(|e| e.to_string())?;
        out_path_str = out.to_string_lossy().to_string();
    }

    if let Some(scr_dir) = store::scriptable_docs_dir() {
        let out = scr_dir.join("BonusVault-App.html");
        let tmp = scr_dir.join("BonusVault-App.html.tmp");
        if fs::write(&tmp, html.as_bytes()).is_ok() {
            let _ = fs::rename(&tmp, &out);
        }
        let _ = store::write_json_atomic(&scr_dir.join("BonusVault-profiles.json"), &meta);
        sync_mobile_thumbs(&meta);
    }

    Ok(out_path_str)
}

pub fn export_static_snapshot(cfg: &AppConfig) -> Result<String, String> {
    let Some(sync_root) = store::active_sync_root(cfg) else {
        return Ok(String::new());
    };
    let meta = store::load_profiles_meta();
    let gen_at = Local::now().format("%b %d, %Y at %-I:%M %p").to_string();
    let mut sections = String::new();

    if let Some(profiles) = meta.get("profiles").and_then(|v| v.as_array()) {
        let multi = profiles.len() > 1;
        for p in profiles {
            let pid = safe_profile_id(as_str(p, "id"));
            let pname = as_str(p, "name");
            let st = store::load_store(&pid);
            let evs = collect_events(&st, if multi { Some(pname) } else { None });
            let accs = st.get("accounts").and_then(|v| v.as_array()).cloned().unwrap_or_default();
            let active_n = accs.iter().filter(|a| as_str(a, "status") == "active").count();
            let inc = st.get("incomeEntries").and_then(|v| v.as_array()).cloned().unwrap_or_default();
            let rec_tot: f64 = inc.iter().filter(|e| as_str(e, "status") == "Received").map(|e| as_f64(e, "amount")).sum();
            let exp_tot: f64 = inc.iter().filter(|e| as_str(e, "status") == "Expected").map(|e| as_f64(e, "amount")).sum();

            sections.push_str(&format!(
                r#"<section class="prof"><h2>{}</h2><div class="stats"><div><span>Active</span><strong>{}</strong></div><div><span>Received</span><strong>{}</strong></div><div><span>Expected</span><strong>{}</strong></div></div>"#,
                html_esc(pname), active_n, fmt_money0(rec_tot), fmt_money0(exp_tot)
            ));
            if !evs.is_empty() {
                sections.push_str("<h3>Upcoming Deadlines</h3>");
                for ev in &evs {
                    sections.push_str(&format!(
                        r#"<div class="card"><div class="row"><strong>{}</strong><span class="badge">{}</span></div><div class="sub">{}</div><a class="gcal" href="{}">Add to Google Calendar ↗</a></div>"#,
                        html_esc(&ev.title), html_esc(&ev.date), html_esc(&ev.notes), html_esc(&ev.google_url)
                    ));
                }
            }
            sections.push_str("</section>");
        }
    }

    let html = format!(
        r#"<!doctype html><html lang="en"><head><meta charset="utf-8"/><meta name="viewport" content="width=device-width,initial-scale=1,viewport-fit=cover"/><title>BonusVault Snapshot</title><style>body{{font-family:-apple-system,BlinkMacSystemFont,sans-serif;background:#0a0a0a;color:#f3f3f3;padding:18px;max-width:740px;margin:0 auto}}.brand{{font-size:24px;font-weight:800;color:#00ff9d}}.meta{{font-size:12px;color:#8e8e93;margin-bottom:16px}}.prof{{margin-top:20px}}.stats{{display:grid;grid-template-columns:repeat(3,1fr);gap:8px;margin-bottom:12px}}.stats div{{background:#141414;border:1px solid #262626;border-radius:12px;padding:10px}}.stats span{{display:block;font-size:11px;color:#8e8e93;text-transform:uppercase}}.stats strong{{font-size:18px;color:#00ff9d}}.card{{background:#141414;border:1px solid #262626;border-radius:12px;padding:12px;margin-bottom:8px}}.row{{display:flex;justify-content:space-between;gap:10px}}.badge{{font-size:12px;color:#ffd45c;white-space:nowrap}}.sub{{font-size:12.5px;color:#aaa;margin-top:4px}}.gcal{{display:inline-block;margin-top:6px;font-size:12px;color:#00ff9d;text-decoration:none}}</style></head><body><div class="brand">BonusVault</div><div class="meta">Offline Snapshot · {}</div>{}</body></html>"#,
        html_esc(&gen_at), sections
    );

    let _ = fs::create_dir_all(&sync_root);
    let out = sync_root.join("BonusVault.html");
    let tmp = sync_root.join("BonusVault.html.tmp");
    fs::write(&tmp, html.as_bytes()).map_err(|e| e.to_string())?;
    fs::rename(&tmp, &out).map_err(|e| e.to_string())?;
    Ok(out.to_string_lossy().to_string())
}
