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

1. In a regular window, open **Settings → Data → Silqo Sync → Custom server**. Use `http://127.0.0.1:8787` on the same machine or your HTTPS address on other devices.
2. Open `server-token` locally. Copy its contents into **Server token**. This token authorizes reads and writes of encrypted files. Keep it private and out of the URL.
3. On the first device, select **Generate key**. Store this separate key in a password manager. Enter the same key on your other devices. On restart, you will need it unless you saved the connection. The browser uses it to decrypt your data. The server cannot recover the key.
4. Select **Connect and sync**. To verify the setup, save a note on the first device. Sync that device, then the second one. Check the device count and the note. Optionally repeat every five minutes until you quit Silqo.

Starting with Preview 20, choose categories before connecting. This selection controls sending and receiving on the current device. Other devices keep their own settings. On a personal computer, you can select **Save connection using system encryption**. Reconnect in the sync panel after restarting Silqo. Preview 25 can also reconnect at startup if you explicitly enable it. The server receives a token for each request. The decryption key stays in the browser. Store a separate copy of the key for recovery.

## Upgrading to Sync 2.0

Stop the service, back up your data directory and run the updated `silqo_sync.py` with your existing arguments. Keep the current server token and browser key. Skip `--init` for an existing directory. The server handles `/v1` for the library and `/v2` for the extra categories under **Devices and tabs** in Preview 25. If your server only handles `/v1`, update the script or use a shared folder before enabling these categories.

A separate `<device ID>.sqdev` file stores the enabled categories, which can include links sent to other devices, open pages, portable settings, themes and projects with saved tabs, bookmarks and notes. All devices with the group key and access to the server can read these snapshots. The selected recipient controls where a link appears. Links expire after seven days. Files and backups can persist longer.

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

Enter `https://sync.example.org` in Silqo. The proxy must forward `Authorization`, `Content-Length`, `If-Match` and `If-None-Match`, allow GET and PUT and respond without redirects. Disable caching and logging of authorization headers. If you use a URL prefix, strip it before forwarding the request. Silqo appends `/v1` and `/v2` automatically. Route both paths through the proxy.

## Data and backups

- Silqo exchanges bookmarks, collections, manually saved sessions, notes and reading list entries, including the archive. Deletions do not propagate. The server and shared folder are separate storage locations. Keep independent backups.
- Concurrent edits to a note’s text keep both versions. Duplicate links are skipped. Different sessions with the same name get a suffix.
- Each profile writes one `<device ID>.silqo` file for its library. Silqo encrypts its contents with [AES-256-GCM](https://docs.rs/aes-gcm/0.10.3/aes_gcm/) in the browser. The server sees device IDs, sizes, request times and the access token. Protect storage and backups from replacement and rollback to older files.
- Server limits apply to each version separately, with 16 devices, 32 MiB per file and 64 MiB total. The browser also limits each Sync 2.0 snapshot to 10 MiB. Use one process per vault. On a key, file or limit error, check the settings, back up your data directory and retry.
- To make a backup, stop the server and copy its data directory including `server-token`. Store the sync key separately. To rotate the token, set the service environment variable `SILQO_SYNC_TOKEN` to a random 32–128 character string using ASCII letters, digits, `_` and `-`. It takes priority over the file. Restart the server and update the token in each client.

From the full source tree, run `python3 -B server/silqo-sync/test_sync.py --client` to launch a temporary loopback server and exercise two test profiles through the Rust client.
