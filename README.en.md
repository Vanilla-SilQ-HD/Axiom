<p align="center">
  <img src="assets/logo.svg" width="84" height="84" alt="Silqo logo">
</p>

<h1 align="center">Silqo</h1>
<p align="center">A Rust browser for Windows and Linux with English and Russian controls</p>
<p align="center">
  <a href="https://github.com/Vanilla-SilQ-HD/Axiom/releases"><strong>Download Silqo</strong></a> ·
  <a href="README.md">Русский</a> ·
  <a href="#bring-your-data">Import data</a> ·
  <a href="PRIVACY.md#silqo-privacy-policy-english">Privacy</a> ·
  <a href="LICENSE">MIT</a>
</p>

**Silqo** is an independent fork of [Axiom](https://github.com/mylifeitsbest/axiom). It has a separate profile and release channel. Both browsers can run side by side.

<p align="center">
  <img src="assets/screenshots/silqo-appearance-en.png" width="920" alt="Silqo in English with six themes and a language switch">
</p>

## Get started

Choose the newest [Silqo preview](https://github.com/Vanilla-SilQ-HD/Axiom/releases) for your system. Checksums are in `SHA256SUMS.txt` on the same release page.

| Platform | Download |
| --- | --- |
| Windows 10 or 11 x64 with WebView2 | `Silqo-windows-x64.exe` or `Silqo-windows-x64.zip` |
| Ubuntu 22.04+, Debian 12+ or Kali x64 | `silqo_amd64.deb` |
| Arch Linux x86_64 | `silqo-x86_64.pkg.tar.zst` |
| Other x86_64 Linux systems with WebKitGTK 4.1 | `silqo-linux-x86_64.tar.gz` |

On Windows, run the EXE or open `silqo.exe` from the extracted ZIP. Current preview builds are unsigned. Select **Settings → System → Install** to add Silqo to your Start menu. On Linux, launch `silqo-browser`.

Choose **English** on the welcome screen or open **Настройки → Внешний вид → Язык интерфейса**. Some secondary dialogs may still display Russian text.

## Bring your data

On the welcome screen or under **Settings → Data**, select a browser, choose what to copy and click **Import**. Silqo can import bookmarks and browsing history from Axiom, Chrome, Edge, Firefox and other supported browsers. You can also opt into importing Axiom’s theme, tab layout, built-in search engine and startup preferences.

<p align="center">
  <img src="assets/screenshots/silqo-import-en.png" width="840" alt="Select a browser and the data to import during setup">
</p>

Axiom and Silqo Preview 5 share one source profile. Silqo keeps your original profile intact, skips duplicate addresses and limits history to 5,000 addresses. This import excludes passwords and cookies. If a browser locks its files, close it and retry.

The default data folder is `%LOCALAPPDATA%\Silqo\data` on Windows and `~/.local/share/silqo` on Linux, subject to `XDG_DATA_HOME`. For a portable copy, set `SILQO_PROFILE` to a separate directory.

## Use separate profiles

Select the profile icon next to Settings, then **New profile**. In a narrow window, look under **More**. Enter a name, choose a color and avatar, then select **Create and open**. Use initials, an icon, or a photo (PNG, JPEG, or WebP up to 5 MB). The new window uses your interface language and lets you start fresh or import data on the welcome screen.

Each profile has its own tabs, bookmarks, history, settings, passwords and site logins. You can keep several profiles open at once. Select a profile to return to its window. Use the pencil to edit the current profile’s name, color and avatar.

- **Startup and links.** In the profile menu, choose the profile Silqo opens on launch or select **Ask every time**. Choose a separate profile for links from other apps. Both settings start with the default profile.
- **Site rules.** Enter a domain or paste a web address, choose a profile and select **Add**. For example, open links to `github.com` from your chat app in Work. Give `gist.github.com` its own rule. Navigation inside the browser stays in the current profile.
- **Open in another profile.** Right-click a website tab and choose a profile. Silqo opens the URL using that profile’s sign-in and keeps the original tab open. This action is unavailable in Incognito, on local files and on built-in pages.
- **Shortcuts.** The monitor icon next to a profile creates a desktop shortcut. It opens that profile directly, even after you rename it. The shortcut points to the current Silqo executable. Some Linux desktops require you to allow launching the `.desktop` file.

<p align="center">
  <img src="assets/screenshots/silqo-profile-rules-en.png" width="840" alt="Choose a startup profile in Silqo and set rules for links from other apps">
</p>

To back up profiles, close Silqo and copy the entire data folder including `profiles.json`, `profile-preferences.json` (if present) and `profiles`. Close other profiles before updating Silqo on Windows.

## Tab library

Press `Ctrl+Shift+A` or select the books icon next to your profile. In a narrow window, look under **More → Tab library**.

- **Tabs.** Search by title, address, workspace or group. Use ↑ and ↓ to select a result and press Enter to switch to its window and workspace.
- **Sessions.** Select **Save session**, enter a name and choose the current window or all regular windows. Silqo restores groups, pinned tabs, workspaces and split views in new windows. Your current tabs stay open.
- **Favorites.** Select the star next to a session to launch it from the new tab page. If you hide site tiles in Settings, you can still open sessions from the library.
- **Collections.** Right-click a website tab and choose **Add to collection**. Create a collection or select an existing one. Each link opens in a new tab.
- **Duplicates.** Silqo compares full addresses, including queries and fragments. Select the copies to close, review them and confirm. Save any edits on those pages first. At least one copy stays open.

<p align="center">
  <img src="assets/screenshots/silqo-tab-library-en.png" width="840" alt="Searching tabs across two Silqo windows with workspace and group names">
</p>

The library is available in regular windows of the current profile. Sessions and collections save HTTP and HTTPS pages with no username or password in the address. A session can hold up to 500 tabs across 32 windows.

## Restore tabs and back up your data

In **Tab library** (`Ctrl+Shift+A`), use the following controls.

- **Closed** lets you search up to 25 tabs and 10 windows closed during the current run. Each entry shows when it was closed.
- In **Snapshots → Customize**, opt in to snapshots every 5, 15, 30 or 60 minutes and on exit. Choose a retention period from 1 to 30 days. The local archive holds at most 240 snapshots or 16 MiB.
- Select the eye next to a session or open a snapshot or closed window. Choose individual tabs, groups, workspaces or windows. **Skip open tabs** omits pages already open in regular windows of this profile.
- **Update session** saves the current window or all regular windows. One session per profile can update every five minutes and on exit. Rolling back to the previous version turns automatic updates off.

Use **Settings → Data → Backup** to export or import bookmarks, collections, sessions and supported preferences. Review additions and choose categories before importing. Keep this unencrypted JSON file private. It contains full page addresses. Transfer notes and reading lists separately with Silqo Sync.

## Vertical tabs and sidebar

- `Ctrl+Shift+Y` toggles vertical tabs. In **Settings → Layout**, choose the side, tab height and workspace search. Drag the divider of a pinned sidebar or select it with Tab and press ← or →. Double-click to reset the width.
- `Ctrl+Shift+E` opens bookmarks, notes and your reading list. Notes save automatically. You can link the current page. Right-click a tab and choose **Read later** to store an article. Archived items can be restored.
- On a web page, press `Ctrl+Shift+F` to enter or exit focus mode. Choose a timer at the bottom of the sidebar. Silqo restores your layout when the timer ends.

<p align="center">
  <img src="assets/screenshots/silqo-desk-en.png" width="1000" alt="Silqo with vertical tab groups on the left, favorite sessions in the center and notes in the right sidebar">
</p>

## Silqo Sync

Open **Settings → Data → Silqo Sync**. Sync is off by default.

1. Choose a shared folder managed by a tool such as Syncthing or OneDrive, or set up [your own server](server/silqo-sync/README.en.md). Folder sync creates a `Silqo Sync` subfolder. You can also select that subfolder directly.
2. On the first device, generate a sync key and save it somewhere safe. Use the same storage and key on the other devices. Reconnect after restarting the browser.
3. Select **Connect and sync**. Sync the device you edited first, then the other device. You can repeat the exchange automatically every five minutes.

Silqo merges bookmarks, collections, manually saved sessions, notes and reading lists. Concurrent edits to a note’s text keep both versions. Deletions do not propagate. Passwords, cookies, settings, open tabs, the auto-updated session and snapshots stay local. See [privacy details](PRIVACY.md#silqo-privacy-policy-english).

## Everyday use

- Organize tabs into workspaces and groups, view two pages side by side or put inactive tabs to sleep.
- Customize the appearance and built-in ad blocker in `silqo://settings`.
- Open history with `Ctrl+H`, downloads with `Ctrl+J` and the task manager with `Shift+Esc`.
- Press `Ctrl+K` for the assistant. Under **Settings → Search and AI**, choose a compatible provider, such as OpenAI or a local Ollama server. Your provider receives the prompts you submit.

## Updates

Open **Settings → System** and check for updates. Enable beta versions to receive previews. **What’s new** shows changes since your installed version. On Windows, **Update and restart** checks the download against the release checksum. On Linux, follow the link to download the matching package.

Silqo’s own version series starts at `1.0.0-beta.8`. Preview 15 combines stages 12–15. Numbering now follows published Preview tags. Failed runs and test builds consume no version numbers. A stable `1.0.0` will take precedence over every `1.0.0-beta.N`. Links to earlier downloads remain available.

## Build

Install stable Rust. Windows builds require the Visual Studio C++ build tools. On Ubuntu or Debian, install `libwebkit2gtk-4.1-dev libgtk-3-dev libsoup-3.0-dev pkg-config build-essential`.

```sh
git clone https://github.com/Vanilla-SilQ-HD/Axiom.git
cd Axiom
cargo test --locked
cargo build --release --locked
```

[Release](https://github.com/Vanilla-SilQ-HD/Axiom/actions/workflows/release.yml) is a manual workflow. Publishing a preview requires the `main` branch and a successful build on all targets.

Silqo retains the [MIT license](LICENSE) and original Axiom attribution. The [filter lists](assets/adblock) and [adblock engine](https://github.com/brave/adblock-rust) have separate licenses, detailed in the [Russian README](README.md#лицензия).
