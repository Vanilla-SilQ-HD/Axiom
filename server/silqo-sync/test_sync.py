"""Run with python -B server/silqo-sync/test_sync.py [--client]."""
from concurrent.futures import ThreadPoolExecutor
from http.client import HTTPConnection
import json
import os
from pathlib import Path
import secrets
import subprocess
import sys
import tempfile
import threading
import unittest
from unittest.mock import patch

import silqo_sync as sync

CLIENT = "--client" in sys.argv
if CLIENT:
    sys.argv.remove("--client")


class ServerTest(unittest.TestCase):
    def setUp(self):
        token = secrets.token_urlsafe(32)
        self.token = token
        self.auth = {"Authorization": f"Bearer {token}"}
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
        with patch.dict(os.environ, {"SILQO_SYNC_TOKEN": token}):
            self.server = sync.create_server(self.root, 0)
        self.addCleanup(self.server.server_close)
        thread = threading.Thread(target=self.server.serve_forever, kwargs={"poll_interval": 0.02})
        thread.start()
        self.addCleanup(thread.join)
        self.addCleanup(self.server.shutdown)
        self.url = "/v1/" + "a" * 32
        self.data = sync.MAGIC + secrets.token_bytes(80)

    def call(self, method="GET", path="/v1", data=None, headers=None):
        client = HTTPConnection("127.0.0.1", self.server.server_port, timeout=5)
        try:
            client.request(method, path, data, {**self.auth, **(headers or {})})
            response = client.getresponse()
            return response.status, response.read(), response.getheader("ETag")
        finally:
            client.close()

    def test_auth_and_paths(self):
        for path in ("/v1", self.url):
            self.assertEqual(self.call(path=path, headers={"Authorization": "Bearer bogus"})[0], 401)
        self.assertEqual(self.call("PUT", self.url, self.data, {"Authorization": ""})[0], 401)
        self.assertEqual(json.loads(self.call()[1]), {"devices": [], "version": 1})
        for path in ("/v1/../server-token", "/v1/secret", "/v1/%2e%2e", self.url + "?token=bad"):
            self.assertEqual(self.call(path=path)[0], 404)
        self.assertEqual(self.call("DELETE", self.url)[0], 501)

    def test_size_and_type_checks(self):
        self.assertEqual(self.call("PUT", self.url, b"{}")[0], 400)
        headers = {"Content-Length": str(sync.MAX_FILE + 1)}
        self.assertEqual(self.call("PUT", self.url, b"", headers)[0], 413)
        self.assertEqual(self.call("PUT", self.url, self.data)[0], 412)
        self.assertEqual(self.call(path=self.url)[0], 404)

    def test_preconditions_and_concurrent_writers(self):
        new = {"If-None-Match": "*"}
        self.assertEqual(self.call("PUT", self.url, self.data, new)[0], 204)
        self.assertEqual(self.call("PUT", self.url, self.data, new)[0], 412)
        status, body, tag = self.call(path=self.url)
        self.assertEqual((status, body, tag), (200, self.data, sync.etag(self.data)))
        self.assertEqual(self.call(path=self.url, headers={"If-None-Match": tag})[0], 304)
        with ThreadPoolExecutor(2) as pool:
            writes = [pool.submit(self.call, "PUT", self.url, self.data + v, {"If-Match": tag})
                      for v in (b"one", b"two")]
            self.assertEqual(sorted(job.result()[0] for job in writes), [204, 412])
        self.assertEqual(json.loads(self.call()[1])["devices"], ["a" * 32])
        self.assertNotEqual(self.call(path=self.url)[2], tag)

    def test_separate_device_channel_preserves_old_clients(self):
        new = {"If-None-Match": "*"}
        url = self.url.replace("/v1/", "/v2/")
        self.assertEqual(self.call("PUT", url, self.data, new)[0], 204)
        self.assertEqual(self.call("PUT", url, self.data, new)[0], 412)
        self.assertEqual(json.loads(self.call()[1]), {"devices": [], "version": 1})
        self.assertEqual(self.call(path=self.url)[0], 404)
        self.assertEqual(self.call(path="/v2", headers={"Authorization": ""})[0], 401)
        self.assertEqual(json.loads(self.call(path="/v2")[1]), {"devices": ["a" * 32], "version": 2})
        self.assertEqual(self.call("PUT", self.url, self.data + b"book", new)[0], 204)
        self.assertEqual(self.call(path=self.url)[1], self.data + b"book")
        self.assertEqual(self.call(path=url)[1], self.data)
        self.assertEqual(self.call(path=url, headers={"If-None-Match": sync.etag(self.data)})[0], 304)

    def test_reading_channel_is_independent(self):
        path = self.url.replace("/v1/", "/v3/")
        self.assertEqual(self.call(path="/v3", headers={"Authorization": ""})[0], 401)
        self.assertEqual(self.call("PUT", path, self.data, {"If-None-Match": "*"})[0], 204)
        self.assertEqual(self.call("PUT", path, self.data, {"If-None-Match": "*"})[0], 412)
        self.assertEqual(json.loads(self.call(path="/v3")[1]), {"devices": ["a" * 32], "version": 3})
        self.assertEqual(self.call(path=path)[1], self.data)
        self.assertEqual(self.call(path=path, headers={"If-None-Match": sync.etag(self.data)})[0], 304)
        for channel in ("/v1", "/v2"):
            self.assertEqual(json.loads(self.call(path=channel)[1])["devices"], [])

    def test_workspace_channel_is_independent(self):
        path = self.url.replace("/v1/", "/v4/")
        self.assertEqual(self.call(path="/v4", headers={"Authorization": ""})[0], 401)
        self.assertEqual(self.call("PUT", path, self.data, {"If-None-Match": "*"})[0], 204)
        self.assertEqual(self.call("PUT", path, self.data, {"If-None-Match": "*"})[0], 412)
        self.assertEqual(json.loads(self.call(path="/v4")[1]), {"devices": ["a" * 32], "version": 4})
        self.assertEqual(self.call(path=path)[1], self.data)
        self.assertEqual(self.call(path=path, headers={"If-None-Match": sync.etag(self.data)})[0], 304)
        for channel in ("/v1", "/v2", "/v3"):
            self.assertEqual(json.loads(self.call(path=channel)[1])["devices"], [])

    def test_desks_channel_is_independent(self):
        path = self.url.replace("/v1/", "/v5/")
        self.assertEqual(self.call(path="/v5", headers={"Authorization": ""})[0], 401)
        self.assertEqual(self.call("PUT", path, self.data, {"If-None-Match": "*"})[0], 204)
        self.assertEqual(self.call("PUT", path, self.data, {"If-None-Match": "*"})[0], 412)
        self.assertEqual(json.loads(self.call(path="/v5")[1]), {"devices": ["a" * 32], "version": 5})
        self.assertEqual(self.call(path=path)[1], self.data)
        self.assertEqual(self.call(path=path, headers={"If-None-Match": sync.etag(self.data)})[0], 304)
        for channel in ("/v1", "/v2", "/v3", "/v4"):
            self.assertEqual(json.loads(self.call(path=channel)[1])["devices"], [])

    def test_init_preserves_token(self):
        path = sync.init(self.root)
        original = path.read_bytes()
        with self.assertRaises(FileExistsError):
            sync.init(self.root)
        self.assertEqual(path.read_bytes(), original)
        self.assertRegex(original.decode().strip(), sync.TOKEN)

    @unittest.skipUnless(CLIENT, "add --client to run Rust + curl")
    def test_real_client(self):
        env = dict(os.environ, SILQO_LOOPBACK_TEST_PORT=str(self.server.server_port),
                   SILQO_LOOPBACK_TEST_TOKEN=self.token)
        result = subprocess.run(
            ["cargo", "test", "--locked", "--bin", "silqo",
             "storage::sync::tests::loopback_server_roundtrip", "--", "--ignored", "--exact"],
            cwd=Path(__file__).resolve().parents[2], env=env, check=True, stdout=subprocess.PIPE,
            text=True, encoding="utf-8", errors="replace")
        self.assertIn("1 passed", result.stdout)
        files = list(self.root.glob("*.silqo"))
        self.assertEqual(len(files), 2)
        extra = list(self.root.glob("*.sqdev"))
        self.assertEqual(len(extra), 2)
        reading = list(self.root.glob("*.sqread"))
        self.assertEqual(len(reading), 2)
        work = list(self.root.glob("*.sqwork"))
        self.assertEqual(len(work), 2)
        tasks = list(self.root.glob("*.sqdesk"))
        self.assertEqual(len(tasks), 2)
        for file in files + extra + reading + work + tasks:
            payload = file.read_bytes()
            self.assertTrue(payload.startswith(sync.MAGIC))
            for forbidden in (b"https://", b"Sample text", b"Only in v3", b"Only in v4", b"Comment V4", b"Task source V5", self.token.encode(), b"private-"):
                self.assertNotIn(forbidden, payload)


if __name__ == "__main__":
    unittest.main(verbosity=2)
