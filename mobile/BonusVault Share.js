// Variables used by Scriptable.
// These must be at the very top of the file. Do not edit.
// icon-color: deep-green; icon-glyph: share-square;
// always-run-in-app: true;
// share-sheet-inputs: image, file-url;

// BonusVault Share — Dynamic iOS Photos Share Sheet -> Desktop Inbox
// Reads your live profile list & active selection directly from iCloud Drive
// (BonusVault-profiles.json or BonusVault/profiles.json). Zero hardcoded names!

async function loadProfiles(fm, docsDir) {
  const candidates = [
    fm.joinPath(docsDir, "BonusVault-profiles.json"),
    fm.joinPath(fm.joinPath(docsDir, "BonusVault"), "profiles.json"),
  ];
  for (const path of candidates) {
    try {
      if (fm.fileExists(path)) {
        if (!fm.isFileDownloaded(path)) await fm.downloadFileFromiCloud(path);
        const raw = fm.readString(path);
        if (raw) {
          const parsed = JSON.parse(raw);
          if (Array.isArray(parsed.profiles) && parsed.profiles.length > 0) {
            return {
              activeProfile: parsed.activeProfile || parsed.profiles[0].id,
              profiles: parsed.profiles.map((p) => ({
                id: String(p.id || "default"),
                name: String(p.name || p.id || "Default"),
              })),
            };
          }
        }
      }
    } catch (_) {}
  }
  return { activeProfile: "default", profiles: [{ id: "default", name: "Default" }] };
}

try {
  const images = Array.isArray(args.images) ? args.images : [];
  const fileURLs = Array.isArray(args.fileURLs) ? args.fileURLs : [];
  const total = images.length + fileURLs.length;

  if (!total) {
    const alert = new Alert();
    alert.title = "BonusVault Share";
    alert.message = "No photos received.\n\nIn Photos, select photo(s) → Share → Scriptable → BonusVault Share.";
    alert.addAction("OK");
    await alert.present();
    Script.complete();
    return;
  }

  const fm = FileManager.iCloud();
  const docsDir = fm.documentsDirectory();
  const meta = await loadProfiles(fm, docsDir);

  // Put the desktop's currently active profile first for 1-tap convenience
  const sorted = meta.profiles.slice().sort((a, b) => {
    if (a.id === meta.activeProfile) return -1;
    if (b.id === meta.activeProfile) return 1;
    return a.name.localeCompare(b.name);
  });

  const picker = new Alert();
  picker.title = `Send ${total} photo${total === 1 ? "" : "s"} to BonusVault`;
  picker.message = "Choose a profile (synced from desktop):";
  for (const p of sorted) {
    picker.addAction(p.id === meta.activeProfile ? `${p.name} (Active)` : p.name);
  }
  picker.addCancelAction("Cancel");

  const choice = await picker.presentSheet();
  if (choice === -1) {
    Script.complete();
    return;
  }

  const profile = sorted[choice];
  const targetDir = fm.joinPath(
    fm.joinPath(fm.joinPath(docsDir, "BonusVault-pending"), "inbox"),
    profile.id
  );
  if (!fm.fileExists(targetDir)) fm.createDirectory(targetDir, true);

  const stamp = new Date().toISOString().replace(/[:.]/g, "-").slice(0, 19);
  let saved = 0;

  for (let i = 0; i < images.length; i++) {
    const data = Data.fromJPEG(images[i], 0.72);
    if (!data) continue;
    const rand = Math.random().toString(36).slice(2, 5);
    fm.write(fm.joinPath(targetDir, `shot_${stamp}_${i + 1}_${rand}.jpg`), data);
    saved++;
  }

  for (let i = 0; i < fileURLs.length; i++) {
    const u = String(fileURLs[i] || "");
    if (!u) continue;
    const raw = Data.fromFile(u);
    if (!raw) continue;
    const m = u.toLowerCase().match(/\.(jpg|jpeg|png|webp|gif|heic)$/);
    const ext = m ? m[1] : "jpg";
    const rand = Math.random().toString(36).slice(2, 5);
    fm.write(fm.joinPath(targetDir, `shot_${stamp}_f${i + 1}_${rand}.${ext}`), raw);
    saved++;
  }

  const ok = new Alert();
  ok.title = "Sent!";
  ok.message = `Saved ${saved} photo${saved === 1 ? "" : "s"} for ${profile.name} to iCloud.\n\nBonusVault on desktop will import them automatically (or click ↻ Sync).`;
  ok.addAction("Done");
  await ok.present();
} catch (err) {
  const e = new Alert();
  e.title = "BonusVault Share Error";
  e.message = String(err && err.message ? err.message : err);
  e.addAction("OK");
  await e.present();
}

Script.complete();
