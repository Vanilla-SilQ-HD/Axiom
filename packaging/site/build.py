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
SCREENS = ("home", "profiles", "sync", "tasks", "archive", "projects", "reader", "search", "devices",
           "grid", "themes", "review", "widgets", "board", "calendar", "compare", "photo",
           "today", "map", "inbox", "queue", "modes", "memory")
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


def release_notes(body, lang):
    """Read only the bullet list written by preview_notes.py, with no HTML or Markdown."""
    heading = "### Что нового" if lang == "ru" else "### What’s new"
    lines = (body or "").splitlines()
    if heading not in lines:
        return []
    result = []
    for line in lines[lines.index(heading) + 1:]:
        if not result and not line.strip():
            continue
        if not line.startswith("- ") or len(result) == 30:
            break
        text = re.sub(r"\\([\\*_\x60\[\]~])", r"\1", line[2:].strip())
        if text:
            result.append(html.escape(html.unescape(text[:900])))
    return result


def changelog(items, current, lang, label):
    entries = {}
    for item in items:
        tag = item.get("tag_name", "")
        match = TAG.fullmatch(tag)
        if not match or item["draft"] or not item["prerelease"]:
            continue
        number = int(match[2])
        if not 8 <= number <= current or not any(
            a["name"] == FILES["notes"] and a["state"] == "uploaded" and a["size"] > 0
            for a in item["assets"]
        ):
            continue
        notes = release_notes(item.get("body"), lang)
        if not notes:
            continue
        bullets = "".join(f"<li>{note}</li>" for note in notes)
        expanded = " open" if number == current else ""
        entries[number] = (
            f'<details{expanded}><summary>Preview {number}</summary>'
            f'<ul>{bullets}</ul><a href="{PROJECT}/releases/tag/{tag}">{html.escape(label)} ↗</a></details>'
        )
    return "\n".join(entries[n] for n in sorted(entries, reverse=True)[:6])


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
        # Resolve download URLs from the known repository, tag and asset names.
        common[key] = f"{PROJECT}/releases/download/{tag}/{name}"
        common[key + "_size"] = f'{assets[name]["size"] / 2**20:.1f}'
    page = (HERE / "index.html").read_text(encoding="utf-8")
    template = Template(page)
    packages = Template((HERE / "packages.html").read_text(encoding="utf-8"))
    downloads = Template(page[:page.index("  <main")] +
                         (HERE / "downloads.html").read_text(encoding="utf-8") +
                         page[page.index("  <footer"):])
    hashes = []
    for name in FILES.values():
        value = assets[name].get("digest") or ""
        if re.fullmatch("sha256:[a-f0-9]{64}", value):
            hashes.append(f"<dt>{name}</dt><dd><code>{value[7:]}</code></dd>")
    for lang, words in COPY.items():
        ru = lang == "ru"
        destination = out if ru else out / "en"
        variables = dict(common, lang=lang, base="./" if ru else "../",
                         alt="en" if ru else "ru", alt_path="./en/" if ru else "../",
                         own_path="" if ru else "en/", ru_current=str(ru).lower(),
                         en_current=str(not ru).lower())
        variables.update({k: html.escape(v, quote=True) for k, v in words.items()})
        variables["history"] = changelog(items, number, lang, words["releaseLink"])
        variables["section"] = ""
        variables["packages"] = packages.substitute(variables)
        (destination / "index.html").write_text(template.substitute(variables), encoding="utf-8")
        folder = destination / "downloads"
        folder.mkdir(exist_ok=True)
        variables.update(title=variables["dlTitle"], description=variables["dlDescription"],
                         section="downloads/", base="../" if ru else "../../")
        variables["packages"] = packages.substitute(variables)
        variables["digests"] = (
            f'<details class="digests"><summary>{variables["dlSum"]}</summary>'
            f'<dl>{"".join(hashes)}</dl></details>' if hashes else ""
        )
        (folder / "index.html").write_text(downloads.substitute(variables), encoding="utf-8")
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
