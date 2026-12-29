# BonusVault iPhone / iPad Companion (Scriptable)

BonusVault includes an optional **zero-server, offline iPhone companion** powered by the free [Scriptable](https://scriptable.app/) app and iCloud Drive.

It reads **all of your profiles dynamically** from `BonusVault-profiles.json` (automatically kept in sync with the desktop app — no hardcoded names, and the desktop's currently active profile is listed first!).

## Quick Setup (3 minutes)

1. Install **Scriptable** from the iOS App Store.
2. **Make sure Scriptable is syncing to iCloud Drive** *(required — otherwise BonusVault can't see your iPhone scripts or screenshots)*:
   - On iPhone/iPad, open **Settings → [Your Name] → iCloud → iCloud Drive** (or **Drive**) and make sure **Sync this iPhone** is **ON**.
   - Tap **Apps Syncing to iCloud Drive** (on the same screen) and make sure **Scriptable** is toggled **ON**.
   - Open **Scriptable** once, tap the **gear icon** (top-left) → make sure **iCloud Drive** is enabled (you should see the **iCloud Drive → Scriptable** folder appear in the **Files** app and on your Mac).
3. On your desktop, open **BonusVault → Settings → Cloud Sync** and make sure your sync folder is set to **iCloud Drive** (auto-detected on macOS and iCloud for Windows).
4. Copy both scripts from this folder into **iCloud Drive → Scriptable**:
   - `BonusVault-Launcher.js` — opens your full offline BonusVault app.
   - `BonusVault Share.js` — lets you send bank bonus screenshots straight from the iOS **Photos Share Sheet** to any profile's Inbox.
5. Open Scriptable on iPhone and tap **BonusVault-Launcher** to launch the app!
   - Optional: tap the **...** menu on `BonusVault-Launcher` → **Add to Home Screen** for a native app icon.
   - To send screenshots: select photo(s) in **Photos → Share → Scriptable → BonusVault Share**, pick a profile, and BonusVault on desktop will pull & thumbnail them automatically.

### Native Apple Share Sheet Shortcut (Recommended for Sharing Screenshots from iOS Natively to BonusVault)

The included **[BonusVault Share.shortcut](BonusVault%20Share.shortcut)** is **Apple-signed**, has **zero hardcoded profile names**, and works **even without Scriptable installed**.

- **On iPhone / iPad (no Mac needed):**
  1. Open this repo in **Safari** on your iPhone or iPad and tap **[BonusVault Share.shortcut](BonusVault%20Share.shortcut)** → **Download** (or the `⋯` / download button for the raw file).
  2. Open the **Files** app → **Downloads** and tap **`BonusVault Share.shortcut`**.
  3. Tap **Add Shortcut** when the Shortcuts sheet appears.
- **On macOS (syncs to iPhone / iPad via iCloud):**
  1. Download **`BonusVault Share.shortcut`** from this folder and double-click it.
  2. Click **Add Shortcut** — it automatically syncs to your iPhone and iPad via **iCloud Shortcuts**.

Then:
1. Make sure your desktop app is syncing to **iCloud Drive** (`iCloud Drive → BonusVault/` — works on both macOS and **iCloud for Windows**).
2. In **Photos**, select one or more screenshots → tap **Share → BonusVault Share** → pick any of your live profiles!
   - The Shortcut reads your current profiles dynamically from `iCloud Drive/BonusVault/profiles.json` and saves the image(s) straight into `iCloud Drive/BonusVault/pending/inbox/<profile_id>/`.
   - BonusVault on desktop automatically imports, EXIF-dates, deduplicates, and thumbnails them.

*(Tip: on your first run, iOS/macOS will ask once for permission to access iCloud Drive and save files — tap **Always Allow**.)*

## How Conflict-Free Sync Works
- Every profile edit carries an ISO-8601 `updatedAt` timestamp (plus deletion tombstones).
- When your desktop pulls queued edits from `BonusVault-pending/`, it merges **per record by `id`** so unrelated changes made on your desktop and iPhone are both preserved.
