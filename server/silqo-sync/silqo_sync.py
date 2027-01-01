#!/usr/bin/env python3
"""Private Silqo Sync v1 + v2 + v3 + v4 + v5 storage. Python 3.10+, standard library only.

One user per instance. Listen on loopback behind an HTTPS reverse proxy.
The pairing key belongs to Silqo. This service only knows a bearer token.
"""
import argparse
import hashlib
import hmac
import json
import os
from pathlib import Path
import re
import secrets
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import tempfile
import threading

MAX_DEVICES = 16
MAX_FILE = 32 << 20
MAX_TOTAL = 64 << 20
MAGIC = b"SILQO1\x00"
DEVICE = re.compile(r"[a-f0-9]{32}")
TOKEN = re.compile(r"[A-Za-z0-9_-]{32,128}")
TOKEN_NAME = "server-token"


def etag(data):
    return '"' + hashlib.sha256(data).hexdigest() + '"'


def read_token(root):
    token = os.environ.get("SILQO_SYNC_TOKEN")
    if token is None:
        path = root / TOKEN_NAME
        if not path.is_file() or path.is_symlink() or path.stat().st_size > 256:
            raise ValueError("Run --init first or set SILQO_SYNC_TOKEN")
        token = path.read_text(encoding="ascii").strip()
    if not TOKEN.fullmatch(token):
        raise ValueError("Invalid server token")
    return token


def init(root):
    root.mkdir(mode=0o700, parents=True, exist_ok=True)
    path = root / TOKEN_NAME
    fd = os.open(path, os.O_CREAT | os.O_EXCL | os.O_WRONLY, 0o600)
    with os.fdopen(fd, "w", encoding="ascii") as f:
        f.write(secrets.token_urlsafe(32) + "\n")
        f.flush()
        os.fsync(f.fileno())
    return path


class Store:
    def __init__(self, root, suffix=".silqo"):
        self.root = root
        self.suffix = suffix
        self.lock = threading.Lock()

    def files(self):
        result = {}
        for file in self.root.glob("*" + self.suffix):
            if not DEVICE.fullmatch(file.stem) or file.is_symlink() or not file.is_file():
                raise ValueError("Invalid snapshot")
            result[file.stem] = file.stat().st_size
            if len(result) > MAX_DEVICES or result[file.stem] > MAX_FILE:
                raise ValueError("Limit exceeded")
        if sum(result.values()) > MAX_TOTAL:
            raise ValueError("Storage full")
        return result

    def get(self, name):
        path = self.root / (name + self.suffix)
        if path.is_symlink():
            raise ValueError("Invalid snapshot")
        if not path.exists():
            return None
        if not path.is_file():
            raise ValueError("Invalid snapshot")
        with path.open("rb") as f:
            data = f.read(MAX_FILE + 1)
        if len(data) > MAX_FILE:
            raise ValueError("Snapshot too large")
        return data

    def put(self, name, data, match, none):
        if not data.startswith(MAGIC) or len(data) < len(MAGIC) + 12 + 16:
            return 400
        if len(data) > MAX_FILE:
            return 413
        with self.lock:
            current = self.get(name)
            if current is None:
                if none != "*" or match is not None:
                    return 412
            elif match != etag(current) or none is not None:
                return 412
            sizes = self.files()
            sizes[name] = len(data)
            if len(sizes) > MAX_DEVICES or sum(sizes.values()) > MAX_TOTAL:
                return 507
            with tempfile.NamedTemporaryFile(dir=self.root, delete=False) as f:
                f.write(data)
                f.flush()
                os.fsync(f.fileno())
            os.replace(f.name, self.root / (name + self.suffix))
            return 204


