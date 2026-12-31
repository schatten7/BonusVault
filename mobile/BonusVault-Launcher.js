// Variables used by Scriptable.
// These must be at the very top of the file. Do not edit.
// icon-color: deep-green; icon-glyph: vault;
// always-run-in-app: true;

// BonusVault Offline Mobile App Launcher (iOS / iPadOS)
// Opens BonusVault-App.html synced from your desktop app via iCloud Drive,
// loads 900px screenshot thumbnails, queues offline photos, and persists
// offline edits straight into Scriptable/BonusVault-pending/.

const fm = FileManager.iCloud();
const docsDir = fm.documentsDirectory();
const htmlPath = fm.joinPath(docsDir, "BonusVault-App.html");
const pendingRoot = fm.joinPath(docsDir, "BonusVault-pending");
const thumbsRoot = fm.joinPath(docsDir, "BonusVault-thumbs");

if (!fm.fileExists(htmlPath)) {
  const err = new Alert();
  err.title = "BonusVault Not Synced Yet";
  err.message = "Open BonusVault on your desktop and enable iCloud Drive sync (Settings → Cloud Sync) to generate BonusVault-App.html.";
  err.addAction("OK");
  await err.present();
  Script.complete();
  return;
}

if (fm.isFileStoredIniCloud(htmlPath)) {
  await fm.downloadFileFromiCloud(htmlPath);
}

const html = fm.readString(htmlPath) || "";
const statePath = fm.joinPath(pendingRoot, "mobile_inbox_state.json");
const profStatePath = fm.joinPath(pendingRoot, "mobile_profile_state.json");
let persistedInbox = "[]";
let persistedProfiles = "null";
try {
  if (fm.fileExists(statePath)) {
    if (fm.isFileStoredIniCloud(statePath)) await fm.downloadFileFromiCloud(statePath);
    persistedInbox = fm.readString(statePath) || "[]";
  }
} catch (_) { persistedInbox = "[]"; }
try {
  if (fm.fileExists(profStatePath)) {
    if (fm.isFileStoredIniCloud(profStatePath)) await fm.downloadFileFromiCloud(profStatePath);
    persistedProfiles = fm.readString(profStatePath) || "null";
  }
} catch (_) { persistedProfiles = "null"; }

const wv = new WebView();

