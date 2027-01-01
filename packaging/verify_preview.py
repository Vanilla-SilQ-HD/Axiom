"""Cross-check a downloaded Preview against release metadata and the SHA-256 manifest."""
import hashlib
import json
from pathlib import Path
import re
import sys
import zipfile

sys.path.insert(0, str(Path(__file__).parent / "site"))
from build import FILES, select_release


def require(condition, message):
    if not condition:
        raise ValueError(message)


def verify(metadata, root, tag):
    number, match, assets = select_release([metadata])
    require(tag == match[0] and number >= 20, "unexpected Preview tag")
    expected = set(FILES.values())
    require(set(assets) == expected, "unexpected release assets")
    require({p.name for p in root.iterdir()} == expected, "unexpected download contents")
    for name in expected:
        p = root / name
        require(not p.is_symlink() and p.is_file(), f"not a regular file: {name}")
        require(p.stat().st_size == assets[name]["size"], f"size mismatch: {name}")

    manifest = {}
    for line in (root / FILES["sums"]).read_text(encoding="utf-8").splitlines():
        checksum, name = line.split("  ", 1)
        require(re.fullmatch("[a-f0-9]{64}", checksum) and name not in manifest,
                "malformed SHA-256 manifest")
        manifest[name] = checksum
    require(set(manifest) == expected - {FILES["sums"]}, "missing SHA-256 entries")
    for name in sorted(expected):
        digest = hashlib.sha256()
        with (root / name).open("rb") as stream:
            for chunk in iter(lambda: stream.read(1024 * 1024), b""):
                digest.update(chunk)
        actual = digest.hexdigest()
        if name in manifest:
            require(actual == manifest[name], f"SHA-256 mismatch: {name}")
        github = assets[name].get("digest")
        if github:
            require(github == "sha256:" + actual, f"GitHub digest mismatch: {name}")
        print(f"{actual}  {name}")

    notes = (root / FILES["notes"]).read_text(encoding="utf-8").splitlines()
    require(notes[0] == f"{match[1]}-beta.{number}", "wrong NOTES version")
    require(any(line.startswith(f"{number}\t") for line in notes), "missing release notes")
    with zipfile.ZipFile(root / FILES["zip"]) as z:
        require(hashlib.sha256(z.read("silqo.exe")).hexdigest() == manifest[FILES["portable"]],
                "different portable and archived EXEs")
    with zipfile.ZipFile(root / FILES["server"]) as z:
        require("silqo_sync.py" in z.namelist() and z.testzip() is None, "invalid server ZIP")


if __name__ == "__main__":
    verify(json.loads(Path(sys.argv[1]).read_text(encoding="utf-8-sig")), Path(sys.argv[2]), sys.argv[3])
