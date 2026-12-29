# BonusVault iPhone / iPad Companion (Scriptable)

BonusVault includes an optional **zero-server, offline iPhone companion** powered by the free [Scriptable](https://scriptable.app/) app and iCloud Drive.

It reads **all of your profiles dynamically** from `BonusVault-profiles.json` (automatically kept in sync with the desktop app — no hardcoded names, and the desktop's currently active profile is listed first!).

## Quick Setup (3 minutes)

1. Install **Scriptable** from the iOS App Store.
2. On your desktop, open **BonusVault** → **Settings → Cloud Sync** and make sure your sync folder is set to **iCloud Drive** (auto-detected on macOS and iCloud for Windows).
3. Copy both scripts from this folder into **iCloud Drive → Scriptable**:
   - `BonusVault-Launcher.js` — opens your full offline BonusVault app.
   - `BonusVault Share.js` — lets you send bank bonus screenshots straight from the iOS **Photos Share Sheet** to any profile's Inbox.
4. Open Scriptable on iPhone and tap **BonusVault-Launcher** to launch the app!
   - Optional: tap the **...** menu on `BonusVault-Launcher` → **Add to Home Screen** for a native app icon.
   - To send screenshots: select photo(s) in **Photos → Share → Scriptable → BonusVault Share**, pick a profile, and BonusVault on desktop will pull & thumbnail them automatically.

## How Conflict-Free Sync Works
- Every profile edit carries an ISO-8601 `updatedAt` timestamp (plus deletion tombstones).
- When your desktop pulls queued edits from `BonusVault-pending/`, it merges **per record by `id`** so unrelated changes made on your desktop and iPhone are both preserved.
