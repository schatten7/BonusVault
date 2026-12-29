# BonusVault

A **local-first, privacy-respecting desktop app** for tracking bank account bonuses, direct deposit requirements, monthly fee waivers, planned transfers, re-eligibility dates, shopping portal offers, screenshots, and tax-ready income — built with **Tauri v2 (Rust)** for **macOS, Windows, and Linux**, plus an optional zero-server **iPhone/iPad Scriptable companion**.

- **Zero accounts, zero API keys, zero OAuth setup**
- **Unlimited dynamic profiles** — all profiles and your active selection sync automatically
- **Conflict-free cloud sync** — per-record Last-Write-Wins merging (`updatedAt` timestamps + deletion tombstones) across iCloud Drive, Dropbox, OneDrive, Google Drive, Nextcloud, or Syncthing
- **Cross-platform calendar integration** — non-destructive 2-way sync preserving user-added events and notes across Apple Calendar (macOS), `.ics` import/export (Outlook, Thunderbird, Windows/GNOME Calendar), optional **CalDAV** (iCloud, Fastmail, Nextcloud), **Google Calendar Import**, and per-deadline **`+ Google Cal`** quick-add links
- **In-app auto-updater** — checks GitHub Releases on startup and offers one-click **Install & Restart** (starting with `v1.0.4`)

> **Help Wanted — Testing:** I currently only have access to **macOS** and **iCloud Drive**, so **Windows**, **Linux**, and non-Apple cloud providers (**Dropbox, OneDrive, Google Drive, Nextcloud, Syncthing**) haven't been tested firsthand yet. Bug reports and pull requests are very welcome!
- **Auto-saved 8-tab `.xlsx` workbook** per profile (opens in Excel, Numbers, Google Sheets, or LibreOffice)
- **Screenshot Inbox** with cross-platform pure-Rust thumbnails, SHA-256 deduplication, and EXIF capture dates
- **System tray background mode** with native OS deadline notifications and optional [`ntfy.sh`](https://ntfy.sh/) push alerts

---

## Quick Download & Setup

1. Go to the **Releases** tab and download the installer for your OS:
   - **macOS (Apple Silicon / M1–M4):** `BonusVault_*_aarch64.dmg`
   - **macOS (Intel):** `BonusVault_*_x64.dmg`
   - **Windows (64-bit):** `BonusVault_*_x64-setup.exe` or `.msi`
   - **Linux (64-bit):** `BonusVault_*_amd64.AppImage` or `.deb`
2. **Unsigned v1 note** (these builds aren't code-signed yet):
   - **macOS:** After dragging `BonusVault.app` into **Applications**, open the **Terminal** app (Spotlight → `Terminal`), paste the command below, and press **Return**:
     ```bash
     xattr -cr /Applications/BonusVault.app
     ```
     Then launch BonusVault normally from Applications or Spotlight. (On newer macOS versions, right-click → Open no longer bypasses Gatekeeper.)
   - **Windows:** If SmartScreen appears, click **More info → Run anyway**.
   - **Linux (`.AppImage`):** Make it executable (`chmod +x BonusVault_*.AppImage`) and run it.
3. Launch **BonusVault** — on first run, the welcome wizard lets you:
   - Name your first profile (you can add unlimited profiles anytime from the sidebar)
   - Choose a cloud sync folder (auto-detects **iCloud Drive** on macOS/Windows, or pick Dropbox / OneDrive / Google Drive / Syncthing / Nextcloud, or stay **local-only**)
   - Optionally load fictional sample data to explore every view

---

## Cloud Sync (Multi-Profile, Conflict-Free)

Open **Settings → Cloud Sync Folder** anytime to change your sync folder:
- **macOS & Windows:** Auto-detects iCloud Drive if installed, or choose any synced folder.
- **Linux:** Pick your Dropbox, Nextcloud, Google Drive, or Syncthing folder.

Every device reads and writes:
- `<sync-folder>/profiles.json` (all profiles + active selection timestamp + deletion tombstones)
- `<sync-folder>/profiles/<profileId>/data.json` (merged **per record by `id`** using ISO-8601 `updatedAt` timestamps so edits on two devices never overwrite each other)
- `<sync-folder>/sheets/BonusVault - <Profile>.xlsx` (auto-updated 8-tab workbook)
- `<sync-folder>/calendars/BonusVault - <Profile>.ics` (auto-updated calendar file)

---

## Calendar Setup (All OSes)

Open **Settings → Calendar & Google Calendar Alerts**:
- **Google Calendar (Windows, Linux, macOS):**
  - Click **Import into Google Calendar** (opens Google Calendar's Import page and reveals `BonusVault.ics`), **OR**
  - Expand **Quick-add individual deadlines to Google Calendar** and click **`+ Google Cal`** next to any deadline for a zero-setup prefilled event!
- **Outlook, Thunderbird, Windows Calendar, GNOME Calendar:**
  - Click **Open .ics in Calendar App** (or **Export .ics File**).
- **Apple Calendar (macOS):**
  - Create an iCloud calendar matching the profile's calendar name (e.g., `BonusVault - Personal`) and click **Sync to Apple Calendar** so reminders appear on iPhone, iPad, and Apple Watch.

---

## Optional iPhone / iPad Companion (Apple Shortcuts & Scriptable)

See [mobile/README.md](mobile/README.md) for the 3-minute setup guide using the included Apple-signed **[BonusVault Share.shortcut](mobile/BonusVault%20Share.shortcut)** (zero Scriptable required for screenshots!) and the optional free **Scriptable** offline app. Everything reads your live profile list dynamically — zero hardcoded names.

---

## Building from Source

BonusVault uses **pure Rust + vanilla HTML/CSS/JS** (no Node.js / `npm` build step required).

### Prerequisites
- [Rust](https://rustup.rs/) (`rustup default stable`)
- Tauri CLI: `cargo install tauri-cli`
- **Linux only:**
  ```bash
  sudo apt-get install libwebkit2gtk-4.1-dev libappindicator3-dev librsvg2-dev patchelf libssl-dev build-essential
  ```

### Run & Build
```bash
# Run unit tests (business logic, LWW sync, xlsx writer, .ics & Google Calendar links)
cargo test --manifest-path src-tauri/Cargo.toml

# Run in dev mode
cargo tauri dev

# Build release installer for your OS
cargo tauri build
```

---

## Privacy & License

- All financial data stays **strictly on your device** and inside the cloud folder you choose — BonusVault has **no telemetry, analytics, or remote backend**.
- Licensed under **GPL-3.0** — see [LICENSE](LICENSE).
