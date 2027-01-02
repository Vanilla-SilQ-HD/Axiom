"""Read-only checks on a candidate directory before any GitHub publication.

Use the same archive layout and version rules for Preview and stable builds.
No extraction, execution of downloaded binaries, network access or tag creation.
"""
from __future__ import annotations

import argparse
import hashlib
from pathlib import Path, PurePosixPath
import re
import tarfile
import zipfile

from verify_preview import FILES, require

DOCS = {"README.md", "README.en.md", "LICENSE", "PRIVACY.md"}
SERVER = {"silqo_sync.py", "README.md", "README.en.md", "LICENSE.txt"}
VERSION = re.compile(r"(0|[1-9]\d*)\.(0|[1-9]\d*)\.(0|[1-9]\d*)(?:-beta\.([1-9]\d*))?", re.ASCII)


def checksum(path):
    digest = hashlib.sha256()
    with path.open("rb") as stream:
        for chunk in iter(lambda: stream.read(1024 * 1024), b""):
            digest.update(chunk)
    return digest.hexdigest()


def inspect_notes(notes, version):
    match = VERSION.fullmatch(version)
    require(match and all(int(part) <= 65535 for part in match.groups() if part), "invalid version")
    require(notes and notes[0] == version, "candidate version mismatch")
    if build := match[4]:
        current = [i for i, line in enumerate(notes) if line.startswith(build + "\t")]
        require(current and current[0] == 1, "missing current release notes")
        for index in current:
            require(notes[index].split("\t", 1)[1].strip() and index + 1 < len(notes)
                    and notes[index + 1].startswith("en\t") and notes[index + 1][3:].strip(),
                    "missing RU or EN release note")


def check_zip(path, names):
    with zipfile.ZipFile(path) as archive:
        require(len(archive.namelist()) == len(names) and set(archive.namelist()) == names,
                f"unexpected ZIP contents: {path.name}")
        require(all(0 < item.file_size <= 512 << 20 for item in archive.infolist()),
                "empty or oversized ZIP file")
        return {key: archive.read(key) for key in names}


def windows_x64(data):
    # Check the browser itself. The NSIS bootstrap can legitimately be x86.
    require(len(data) >= 64 and data[:2] == b"MZ", "missing Windows executable header")
    pe = int.from_bytes(data[60:64], "little")
    require(64 <= pe <= len(data) - 26 and data[pe:pe + 6] == b"PE\0\0\x64\x86"
            and data[pe + 24:pe + 26] == b"\x0b\x02", "expected x64 Windows browser")


def linux_x64(header):
    require(header[:7] == b"\x7fELF\x02\x01\x01" and header[18:20] == b"\x3e\0",
            "expected x86-64 Linux browser")


def icon_size(header, size):
    require(header[:8] == b"\x89PNG\r\n\x1a\n" and header[12:16] == b"IHDR"
            and header[16:24] == size.to_bytes(4, "big") * 2, f"invalid {size}px Linux icon")


def check(directory, version):
    expected = set(FILES.values())
    require({p.name for p in directory.iterdir()} == expected, "incomplete candidate directory")
    for p in directory.iterdir():
        require(p.is_file() and not p.is_symlink() and p.stat().st_size > 0, "missing file")
    manifest = (directory / FILES["sums"]).read_text(encoding="utf-8").splitlines()
    sums = {f"{checksum(directory / name)}  {name}" for name in expected - {FILES["sums"]}}
    require(set(manifest) == sums and len(manifest) == len(sums), "invalid checksums")
    inspect_notes((directory / FILES["notes"]).read_text(encoding="utf-8").splitlines(), version)
    win = check_zip(directory / FILES["zip"], DOCS | {"silqo.exe"})
    require(win["silqo.exe"] == (directory / FILES["portable"]).read_bytes(), "portable EXE differs")
    windows_x64(win["silqo.exe"])
    server = check_zip(directory / FILES["server"], SERVER)
    require(server["LICENSE.txt"] == (directory / FILES["licence"]).read_bytes(), "server licence")
    require(win["LICENSE"].replace(b"\r\n", b"\n")
            == server["LICENSE.txt"].replace(b"\r\n", b"\n"), "Windows licence")
    files = set()
    sizes = {PurePosixPath(f"silqo/icons/silqo-{s}.png"): s for s in (16, 24, 32, 48, 64, 128, 256, 512)}
    with tarfile.open(directory / FILES["linux"], "r:gz") as archive:
        for member in archive:
            path = PurePosixPath(member.name)
            require(path.parts and path.parts[0] == "silqo" and ".." not in path.parts,
                    "invalid archive path")
            if member.isdir():
                continue
            require(member.isfile() and path not in files and 0 < member.size <= 512 << 20,
                    "invalid Linux file")
            files.add(path)
            if path == PurePosixPath("silqo/silqo-browser"):
                require(member.mode & 0o111, "Linux browser is not executable")
                linux_x64(archive.extractfile(member).read(20))
            if path in sizes:
                icon_size(archive.extractfile(member).read(24), sizes[path])
            if path.parent == PurePosixPath("silqo") and path.name in DOCS:
                require(archive.extractfile(member).read().replace(b"\r\n", b"\n")
                        == win[path.name].replace(b"\r\n", b"\n"), "Windows and Linux documents differ")
    require(sizes.keys() <= files, "incomplete Linux icon set")
    required = DOCS | {"silqo-browser", "silqo-browser.desktop", "icons/silqo-browser.svg"}
    require(all(PurePosixPath("silqo", name) in files for name in required), "incomplete Linux archive")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("directory", type=Path)
    parser.add_argument("version", help="e.g. 1.0.0-beta.45 or 1.0.0")
    args = parser.parse_args()
    check(args.directory, args.version)
    print(f"Silqo {args.version} · candidate files checked")
