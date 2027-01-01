"""Static Pages build. Only explicitly listed public files enter the artifact."""
from __future__ import annotations

import argparse
import html
import json
from pathlib import Path
import re
import shutil
from string import Template

from content import COPY

HERE = Path(__file__).resolve().parent
PROJECT = "https://github.com/Vanilla-SilQ-HD/Silqo"
WEBSITE = "https://vanilla-silq-hd.github.io/Silqo/"
SCREENS = ("home", "profiles", "sync", "tasks", "archive")
FILES = {
    "setup": "Silqo-setup-windows-x64.exe",
    "portable": "Silqo-windows-x64.exe",
    "zip": "Silqo-windows-x64.zip",
    "deb": "silqo_amd64.deb",
    "arch": "silqo-x86_64.pkg.tar.zst",
    "linux": "silqo-linux-x86_64.tar.gz",
    "server": "silqo-sync-server.zip",
    "sums": "SHA256SUMS.txt",
    "notes": "NOTES.txt",
    "licence": "LICENSE.txt",
}
TAG = re.compile(r"preview-([0-9]+\.[0-9]+\.[0-9]+)-([1-9][0-9]{0,4})-([a-f0-9]{7})")


def select_release(items):
    """Keep the live site on the last complete release if publication is in progress."""
    ready = []
    for item in items:
        match = TAG.fullmatch(item["tag_name"])
        if not match or item["draft"] or not item["prerelease"]:
            continue
        assets = {a["name"]: a for a in item["assets"]
                  if a["state"] == "uploaded" and a["size"] > 0}
        if set(FILES.values()).issubset(assets):
            ready.append((int(match[2]), match, assets))
    if not ready:
        raise ValueError("No complete public Silqo Preview with an installer")
    return max(ready, key=lambda x: x[0])


def render(items, out, expected=None):
    number, match, assets = select_release(items)
    tag = match[0]
    if expected and tag != expected:
        raise ValueError("The published tag differs from the verified release")
    out.mkdir(parents=True, exist_ok=True)
    (out / "en").mkdir(exist_ok=True)
    common = dict(
        project=PROJECT, website=WEBSITE, tag=tag, preview=str(number),
        version=f"{match[1]}-beta.{number}",
        release=f"{PROJECT}/releases/tag/{tag}",
        repo=f"{PROJECT}/tree/{tag}",
        blob=f"{PROJECT}/blob/{tag}",
    )
    for key, name in FILES.items():
        # Never copy arbitrary URLs or text from a release description into the site.
        common[key] = f"{PROJECT}/releases/download/{tag}/{name}"
        common[key + "_size"] = f'{assets[name]["size"] / 2**20:.1f}'
    template = Template((HERE / "index.html").read_text(encoding="utf-8"))
    for lang, words in COPY.items():
        ru = lang == "ru"
        destination = out if ru else out / "en"
        variables = dict(common, lang=lang, base="./" if ru else "../",
                         alt="en" if ru else "ru", alt_path="./en/" if ru else "../",
                         own_path="" if ru else "en/", ru_current=str(ru).lower(),
                         en_current=str(not ru).lower())
        variables.update({k: html.escape(v, quote=True) for k, v in words.items()})
        markup = template.substitute(variables)
        (destination / "index.html").write_text(markup, encoding="utf-8")
        for stem in SCREENS:
            image = HERE / "screens" / f"{lang}-{stem}.png"
            shutil.copyfile(image, out / image.name)
    for name in ("style.css", "tour.js", "portal.svg"):
        shutil.copyfile(HERE / name, out / name)
    shutil.copyfile(HERE.parents[1] / "assets" / "logo.svg", out / "logo.svg")
    print(f"Silqo {tag} · {len(FILES)} verified release assets · {WEBSITE}")


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("releases", type=Path)
    parser.add_argument("out", type=Path)
    parser.add_argument("--expected")
    args = parser.parse_args()
    render(json.loads(args.releases.read_text(encoding="utf-8")), args.out, args.expected)
