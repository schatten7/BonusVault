// Variables used by Scriptable.
// These must be at the very top of the file. Do not edit.
// icon-color: deep-green; icon-glyph: vault;
// always-run-in-app: true;

// BonusVault Offline App Launcher (iOS / iPadOS)
// Opens BonusVault-App.html synced from your desktop app via iCloud Drive
// and saves offline edits straight into Scriptable/BonusVault-pending/.

const fm = FileManager.iCloud();
const docs = fm.documentsDirectory();
const htmlPath = fm.joinPath(docs, "BonusVault-App.html");
const pendingDir = fm.joinPath(docs, "BonusVault-pending");

if (!fm.fileExists(htmlPath)) {
  const a = new Alert();
  a.title = "BonusVault Not Synced Yet";
  a.message = "Open BonusVault on your Mac and enable iCloud Drive sync (Settings → Cloud Sync) to generate BonusVault-App.html.";
  a.addAction("OK");
  await a.present();
  Script.complete();
  return;
}

if (!fm.isFileDownloaded(htmlPath)) {
  await fm.downloadFileFromiCloud(htmlPath);
}

const html = fm.readString(htmlPath) || "";
const wv = new WebView();
wv.shouldAllowRequest = (req) => {
  const url = String(req.url || "");
  if (url.startsWith("bvsave://")) {
    try {
      const rest = url.slice("bvsave://".length);
      const hashIdx = rest.indexOf("#");
      const name = decodeURIComponent(hashIdx >= 0 ? rest.slice(0, hashIdx) : rest);
      const json = decodeURIComponent(hashIdx >= 0 ? rest.slice(hashIdx + 1) : "{}");
      if (!fm.fileExists(pendingDir)) fm.createDirectory(pendingDir, true);
      fm.writeString(fm.joinPath(pendingDir, name), json);
    } catch (err) {
      console.error("bvsave error: " + err);
    }
    return false;
  }
  return true;
};

await wv.loadHTML(html);
await wv.evaluateJavaScript("window.__bvScriptable = true;");
await wv.present(true);
Script.complete();