class Handler(BaseHTTPRequestHandler):
    server_version = "SilqoSync/2"
    sys_version = ""
    timeout = 20

    def log_message(self, fmt, *args):
        # No request URLs or headers in application logs.
        pass

    def reply(self, status, data=b"", mime="application/octet-stream", tag=None):
        self.send_response(status)
        self.send_header("Cache-Control", "no-store")
        self.send_header("X-Content-Type-Options", "nosniff")
        self.send_header("Connection", "close")
        if tag:
            self.send_header("ETag", tag)
        if status != 304 and status != 204:
            self.send_header("Content-Type", mime)
            self.send_header("Content-Length", str(len(data)))
        self.end_headers()
        if data:
            self.wfile.write(data)

    def serve(self):
        auth = self.headers.get_all("Authorization", [])
        if len(auth) != 1 or not hmac.compare_digest(auth[0].encode("latin1"), self.server.auth):
            return self.reply(401)
        if self.headers.get_all("Transfer-Encoding") or self.headers.get_all("Content-Encoding"):
            return self.reply(400)
        version = {"v2": 2, "v3": 3, "v4": 4, "v5": 5}.get(self.path.partition("/")[2].partition("/")[0], 1)
        prefix = f"/v{version}"
        store = {1: self.server.store, 2: self.server.devices, 3: self.server.reading, 4: self.server.workspace,
                 5: self.server.desks}[version]
        if self.command == "GET" and self.path == prefix:
            with store.lock:
                files = sorted(store.files())
            index = json.dumps({"version": version, "devices": files}).encode("ascii")
            return self.reply(200, index, "application/json")
        name = self.path.removeprefix(prefix + "/")
        if self.path == name or not DEVICE.fullmatch(name):
            return self.reply(404)
        if any(len(self.headers.get_all(key, [])) > 1 for key in ("If-None-Match", "If-Match")):
            return self.reply(400)
        none = self.headers.get("If-None-Match")
        if self.command == "GET":
            with store.lock:
                data = store.get(name)
            if data is None:
                return self.reply(404)
            tag = etag(data)
            if none == tag:
                return self.reply(304, tag=tag)
            return self.reply(200, data, tag=tag)
        sizes = self.headers.get_all("Content-Length", [])
        if len(sizes) != 1 or not re.fullmatch(r"[0-9]{1,10}", sizes[0]):
            return self.reply(411)
        size = int(sizes[0])
        if size > MAX_FILE:
            return self.reply(413)
        data = self.rfile.read(size)
        if len(data) != size:
            return self.reply(400)
        status = store.put(name, data, self.headers.get("If-Match"), none)
        self.reply(status)

    def do_GET(self):
        if not self.server.slots.acquire(blocking=False):
            return self.reply(503)
        try:
            self.serve()
        except (BrokenPipeError, ConnectionResetError, TimeoutError):
            self.close_connection = True
        except (OSError, ValueError):
            self.reply(500)
        finally:
            self.server.slots.release()

    do_PUT = do_GET


def create_server(root, port):
    root.mkdir(mode=0o700, parents=True, exist_ok=True)
    token = read_token(root)
    server = ThreadingHTTPServer(("127.0.0.1", port), Handler)
    server.auth = ("Bearer " + token).encode("ascii")
    server.store = Store(root)
    server.devices = Store(root, ".sqdev")
    server.reading = Store(root, ".sqread")
    server.workspace = Store(root, ".sqwork")
    server.desks = Store(root, ".sqdesk")
    server.slots = threading.BoundedSemaphore(4)
    return server


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--data", type=Path, required=True, help="Private data directory")
    parser.add_argument("--port", type=int, default=8787)
    parser.add_argument("--init", action="store_true", help="Create a server token file and exit")
    args = parser.parse_args()
    root = args.data.expanduser().resolve()
    try:
        if args.init:
            print("Server token file:", init(root))
            return
        with create_server(root, args.port) as httpd:
            print(f"Silqo Sync listening on http://127.0.0.1:{httpd.server_port}", flush=True)
            httpd.serve_forever()
    except (OSError, ValueError) as error:
        parser.error(str(error))
    except KeyboardInterrupt:
        pass


if __name__ == "__main__":
    main()
