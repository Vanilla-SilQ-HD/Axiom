<p align="center">
  <img src="assets/logo.svg" width="84" height="84" alt="Silqo logo">
</p>

<h1 align="center">Silqo</h1>
<p align="center">A Rust browser for Windows and Linux with English and Russian controls</p>
<p align="center">
  <a href="https://github.com/Vanilla-SilQ-HD/Silqo/releases"><strong>Download Silqo</strong></a> ·
  <a href="https://vanilla-silq-hd.github.io/Silqo/en/">Website</a> ·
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

Choose the newest [Silqo preview](https://github.com/Vanilla-SilQ-HD/Silqo/releases) for your system. Checksums are in `SHA256SUMS.txt` on the same release page.

| Platform | Download |
| --- | --- |
| Windows 10 or 11 x64 with WebView2 | `Silqo-setup-windows-x64.exe`, `Silqo-windows-x64.exe` or `Silqo-windows-x64.zip` |
| Ubuntu 22.04+, Debian 12+ or Kali x64 | `silqo_amd64.deb` |
| Arch Linux x86_64 | `silqo-x86_64.pkg.tar.zst` |
| Other x86_64 Linux systems with WebKitGTK 4.1 | `silqo-linux-x86_64.tar.gz` |

On Windows, close Silqo and run `Silqo-setup-windows-x64.exe`. Choose English or Russian and select whether to create a desktop shortcut. The wizard installs Silqo for your account under `%LOCALAPPDATA%\Programs\Silqo` and adds a Start menu entry. Profiles stay in a separate folder. You can also launch the standalone EXE or open `silqo.exe` from the extracted ZIP. Both Windows executables are currently unsigned. On Linux, launch `silqo-browser`.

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

Open **Settings → Data** in a regular window.

- **Trash** lets you recover bookmarks, collections, individual links, sessions, notes and reading list entries. Archive a note or article first to move it to Trash. Trash holds up to 500 items or 24 MiB per profile.
- **Encrypted backup** lets you choose bookmarks, collections, sessions, notes, reading list entries, pinned sites, basic settings and optional history. Preview 30 adds separate options for projects with versions and rules, offline articles and annotations with tags and reading positions. Select the last two to move both text and highlights. Settings include saved themes, toolbar order, shortcuts and saver modes. Your wallpaper file and custom CSS stay on this device. Use a separate passphrase of at least 12 characters. Keep it safe. Silqo cannot recover it for you. Review counts and choose what to restore. The archive excludes passwords, cookies, access keys and private windows.
- **Backup** still exports bookmarks, collections, sessions and supported preferences as unencrypted JSON. Keep the file private. It contains full page addresses.
- **Diagnostics** shows the version, update channel, memory and crash status. Review the report before sharing a copy.

## Vertical tabs and sidebar

- `Ctrl+Shift+Y` toggles vertical tabs. In **Settings → Layout**, choose the side, tab height and workspace search. Drag the divider of a pinned sidebar or select it with Tab and press ← or →. Double-click to reset the width.
- `Ctrl+Shift+E` opens bookmarks, notes and your reading list. Notes save automatically. You can link the current page. Right-click a tab and choose **Read later** to store an article. Archived items can be restored.
- On a web page, press `Ctrl+Shift+F` to enter or exit focus mode. Choose a timer at the bottom of the sidebar. Silqo restores your layout when the timer ends.

<p align="center">
  <img src="assets/screenshots/silqo-desk-en.png" width="1000" alt="Silqo with vertical tab groups on the left, favorite sessions in the center and notes in the right sidebar">
</p>

## Home and tabs

Click the pencil on a new tab. Turn on widgets and drag them into place under **Home**. Use **Toolbar** to rearrange buttons or choose compact mode. **Themes** offers eight colour schemes. Click **Apply**. Use **Reset section** to go back to the defaults for one section.

- Ctrl-click individual tabs or Shift-click to select a range. Click the selection count to move tabs to another space, group them, send them to another device or put background tabs to sleep. Visible, busy and protected tabs stay awake. Esc clears the selection.
- Select two to four pages, then click **Tile**. Drag the vertical divider to adjust the column widths. Select the whole layout to move it to another space.
- Open **Ctrl+Shift+P → Tabs** to rename a tab, restore the page title or snooze a link. Choose a local time. You can also close the tab after saving the link. Look for reminders in a regular Silqo window or on the next launch. Links do not preserve unsaved form data.

[See a four-page layout and other screens](https://vanilla-silq-hd.github.io/Silqo/en/#tour)

## Commands and projects

Press `Ctrl+Shift+P` or select **Search and commands**. Look up a tab, bookmark, history entry, note, reading list entry or project. Use the filters or start with `>` to show only commands. Use the arrow keys to select a result, Enter to open it and Esc to close the palette. Private windows offer commands and actions on the current tabs. Snoozing is disabled there. If another action uses that shortcut, the toolbar button still opens the palette.

1. Choose **Projects → New project** in the palette. Pick a name, color and icon. A project has its own workspace. Use containers if you also need separate sign-ins.
2. Move the current tab into your project or select **Go to project**. You can add project notes and bookmarks.
3. Switch projects from the toolbar. New projects automatically save tabs, groups and layouts. For existing or imported projects, enable autosave in **Startup and saving**. Set a local home page there for the empty project and `Ctrl+T`. **Save tabs** takes a manual snapshot. **Open saved tabs** opens the saved pages in a separate window. If two windows show the same project, the active one takes priority. Enable workspaces in **Settings → Layout**.
4. Under **Rules**, assign a domain to a group, a project or both. You can include subdomains. The most specific rule wins. Pinned tabs, split views, manual groups and private windows are excluded. Use **Apply to open tabs** for existing pages.

In **Version history**, choose a snapshot and confirm the restore. Silqo keeps the current version in history and pauses autosave. Your open tabs stay in place. Choose **Open saved tabs** to see the restored set. Silqo keeps up to 12 versions per project and 120 per profile, subject to a combined size limit. Archive a project in **Startup and saving** to suspend autosave, routing rules and sharing for it. You can bring it back from the archive.

You can also turn on grouping by site, tab previews and mouse gestures in Rules. Drag on an empty part of a page with the middle button, or with Alt and the left button. Go left or right to navigate back or forward, up or down for the top or bottom of the page.

## Page tools

On a web page, open **Ctrl+Shift+P → Tools**. **Reader mode** offers font sizes and paper colors. **Save offline** keeps a local text copy. Long articles may be shortened. Open a copy from Tools without contacting the site.

Select text outside a form and choose **Ctrl+Shift+P → Materials → From selection**. In the reader, click **Quote**. Pick a colour and add a comment and up to 16 tags. You can also tag notes, bookmarks and articles in **Materials**. Highlights appear in the text view when the passage matches. Silqo leaves the original website unchanged.

Use the command palette to search tags, quotes and the full text of offline articles. You can search articles in **Tools** too. After you scroll, Silqo remembers the paragraph and your position within it. Enable **Resume reading** on the home page to return to a saved copy.

**Screenshot** saves the visible page as a PNG. **Page QR code** encodes the full URL locally. Check the link for personal information before showing it to others. Pin up to 12 websites to the floating sidebar, drag it along the edge of the window or collapse it.

## Silqo Sync

Open **Settings → Data → Silqo Sync**. Sync is off by default.

1. Choose a shared folder managed by a tool such as Syncthing or OneDrive, or set up [your own server](server/silqo-sync/README.en.md). Folder sync creates a `Silqo Sync` subfolder. You can also select that subfolder directly.
2. On the first device, generate a sync key and save it somewhere safe. Use the same storage and key on the other devices. Choose the categories you want to send and receive.
3. Select **Connect and sync**. Review the devices listed in the panel. Sync the device you edited first, then the other device. You can repeat the exchange automatically every five minutes.
4. On your personal computer, choose **Save connection using system encryption**. Linux requires Secret Service and `secret-tool`. If you also select **Connect when Silqo starts**, Silqo will sync when your regular profile opens. Five-minute sync is a separate choice.

**Sync 3.0.** Sharing articles requires Preview 30 or later on both devices. If you host your own server, [upgrade it with the existing data directory and token](server/silqo-sync/README.en.md#upgrading-to-sync-30). The library still uses `/v1`, and devices and projects use `/v2`. Leave articles off until the server supports `/v3`.

- Under **Devices and tabs**, name this computer, enable projects and uncheck sharing all projects to choose individual ones. An empty selection makes this device receive projects only. Archived projects are excluded. Projects include tabs, groups, layout, notes and bookmarks. Routing rules, version history, autosave and the home page stay local.
- Turn on **Continue reading across devices** to share text and position for up to eight recent saved articles with reading progress in selected projects or outside projects. After syncing, choose **Ctrl+Shift+P → Devices → Review → Continue project**. A new project with saved tabs opens in a new window with its layout and most recent available article. When the projects already match, Silqo can open the same tabs at your newer reading position without importing a second copy of the project. Find individual articles under **Sharing**.
- For existing projects, choose **Compare contents**. Merging keeps your layout, appends new links, keeps both versions of edited notes and pauses autosave. Replacing a project keeps a local copy. Review themes and settings before applying them. **History** shows the last 50 events. **Undo latest change** restores affected sections to their state before the last change from sync if you have not edited those sections since. Automatic sync stops. Open tabs and other computers stay as they are.
- Enable sending and receiving on both devices. Select a recipient in **Devices** for a single link, or select up to 32 tabs and choose **Send to device**. They appear on the next sync and expire after seven days. Sharing the list of up to 100 open tabs is optional and covers regular tabs outside projects and in selected projects.
- Pair only trusted devices. All devices with the key and storage access can read the snapshots. The selected recipient controls where a link appears. **Withdraw shared device data** replaces the enabled device and reading snapshots with empty ones and disconnects. The library and previous copies on other devices or in backups stay available.
- **Disconnect** ends the session and stops automatic reconnection. **Forget connection** clears the saved details. Library deletions do not propagate. Passwords, cookies, API keys, private tabs, quotes, comments, tags and browsing history are excluded. See [privacy details](PRIVACY.md#silqo-privacy-policy-english).

## Safe mode and recovery

Open safe mode from the palette, or run `silqo.exe --safe-mode` on Windows or `silqo-browser --safe-mode` on Linux. Silqo may start this way after two interruptions in quick succession. A temporary profile uses your language without your extensions or sync connection. **Return to regular profile** reopens the original session. Changes in safe mode do not carry over.

Starting with Preview 25, the Windows updater also checks the GitHub asset digest when available. If an updated build crashes before the interface is ready within 90 seconds, Silqo can restore the verified previous executable. A normal exit, a hang or a file changed by another program will not trigger this rollback.

## Everyday use

- Organize tabs into workspaces and groups, view two to four pages at once or put inactive tabs to sleep.
- Save up to 12 themes, position the wallpaper, rearrange the toolbar and choose shortcuts for five commands. Display a world clock, tab counts, notes and the reading list on your home page.
- Choose **Open in a container** from the tab menu for a separate, persistent profile with its own window, sign-ins and browsing history.
- Under **Security**, review site permissions, enable additional third-party tracker blocking and view seven days of blocking counts. You can clear selected Silqo records on exit. Downloaded files, cookies and engine data remain on disk.
- Open history with `Ctrl+H`, downloads with `Ctrl+J` and the task manager with `Shift+Esc`. Search for a tab, keep its site awake or compare average and peak usage over 1, 5 or 15 minutes. Under **Memory**, enable the memory saver or use the energy saver on battery power. These modes keep sleep exceptions and stricter limits. They leave the system power plan unchanged.
- Press `Ctrl+K` for the assistant. Under **Settings → Search and AI**, choose a compatible provider, such as OpenAI or a local Ollama server. Your provider receives the prompts you submit.

**Linux media.** The tab volume slider controls HTML audio and video. Use the tab mute button or `Ctrl+M` to mute Web Audio as well. On Ubuntu 22.04 with WebKitGTK 2.50.4, supported players expand inside the tab. Use F11 to fill the screen. Embedded frames and custom player controls may behave differently.

## Updates

The optional `install.ps1` and `install.sh` scripts verify the download against the release checksum and compare it with the GitHub asset digest when available. Run with `-CheckOnly` or `--check` respectively to display the chosen release without installing it.

In **Settings → System**, choose **Stable** for stable releases only or **Preview** to include previews. Until a stable release is available, Silqo shows that the Stable channel is empty. Switching channels keeps your installed version until a newer one is available. **What’s new** shows changes since your installed version. On Windows, **Update and restart** checks the download against the release checksum. On Linux, follow the link to download the matching package.

Silqo’s version series starts at `1.0.0-beta.8`. Preview 15 combines stages 12–15, Preview 20 covers stages 16–20, Preview 25 covers 21–25 and Preview 30 combines 26–30. See the [release history](https://vanilla-silq-hd.github.io/Silqo/en/#changes) or [report a Silqo issue](https://github.com/Vanilla-SilQ-HD/Silqo/issues/new/choose). Numbering follows published Preview tags. Failed builds before publication and test builds consume no version numbers. A stable `1.0.0` will take precedence over every `1.0.0-beta.N`.

## Build

Install stable Rust. Windows builds require the Visual Studio C++ build tools. On Ubuntu or Debian, install `libwebkit2gtk-4.1-dev libgtk-3-dev libsoup-3.0-dev pkg-config build-essential`.

```sh
git clone https://github.com/Vanilla-SilQ-HD/Silqo.git
cd Axiom
cargo test --locked
cargo build --release --locked
```

[Release](https://github.com/Vanilla-SilQ-HD/Silqo/actions/workflows/release.yml) is a manual workflow. Publishing a preview requires the `main` branch and a successful build on all targets.

Silqo retains the [MIT license](LICENSE) and original Axiom attribution. The [filter lists](assets/adblock) and [adblock engine](https://github.com/brave/adblock-rust) have separate licenses, detailed in the [Russian README](README.md#лицензия).
