<p align="center">
  <img src="assets/logo.svg" width="84" height="84" alt="Silqo logo">
</p>

<h1 align="center">Silqo</h1>
<p align="center">A Rust browser for Windows and Linux with English and Russian controls</p>
<p align="center">
  <a href="https://vanilla-silq-hd.github.io/Silqo/en/downloads/"><strong>Download Silqo</strong></a> ·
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

Choose the newest [Silqo preview](https://vanilla-silq-hd.github.io/Silqo/en/downloads/) for your system. Checksums are in `SHA256SUMS.txt` on the same release page.

| Platform | Download |
| --- | --- |
| Windows 10 or 11 x64 with WebView2 | `Silqo-setup-windows-x64.exe`, `Silqo-windows-x64.exe` or `Silqo-windows-x64.zip` |
| Ubuntu 22.04+, Debian 12+ or Kali x64 | `silqo_amd64.deb` |
| Arch Linux x86_64 | `silqo-x86_64.pkg.tar.zst` |
| Other x86_64 Linux systems with WebKitGTK 4.1 | `silqo-linux-x86_64.tar.gz` |

On Windows, close Silqo and run `Silqo-setup-windows-x64.exe`. Choose English or Russian and select whether to create a desktop shortcut. The wizard installs Silqo for your account under `%LOCALAPPDATA%\Programs\Silqo` and adds a Start menu entry. Profiles stay in a separate folder. You can also launch the standalone EXE or open `silqo.exe` from the extracted ZIP. Both Windows executables are currently unsigned. On Linux, launch `silqo-browser`.

Choose **English** on the welcome screen or open **Настройки → Внешний вид → Язык интерфейса**. Try opening a link beside a page, saving a quote and checking off a task in the welcome tour. Replay it in **Settings → System → Try Silqo**. System dialogs, extensions and responses from websites and web engines can use other languages.

Search **Settings → Shortcuts** by key or action. Depending on the enabled features, you can reassign or disable up to nine commands, swap conflicting shortcuts and undo a change. The examples below use the default keys.

## What's new in Preview 50

On Windows, Silqo can reuse a restored page’s WebView2 profile to check for extensions, saving a background process. When a website changes its title, Silqo updates the label and keeps your place in the tab menu. A minimized tab library refreshes titles when you return. Private tab activity no longer triggers extra saves of your regular session. The player checks its space between tabs when the layout changes.

Close a window immediately after typing in a note and Silqo waits for the save to finish. If it fails, your draft stays open. Check profile access and free disk space, then select **Save**. If the note changed in another window or on another device, select **Save a copy**.

If Silqo cannot read the session file, it pauses tab saves to protect the original. Copy any addresses you want to keep from the current window, restore access to your profile folder and restart Silqo.

<a id="preview-45-and-feature-presets"></a>

## Feature presets

Open **Settings → Features**. Each profile saves its own selection. All presets are free. Updating from Preview 45 keeps your selection.

| Preset | Included features |
| --- | --- |
| **Lite** | Tabs, bookmarks, reading list, notes, profiles, passwords, ad blocking, extensions and resource controls. New profiles start here. |
| **Standard** | Lite plus the AI assistant, Silqo Sync and advanced tab tools including the library. Connections require separate setup. |
| **Pro** | Standard plus projects and planner, the tab map and page tools. Profiles created before Preview 45 start in Pro when first upgraded to a version with presets. |

You can also turn modules on and off individually. Close every window for this profile, then open it again. All windows use the previous selection until you restart the profile. Disabled modules keep their data. Their reminders, page checks or background sync resume once you enable them and restart. If a saved Sync connection needs a disabled feature, enable it or adjust which categories to share.

<p align="center">
  <img src="packaging/site/screens/en-modes.png" width="840" alt="Lite, Standard and Pro presets with individual switches for the profile">
</p>

Use **Settings → Memory** to set a sleep timer, a limit for background tabs and site exceptions. New profiles use energy saver on battery power. When available memory runs low, Silqo temporarily caps active limits at two background tabs and a minute of inactivity. At critical levels the caps drop to one tab and 30 seconds. Your settings take effect again when memory recovers. Automatic sleep skips visible panes, playing media and detected form edits. Add important editors to the exception list, as some sites draw their own input fields.

Press **Shift+Esc** to compare resource use. Task Manager starts with 80 rows. Search covers the entire list. Use the button below the table to show more. Polling pauses while the window is minimized.

## Try Preview 40 in five steps

For all five steps, choose **Pro** and restart the profile.

1. **Find a page.** Type `@tabs light` in the address bar. Try `@bookmarks`, `@history`, `@notes`, `@tasks`, `@projects` and `@quotes` too. Queries starting with `@` stay in the profile. If there are no matches, Silqo tries the other English or Russian keyboard layout. Type `>today` to run a command. Enter switches to a matching open URL. Press Alt+Enter to open a separate copy of the URL.
2. **Save a branch.** Open **Ctrl+Shift+P → Tabs → Tab map**. Drag the background, change the zoom, collapse a branch or group its tabs. Choose a project and a name, then select **Save**. To put the branch aside, select **Library → Save and close**, review the list and confirm. Reopen it from **Branches in library**. A branch holds up to 500 pages. Save any edits on the pages first.
3. **Collect sources.** Choose **Save to project** in a tab menu. Leave a link, quote or screenshot from the editor in your **Inbox** or attach it to a task. Under **Today → Duplicates**, bundle items with the same full URL. You can unbundle them later. **Show passage** looks for the original quote on the page. A changed passage may no longer match.
4. **Organise downloads.** In **Ctrl+J → Queue and folders**, choose between 1 and 8 slots. The default is 3. The first enabled rule matching the file host, project or category picks the folder. Set duplicate warnings, assign a completed download to a project and filter by project. Paused downloads hold their slot. Other downloads can go ahead while a possible duplicate awaits your decision. Quitting cancels pending requests.
5. **Resume a task.** On a task card, select **Save tabs and panes**. Choose pages from the current workspace, including all the panes of a layout. In **Today**, select **Resume** to open a copy in its own window. Check deadlines, the project timeline and the last 100 notifications. Use [task page sharing](#silqo-sync) to continue on a second computer.

To set up a search, find **Address shortcuts** in settings. Save `gh` with the template `https://github.com/search?q=%s` and type `gh silqo`. Confirm to send your query to that site. In the new tab toolbar editor, adjust the size of tabs, buttons and menus from 85% to 125%.

The queue controls when the engine starts saving each file. A response and some data may arrive while a request waits. Folder rules, waiting and duplicate checks work on Windows and WebKitGTK 2.40 or later. Older WebKitGTK versions save directly to the usual folder. Private downloads have separate history and use no regular project or folder rules.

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

The library is available in regular windows of the current profile. Sessions and collections save HTTP and HTTPS pages with no username or password in the address. A named session can hold up to 500 tabs across 32 windows. At startup Silqo can restore up to 2,048 tabs from the previous session. The map shows links between open tabs. Older tabs with no recorded parent start their own branches.

## Restore tabs and back up your data

In **Tab library** (`Ctrl+Shift+A`), use the following controls.

- **Closed** lets you search up to 25 tabs and 10 windows closed during the current run. Each entry shows when it was closed.
- In **Snapshots → Customize**, opt in to snapshots every 5, 15, 30 or 60 minutes and on exit. Choose a retention period from 1 to 30 days. The local archive holds at most 240 snapshots or 16 MiB.
- Select the eye next to a session or open a snapshot or closed window. Choose individual tabs, groups, workspaces or windows. **Skip open tabs** omits pages already open in regular windows of this profile.
- **Update session** saves the current window or all regular windows. One session per profile can update every five minutes and on exit. Rolling back to the previous version turns automatic updates off.

Open **Settings → Data** in a regular window.

- **Trash** lets you recover bookmarks, collections, individual links, sessions, notes and reading list entries. Archive a note or article first to move it to Trash. Trash holds up to 500 items or 24 MiB per profile.
- **Encrypted backup** lets you choose bookmarks, collections, sessions, notes, reading list entries, pinned sites, basic settings and optional history. Preview 30 adds separate options for projects with versions and rules, offline articles and annotations with tags and reading positions. Preview 35 includes tasks and checklists with projects. Preview 40 also includes saved branches, task pages, activity, links and quotes, including Inbox items. Screenshots, download files, folder rules and notifications stay on the device. Select the last two to move both text and highlights. Settings include saved themes, toolbar order, shortcuts and saver modes. Your wallpaper file and custom CSS stay on this device. Use a separate passphrase of at least 12 characters. Keep it safe. Silqo cannot recover it for you. Review counts and choose what to restore. The archive excludes passwords, cookies, access keys and private windows.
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
- Select two to four pages, then click **Tile**. Drag the dividers to resize panes. In **Panes**, drag a card onto another or select any two cards to switch them. Rotate the layout or expand one page and return to the grid. **My layouts** stores up to 16 presets with pane counts and sizes, without page addresses.
- Alt-click a link to open it in a neighboring pane. If your desktop intercepts the shortcut, choose **Next link beside this page** in the command palette and follow a regular web link within 30 seconds. The previous page stays in a separate tab.
- Open **Ctrl+Shift+P → Tabs** to rename a tab, restore the page title or snooze a link. Choose a local time. You can also close the tab after saving the link. Look for reminders in a regular Silqo window or on the next launch. Links do not preserve unsaved form data.

[See a four-page layout and other screens](https://vanilla-silq-hd.github.io/Silqo/en/#tour)

## Commands and projects

Press `Ctrl+Shift+P` or select **Search and commands**. Look up a tab, bookmark, history entry, note, reading list entry or project. Use the filters or start with `>` to show only commands. Use the arrow keys to select a result, Enter to open it and Esc to close the palette. Private windows offer commands and actions on the current tabs. Snoozing is disabled there. If another action uses that shortcut, the toolbar button still opens the palette.

1. Choose **Projects → New project** in the palette. Pick a name, color and icon. A project has its own workspace. Use containers if you also need separate sign-ins.
2. Move the current tab into your project or select **Go to project**. You can add project notes and bookmarks.
3. Switch projects from the toolbar. New projects automatically save tabs, groups and layouts. For existing or imported projects, enable autosave in **Startup and saving**. Set a local home page there for the empty project and `Ctrl+T`. **Save tabs** takes a manual snapshot. **Open saved tabs** opens the saved pages in a separate window. If two windows show the same project, the active one takes priority. Enable workspaces in **Settings → Layout**.
4. Under **Rules**, assign a domain to a group, a project or both. You can include subdomains. The most specific rule wins. Pinned tabs, split views, manual groups and private windows are excluded. Use **Apply to open tabs** for existing pages.

In **Version history**, choose a snapshot and confirm the restore. Silqo keeps the current version in history and pauses autosave. Your open tabs stay in place. Choose **Open saved tabs** to see the restored set. Silqo keeps up to 12 versions per project and 120 per profile, subject to a combined size limit. Archive a project in **Startup and saving** to suspend autosave, routing rules and sharing for it. You can bring it back from the archive.

Open **Projects** with `Ctrl+Shift+G`. Start with a blank project or a **Work**, **Study** or **Personal** template. On the **Board**, drag a card to another column or change its status in the editor. Each task can have a description, link, checklist, due date and reminder.

The **Calendar** (`Ctrl+Shift+O`) shows due dates in local time for all active projects or a single project. Reminders appear while the regular profile is open. Snooze one for 15 minutes if you need more time.

Choose **Export Markdown** in a project to save its notes, tasks, sources and quotes that match its page addresses. For a broader export, open **Materials** (`Ctrl+Shift+M`). Choose a new `.md` filename. Check the addresses and comments before sharing the document.

You can also turn on grouping by site, tab previews and mouse gestures in Rules. Drag on an empty part of a page with the middle button, or with Alt and the left button. Go left or right to navigate back or forward, up or down for the top or bottom of the page.

## Page tools

On a web page, open **Ctrl+Shift+P → Tools**. **Reader mode** offers font sizes and paper colors. **Save offline** keeps a local text copy. Long articles may be shortened. Open a copy from Tools without contacting the site.

In **Versions and changes**, save a page again after it changes. Select two versions of the same URL to compare paragraphs. Saving identical text twice in a row keeps a single version. Versions and offline articles share a limit of 256 copies and 12 MiB.

Choose **Watch this page** to check for text changes at intervals of 1, 5, 15 or 60 minutes. Silqo compares text already loaded in an open, awake tab at that exact URL. Refresh manually if the site does not update itself. Monitor up to 64 addresses and pause them individually or all at once.

Select text outside a form and choose **Ctrl+Shift+P → Materials → From selection**. In the reader, click **Quote**. Pick a colour and add a comment and up to 16 tags. You can also tag notes, bookmarks and articles in **Materials**. Highlights appear in the text view when the passage matches. Silqo leaves the original website unchanged.

Use the command palette to search tags, quotes and the full text of offline articles. You can search articles in **Tools** too. After you scroll, Silqo remembers the paragraph and your position within it. Enable **Resume reading** on the home page to return to a saved copy.

**Screenshot** saves the visible page as a PNG. **Full page screenshot** and **Capture and edit** open the editor. Add arrows, blur areas, crop and undo edits. Use the opaque **Cover** tool for private details. The editor supports up to 24 megapixels, 16,384 pixels per side and a PNG up to 24 MiB. Full page capture includes the loaded document. **Page QR code** encodes the full URL locally. Check the link for personal information before showing it to others. Pin up to 12 websites to the floating sidebar, drag it along the edge of the window or collapse it.

## Silqo Sync

Open **Settings → Data → Silqo Sync**. Sync is off by default.

1. Choose a shared folder managed by a tool such as Syncthing or OneDrive, or set up [your own server](server/silqo-sync/README.en.md). Folder sync creates a `Silqo Sync` subfolder. You can also select that subfolder directly.
2. On the first device, generate a sync key and save it somewhere safe. Use the same storage and key on the other devices. Choose the categories you want to send and receive.
3. Select **Connect and sync**. Review the devices listed in the panel. Sync the device you edited first, then the other device. Optional automatic sync runs every five minutes, or every ten minutes in energy saver or when all regular windows are minimized.
4. On your personal computer, choose **Save connection using system encryption**. Linux requires Secret Service and `secret-tool`. If you also select **Connect when Silqo starts**, Silqo will sync when your regular profile opens. Five-minute sync is a separate choice.

**Sync 5.0** works with shared folders and a [self-hosted server](server/silqo-sync/README.en.md#upgrading-to-sync-50). To share task pages, use Preview 40 or later on both computers and a server with `/v5` support. Keep the existing data directory and token when updating the server. Leave task pages off until it is ready. Library sync continues over `/v1`, devices and projects over `/v2`, articles over `/v3`, and windows, quotes, tags and boards over `/v4`.

- Under **Devices and tabs**, name this computer, enable projects and uncheck sharing all projects to choose individual ones. An empty selection makes this device receive projects only. Archived projects are excluded. Projects include tabs, groups, layout, notes and bookmarks. Routing rules, version history, autosave and the home page stay local.
- Turn on **Continue reading across devices** to share text and position for up to eight recent saved articles with reading progress in selected projects or outside projects. After syncing, choose **Ctrl+Shift+P → Devices → Review → Continue project**. A new project with saved tabs opens in a new window with its layout and most recent available article. When the projects already match, Silqo can open the same tabs at your newer reading position without importing a second copy of the project. Find individual articles under **Sharing**.
- For an existing project, choose **Compare contents** and select individual tabs, links and notes to merge. Silqo keeps your layout, retains both versions of edited notes and pauses autosave. Replacing a project keeps a local copy.
- Opt in separately to quotes, their comments, tags or boards. To share boards, enable projects and choose which ones to send. Accept the project on the other computer first. In **Devices → Sharing**, compare changes, then apply the rows you choose. This includes task positions. Incoming tags are added to existing tags.
- Allow window sharing on both computers. In **Devices**, choose **Send this window** on the recipient’s card, review the list and confirm. Sync on the other computer to open the window. Groups, pins and pane layouts travel with the tabs. Project bindings stay on the original device. Up to eight pending windows are available for seven days.
- **Devices → History** shows 50 events and up to five local restore points. Silqo checks for newer edits to affected sections before restoring and stops automatic sync. Open pages and data on other computers stay in place.
- Enable sending and receiving on both devices. Select a recipient in **Devices** for a single link, or select up to 32 tabs and choose **Send to device**. They appear on the next sync and expire after seven days. Sharing the list of up to 100 open tabs is optional and covers regular tabs outside projects and in selected projects.
- To resume a task on another device, enable projects, boards and **Saved tabs, panes and links attached to tasks** on both. On the first computer, choose outgoing projects and save the tabs in a task. Sync the sender first and the recipient second. Accept the project and task. In **Devices → Sharing → Resume tasks**, review the pages and apply selected rows. Each set replaces that task’s saved pages and adds links to your collection. Quotes require separate permission. Select **Resume** when you want to open the pages. Screenshots, file contents, passwords and cookies stay on the device.
- Pair only trusted devices. All devices with the key and storage access can read the snapshots. The selected recipient controls where a link or window appears. **Withdraw shared device data** replaces the enabled device, reading, workspace and task page snapshots with empty ones and disconnects. The library and previous copies on other devices or in backups stay available.
- **Disconnect** ends the session and stops automatic reconnection. **Forget connection** clears the saved details. Library deletions do not propagate. Passwords, cookies, API keys, private tabs and browsing history are excluded. See [privacy details](PRIVACY.md#silqo-privacy-policy-english).

## Safe mode and recovery

Open safe mode from the palette, or run `silqo.exe --safe-mode` on Windows or `silqo-browser --safe-mode` on Linux. Silqo may start this way after two interruptions in quick succession. A temporary profile uses your language without your extensions or sync connection. **Return to regular profile** reopens the original session. Changes in safe mode do not carry over.

Starting with Preview 50, the Windows updater checks for unsaved notes in open windows and saves the session before restarting. If it stops, save your edits, check profile access and retry the update.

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

Silqo’s version series starts at `1.0.0-beta.8`. Preview 15 combines stages 12–15, Preview 20 covers stages 16–20, Preview 25 covers 21–25, Preview 30 covers 26–30, Preview 35 covers 31–35, Preview 40 covers 36–40, Preview 45 covers 41–45 and Preview 50 covers 46–50. See the [release history](https://vanilla-silq-hd.github.io/Silqo/en/#changes) or [report a Silqo issue](https://github.com/Vanilla-SilQ-HD/Silqo/issues/new/choose). Numbering follows published Preview tags. Failed builds before publication and test builds consume no version numbers. A stable `1.0.0` will take precedence over every `1.0.0-beta.N`. See the [1.0 release checklist](packaging/STABLE.md).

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
