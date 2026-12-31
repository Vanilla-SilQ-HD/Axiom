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

Select the profile icon next to Settings, then **New profile**. In a narrow window, look under **More**. Enter a name and choose **Create and open**. The new window uses your interface language and lets you start fresh or import data on the welcome screen.

Each profile has its own tabs, bookmarks, history, settings, passwords and site logins. You can keep several profiles open at once. Select a profile to return to its window or use the pencil to rename the current profile. The menu is hidden in Incognito.

<p align="center">
  <img src="assets/screenshots/silqo-profiles-en.png" width="840" alt="Switch between the default, work and travel profiles">
</p>

Launching Silqo normally or following links from other apps opens the default profile even after you rename it. Its folder stays in place. To back up profiles, close Silqo and copy the entire data folder including `profiles.json` and `profiles`. Close other profiles before updating Silqo on Windows.

## Everyday use

- Organize tabs into workspaces and groups, view two pages side by side or put inactive tabs to sleep.
- Customize the appearance and built-in ad blocker in `silqo://settings`.
- Open history with `Ctrl+H`, downloads with `Ctrl+J` and the task manager with `Shift+Esc`.
- Press `Ctrl+K` for the assistant. Under **Settings → Search and AI**, choose a compatible provider, such as OpenAI or a local Ollama server. Your provider receives the prompts you submit.

## Updates

Open **Settings → System** and check for updates. Enable beta versions to receive previews. **What’s new** shows changes since your installed version. On Windows, **Update and restart** checks the download against the release checksum. On Linux, follow the link to download the matching package.

Silqo’s own version series starts at `1.0.0-beta.8`. A stable `1.0.0` will take precedence over every `1.0.0-beta.N`. Links to earlier downloads remain available.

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