wv.shouldAllowRequest = (req) => {
  const url = req.url || "";
  if (url.startsWith("bvthumb://")) {
    (async () => {
      try {
        while (true) {
          const jsonStr = await wv.evaluateJavaScript("JSON.stringify((window.__bvThumbQueue && window.__bvThumbQueue.shift()) || null)");
          const obj = jsonStr ? JSON.parse(jsonStr) : null;
          if (!obj || !obj.pid || !obj.thumbName) break;
          const safePid = String(obj.pid).replace(/[^a-zA-Z0-9._-]/g, "").replace(/\.\./g, "");
          const safeName = String(obj.thumbName).replace(/[^a-zA-Z0-9._-]/g, "").replace(/\.\./g, "");
          if (!safePid || !safeName) continue;
          const p = fm.joinPath(fm.joinPath(thumbsRoot, safePid), safeName);
          const key = safePid + "/" + safeName;
          if (fm.fileExists(p)) {
            if (fm.isFileStoredIniCloud(p)) await fm.downloadFileFromiCloud(p);
            const d = Data.fromFile(p);
            if (d) {
              const b64 = d.toBase64String();
              await wv.evaluateJavaScript(
                "window.__bvReceiveThumb && window.__bvReceiveThumb(" +
                JSON.stringify(key) + "," +
                JSON.stringify("data:image/jpeg;base64," + b64) + "); true;"
              );
              continue;
            }
          }
          await wv.evaluateJavaScript(
            "window.__bvReceiveThumb && window.__bvReceiveThumb(" +
            JSON.stringify(key) + ", ''); true;"
          );
        }
      } catch (_) {}
      try { await wv.evaluateJavaScript("window.__bvThumbLoading = false; if(window.__bvThumbQueue && window.__bvThumbQueue.length && window.__bvFlushThumbQueue) window.__bvFlushThumbQueue(); true;"); } catch (_) {}
    })();
    return false;
  }
  if (url.startsWith("bvsaveimg://")) {
    (async () => {
      let saved = 0;
      let stateArr = [];
      try {
        if (fm.fileExists(statePath)) stateArr = JSON.parse(fm.readString(statePath) || "[]") || [];
      } catch (_) { stateArr = []; }
      try {
        while (true) {
          const jsonStr = await wv.evaluateJavaScript("JSON.stringify((window.__bvImgQueue && window.__bvImgQueue.shift()) || null)");
          const obj = jsonStr ? JSON.parse(jsonStr) : null;
          if (!obj || !obj.dataUrl) break;
          const pid = obj.profileId || "default";
          const fname = (obj.filename || ("shot_" + Date.now() + ".jpg")).replace(/[^a-zA-Z0-9._-]/g, "_");
          const dataUrl = String(obj.dataUrl || "");
          const commaIdx = dataUrl.indexOf(",");
          const b64 = commaIdx >= 0 ? dataUrl.slice(commaIdx + 1) : dataUrl;
          const shotDir = fm.joinPath(fm.joinPath(pendingRoot, "inbox"), pid);
          if (!fm.fileExists(shotDir)) fm.createDirectory(shotDir, true);
          fm.write(fm.joinPath(shotDir, fname), Data.fromBase64String(b64));
          stateArr.unshift({
            id: obj.id || ("inb_mob_" + Date.now()),
            profileId: pid,
            filename: fname,
            originalName: obj.originalName || fname,
            note: obj.note || "",
            done: false,
            queuedMobile: true,
            accountIds: Array.isArray(obj.accountIds) ? obj.accountIds : [],
            createdAt: obj.createdAt || new Date().toISOString().slice(0, 16).replace("T", " "),
            capturedAt: obj.capturedAt || obj.createdAt || new Date().toISOString().slice(0, 16).replace("T", " "),
            dateSource: obj.dateSource || "mobile",
            thumbUrl: obj.thumbUrl || "",
            dataUrl: obj.dataUrl || ""
          });
          saved++;
        }
        if (!fm.fileExists(pendingRoot)) fm.createDirectory(pendingRoot, true);
        fm.writeString(statePath, JSON.stringify(stateArr));
        await wv.evaluateJavaScript('window.__bvImgSending = false; if(window.__bvImgQueue && window.__bvImgQueue.length && window.__bvFlushImgQueue) window.__bvFlushImgQueue(); if(' + saved + ' > 0) { if(window.__bvShowSyncToast) window.__bvShowSyncToast("Queued ' + saved + ' photo(s) on iPhone — may take a moment to sync to iCloud", 6000); else if(typeof showToast==="function") showToast("Queued ' + saved + ' photo(s) for desktop!"); } true;');
      } catch (e) {
        await wv.evaluateJavaScript('window.__bvImgSending = false; if(typeof showToast==="function") showToast("Save failed: " + ' + JSON.stringify(String(e)) + '); true;');
      }
    })();
    return false;
  }
  if (url.startsWith("bvsave://")) {
    try {
      const rest = url.slice("bvsave://".length);
      const hashIdx = rest.indexOf("#");
      const name = decodeURIComponent(hashIdx >= 0 ? rest.slice(0, hashIdx) : rest);
      const payload = decodeURIComponent(hashIdx >= 0 ? rest.slice(hashIdx + 1) : "{}");
      if (!fm.fileExists(pendingRoot)) fm.createDirectory(pendingRoot, true);
      fm.writeString(fm.joinPath(pendingRoot, name), payload);
      // Persist latest profile snapshot on real iCloud disk so edits survive force-close even while desktop is off
      try { fm.writeString(profStatePath, payload); } catch (_) {}
      wv.evaluateJavaScript('if(window.__bvShowSyncToast) window.__bvShowSyncToast("Saved on iPhone — may take a moment to sync to iCloud", 6000); else if(typeof showToast==="function") showToast("Saved to iCloud ✓");');
    } catch (e) {
      wv.evaluateJavaScript('if(typeof showToast==="function")showToast("Could not save edits: " + ' + JSON.stringify(String(e)) + ');');
    }
    return false;
  }
  return true;
};

await wv.loadHTML(html);
await wv.evaluateJavaScript(
  "window.__bvScriptable = true;" +
  "if(document.body) document.body.classList.add('bv-scriptable');" +
  "if(window.__bvSyncMobileNavState) window.__bvSyncMobileNavState();" +
  "if(window.__bvRetryAllVisibleThumbs) window.__bvRetryAllVisibleThumbs();" +
  "if(window.__bvLoadPersistedProfiles) window.__bvLoadPersistedProfiles(" + JSON.stringify(persistedProfiles) + ");" +
  "if(window.__bvLoadPersistedInbox) window.__bvLoadPersistedInbox(" + JSON.stringify(persistedInbox) + ");" +
  "true;"
);
// Present in native sheet mode (false) so Scriptable's X and Share buttons sit
// in a real iOS bar OUTSIDE the webview instead of overlapping app content.
await wv.present(false);
Script.complete();
