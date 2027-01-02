# Silqo Sync

[Русский](README.md)

Personal storage for Silqo Preview 15 and later. One instance serves a set of devices that share one sync key. Shared folder mode works independently of this server.

## Start the server

Use Python 3.10 or later. Only the standard library is required. Extract `silqo-sync-server.zip` from Releases or open `server/silqo-sync` in the source tree. Run these commands in the script directory as an unprivileged user. Use a private data directory outside your web root, cloud folders and browser profiles.

**PowerShell on Windows**

```powershell
$vault = Join-Path $env:LOCALAPPDATA 'SilqoSync'
py -3 silqo_sync.py --data $vault --init
py -3 silqo_sync.py --data $vault
```

**Linux**

```sh
python3 silqo_sync.py --data "$HOME/.local/share/silqo-sync" --init
python3 silqo_sync.py --data "$HOME/.local/share/silqo-sync"
```

Use `--init` once. It creates `server-token` and refuses to overwrite an existing token. For later starts, run the command without `--init`. The service listens on `127.0.0.1:8787`. To change the port, add an option such as `--port 8788`. Press Ctrl+C to stop.

## Connect a browser

In Preview 45 and later, enable Silqo Sync in **Settings → Features** on each device. If you change the selection, close all windows for this profile and open it again.

1. In a regular window, open **Settings → Data → Silqo Sync → Custom server**. Use `http://127.0.0.1:8787` on the same machine or your HTTPS address on other devices.
2. Open `server-token` locally. Copy its contents into **Server token**. This token authorizes reads and writes of encrypted files. Keep it private and out of the URL.
3. On the first device, select **Generate key**. Store this separate key in a password manager. Enter the same key on your other devices. On restart, you will need it unless you saved the connection. The browser uses it to decrypt your data. The server cannot recover the key.
4. Select **Connect and sync**. To verify the setup, save a note on the first device. Sync that device, then the second one. Check the device count and the note. In Preview 45 and later, optional automatic sync runs every five minutes, or every ten minutes in energy saver or when all regular windows are minimized.

Starting with Preview 20, choose categories before connecting. This selection controls sending and receiving on the current device. Other devices keep their own settings. On a personal computer, you can select **Save connection using system encryption**. Reconnect in the sync panel after restarting Silqo. Preview 25 can also reconnect at startup if you explicitly enable it. The server receives a token for each request. The decryption key stays in the browser. Store a separate copy of the key for recovery.

<a id="upgrading-to-sync-30"></a>

<a id="upgrading-to-sync-40"></a>

## Upgrading to Sync 5.0

Stop the service and back up your data directory including `server-token`. Run the new `silqo_sync.py` with your existing arguments, token and browser key. Skip `--init`. Older clients keep using their own channels. No file conversion is necessary.

| Path | Device file | Contents |
| --- | --- | --- |
| `/v1` | `.silqo` | Library since Preview 15, with category selection since Preview 20. |
| `/v2` | `.sqdev` | Links, open tabs, portable settings, themes and projects with notes, bookmarks and tabs since Preview 25. |
| `/v3` | `.sqread` | Text and position for up to eight recent saved articles with reading progress. Opt in on Preview 30 or later. |
| `/v4` | `.sqwork` | Optional quotes, comments, tags, project boards with tasks and selected windows from Preview 35. |
| `/v5` | `.sqdesk` | Optional task tabs, panes and attached links from Preview 40. Attached quotes require quote sharing. |

To continue a project, enable projects on both devices under **Devices and tabs**. Choose which projects the first device sends. An empty selection makes it receive projects only. To carry over reading progress, enable articles on both devices. Sync the sender first, then the recipient. Choose **Devices → Review → Continue project** on the second computer. This action is available for a new project with saved tabs. For an existing project, compare the changes and find the article under **Sharing**. Comments, quotes and tags are separate options in `/v4`.

To share task pages, enable projects, boards and **Saved tabs, panes and links attached to tasks** on both devices. Save pages to a task on the first device. Sync the two devices in order. Accept the project and task on the second device, then open **Devices → Sharing → Resume tasks**. The sets you accept replace the saved pages of those tasks. Only selecting **Resume** opens their sites. Screenshots and downloaded files stay on the device.

If your server supports only `/v1` and `/v2`, leave articles off until you upgrade. Leave quotes, comments, tags, boards and window sharing off until the server supports `/v4`. Task pages require `/v5`. Then enable the categories you want on both devices. Shared folders only require updating the browsers. For direct sharing, select up to 32 tabs at a time. Every device with the group key and access to the server can read the snapshots. The selected recipient controls where a link or window appears. Links and up to eight pending windows expire after seven days. Files and backups can persist longer.

## Access from other devices

Keep the service on loopback. For access on a private network, put an HTTPS reverse proxy in front of it. Limit client access and request rates. Keep Python’s built-in [HTTP server](https://docs.python.org/3/library/http.server.html) off the public internet. Keep the data directory out of any file server.

Here is a [Caddy](https://caddyserver.com/docs/caddyfile/directives/reverse_proxy) example for the same host. Use your own domain with working [HTTPS](https://caddyserver.com/docs/automatic-https).

```caddyfile
sync.example.org {
    request_body {
        max_size 32MiB
    }
    reverse_proxy 127.0.0.1:8787
}
```

Enter `https://sync.example.org` in Silqo. The proxy must forward `Authorization`, `Content-Length`, `If-Match` and `If-None-Match`, allow GET and PUT and respond without redirects. Disable caching and logging of authorization headers. If you use a URL prefix, strip it before forwarding the request. Silqo appends `/v1`, `/v2`, `/v3`, `/v4` and `/v5` automatically. Route all five paths through the proxy.

## Data and backups

- Silqo exchanges bookmarks, collections, manually saved sessions, notes and reading list entries, including the archive. Deletions do not propagate. The server and shared folder are separate storage locations. Keep independent backups.
- Concurrent edits to a note’s text keep both versions. Duplicate links are skipped. Different sessions with the same name get a suffix.
- Each profile writes one `<device ID>.silqo` file for its library. Silqo encrypts its contents with [AES-256-GCM](https://docs.rs/aes-gcm/0.10.3/aes_gcm/) in the browser. The server sees device IDs, sizes, request times and the access token. Protect storage and backups from replacement and rollback to older files.
- Server limits apply to each version separately, with 16 devices, 32 MiB per file and 64 MiB total. The browser also limits each snapshot for versions 2–5 to 10 MiB. Outgoing task records on `/v5` are limited to 8 MiB in total before encryption. Use one process per vault. On a key, file or limit error, check the settings, back up your data directory and retry.
- To make a backup, stop the server and copy its data directory including `server-token`. Store the sync key separately. To rotate the token, set the service environment variable `SILQO_SYNC_TOKEN` to a random 32–128 character string using ASCII letters, digits, `_` and `-`. It takes priority over the file. Restart the server and update the token in each client.

From the full source tree, run `python3 -B server/silqo-sync/test_sync.py --client` to launch a temporary loopback server and exercise two test profiles through the Rust client.
