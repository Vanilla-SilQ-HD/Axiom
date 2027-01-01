"""Check release selection and checksum agreement offline, without installing anything."""

import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import unittest


ROOT = Path(__file__).resolve().parents[1]
DEB = "silqo_amd64.deb"
ARCH = "silqo-x86_64.pkg.tar.zst"
WINDOWS = "Silqo-windows-x64.exe"
TAG = "preview-1.0.0-30-1234567"
HASH = "abcdef01" * 8


def example(package, digest, duplicate=False):
    def asset(name):
        return dict(name=name, state="uploaded", size=101, digest="sha256:" + "f" * 64)

    files = [asset("NOTES.txt"), asset("SHA256SUMS.txt"), asset(package)]
    files[-1]["digest"] = digest
    if duplicate:
        files.append(asset(package))
    best = dict(tag_name=TAG, prerelease=True, draft=False, assets=files)
    return [dict(best, tag_name=TAG.replace("-30-", "-31-"), draft=True), best,
            dict(best, tag_name=TAG.replace("-30-", "-25-"), assets=files[:2] + [asset(package)])]


class InstallerTest(unittest.TestCase):
    def check_installer(self, package, runner):
        for digest, expected, duplicate, ok in [
            ("sha256:" + HASH, HASH.upper(), False, True),
            ("sha256:" + HASH.upper(), HASH, False, True),
            (None, HASH, False, True),
            ("sha256:" + "a" * 64, HASH, False, False),
            ("sha256:short", HASH, False, False),
            ("sha256:" + HASH, HASH, True, False),
        ]:
            with self.subTest(package=package, digest=digest, duplicate=duplicate):
                result = subprocess.run(
                    runner, cwd=ROOT, capture_output=True, timeout=30,
                    env=dict(os.environ, TEST_SUM=expected, TEST_PACKAGE=package, TEST_CHANNEL="all",
                             TEST_RELEASES=json.dumps(example(package, digest, duplicate)))
                )
                if ok:
                    self.assertEqual(result.returncode, 0, result.stderr)
                    self.assertEqual(result.stdout.strip(), TAG.encode())
                else:
                    self.assertNotEqual(result.returncode, 0)

        candidate = dict(example(package, "sha256:" + HASH)[1], tag_name="preview-1.0.0-35-aa55aa5")
        stable = dict(candidate, tag_name="v1.0.0", prerelease=False)
        future = dict(candidate, tag_name="preview-1.0.1-36-bb66bb6")
        partial = dict(future, assets=future["assets"][:1])
        for releases, mode, choice in [
            ([candidate, partial], "all", candidate),
            ([stable, partial, candidate], "all", stable),
            ([future, stable, candidate], "all", future),
            ([candidate, future, stable], "stable", stable),
            ([candidate, future], "stable", None),
        ]:
            with self.subTest(package=package, mode=mode, choice=choice):
                result = subprocess.run(
                    runner, cwd=ROOT, capture_output=True, timeout=30,
                    env=dict(os.environ, TEST_SUM=HASH, TEST_PACKAGE=package, TEST_CHANNEL=mode,
                             TEST_RELEASES=json.dumps(releases))
                )
                if choice:
                    self.assertEqual(result.returncode, 0, result.stderr)
                    self.assertEqual(result.stdout.strip(), choice["tag_name"].encode())
                else:
                    self.assertNotEqual(result.returncode, 0)

    @unittest.skipUnless(sys.platform == "linux", "the Linux installer needs a POSIX host")
    def test_linux(self):
        source, marker, _ = (ROOT / "install.sh").read_text(encoding="utf-8").partition("\nmain() {")
        self.assertTrue(marker)
        cmd = source + """
selected=$(printf '%s' "$TEST_RELEASES" | select_tag "$TEST_PACKAGE" "${TEST_CHANNEL}")
tag=${selected%%|*}
[ -n "$tag" ]
confirm_checksum "${selected#*|}" "$TEST_SUM"
printf '%s' "$tag"
"""
        for package in (DEB, ARCH):
            self.check_installer(package, ["sh", "-c", cmd])

    @unittest.skipUnless(shutil.which("pwsh"), "requires PowerShell")
    def test_windows(self):
        source, marker, _ = (ROOT / "install.ps1").read_text(encoding="utf-8-sig").partition(
            "\n$release = Get-SilqoRelease"
        )
        self.assertTrue(marker)
        cmd = source + """
function Invoke-RestMethod { ConvertFrom-Json -InputObject $env:TEST_RELEASES }
$Stable = $env:TEST_CHANNEL -eq 'stable'
$item = Get-SilqoRelease
Confirm-SilqoChecksum $item.Payload[0].digest $env:TEST_SUM
Write-Output $item.Tag
"""
        self.check_installer(WINDOWS, ["pwsh", "-NoProfile", "-NonInteractive", "-Command", cmd])


if __name__ == "__main__":
    unittest.main()
