from contextlib import redirect_stdout
from hashlib import sha256
from io import StringIO
from pathlib import Path
import tempfile
import unittest
from zipfile import ZipFile

from verify_preview import FILES, verify
from check_candidate import inspect_notes, check_zip


class PublishedFiles(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
        for name in FILES.values():
            (self.root / name).write_bytes(name.encode())
        self.tag = "preview-1.0.0-20-deadbee"
        self.path("notes").write_bytes("1.0.0-beta.20\n20\tПример\nen\tExample\n".encode())
        with ZipFile(self.path("server"), "w") as archive:
            archive.writestr("silqo_sync.py", b"# test")
        self.windows_zip(self.path("portable").read_bytes())

    def path(self, key):
        return self.root / FILES[key]

    def windows_zip(self, payload):
        with ZipFile(self.path("zip"), "w") as archive:
            archive.writestr("silqo.exe", payload)

    def metadata(self):
        def checksum(file):
            return sha256(file.read_bytes()).hexdigest()

        manifest = self.path("sums")
        manifest.write_text("".join(
            f"{checksum(file)}  {file.name}\n" for file in self.root.iterdir() if file != manifest
        ), encoding="utf-8")
        return {
            "prerelease": True, "draft": False, "tag_name": self.tag,
            "assets": [
                {"name": file.name, "size": file.stat().st_size, "state": "uploaded",
                 "digest": "sha256:" + checksum(file)}
                for file in self.root.iterdir()
            ],
        }

    def check(self, item):
        with redirect_stdout(StringIO()):
            verify(item, self.root, self.tag)

    def test_complete_release_and_unexpected_file(self):
        item = self.metadata()
        self.check(item)
        (self.root / "unexpected.txt").write_text("extra", encoding="utf-8")
        with self.assertRaisesRegex(ValueError, "unexpected download contents"):
            self.check(item)

    def test_same_size_corruption(self):
        item = self.metadata()
        self.path("setup").write_bytes(b"x" * self.path("setup").stat().st_size)
        with self.assertRaisesRegex(ValueError, "SHA-256 mismatch"):
            self.check(item)

    def test_independent_github_digest(self):
        item = self.metadata()
        item["assets"][0]["digest"] = "sha256:" + ("0" * 64)
        with self.assertRaisesRegex(ValueError, "GitHub digest mismatch"):
            self.check(item)

    def test_consistent_checksums_but_different_executable(self):
        self.windows_zip(b"different")
        with self.assertRaisesRegex(ValueError, "different portable and archived EXEs"):
            self.check(self.metadata())

    def test_candidate_language_pairs_and_version_boundaries(self):
        bilingual = ["1.0.0-beta.35", "35\tТекст", "en\tText"]
        inspect_notes(bilingual, bilingual[0])
        inspect_notes(["1.0.0", "Changes"], "1.0.0")
        for wrong in ("1.0.0-beta.30", "1.0.0", "1.0.0-beta.0", "1.0.0-beta.65536", "1.0.0-rc"):
            with self.assertRaises(ValueError):
                inspect_notes(bilingual, wrong)
        with self.assertRaisesRegex(ValueError, "missing RU or EN"):
            inspect_notes(bilingual[:-1], bilingual[0])
        with self.assertRaisesRegex(ValueError, "unexpected ZIP"):
            check_zip(self.path("zip"), {"silqo.exe", "LICENSE"})

    def test_stale_notes(self):
        self.path("notes").write_bytes(b"1.0.0-beta.15\n15\tOld\n")
        with self.assertRaisesRegex(ValueError, "wrong NOTES version"):
            self.check(self.metadata())
