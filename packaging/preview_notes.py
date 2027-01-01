"""Build the in-app and GitHub notes from the same first-published changes."""

import re
import subprocess
import sys
from pathlib import Path


TAG = re.compile(r"preview-(\d+\.\d+\.\d+)-([1-9]\d{0,4})-([a-f0-9]{7})")
INTERNAL = re.compile(
    r"^(?:AUR|CI|README|docs|tests?|build|chore|Тесты?|Релизы?|Статистика|Merge)(?:$|[\s:,(])"
    r"|^(?:Axiom|Silqo) \d+\.\d+\.\d+\b|clippy", re.IGNORECASE
)


def git(*args):
    return subprocess.check_output(["git", *args], encoding="utf-8")


def previews(head, number):
    """Only earlier Preview tags pointing at the advertised commit on this branch."""
    tags = git("tag", "--merged", head, "--list", "preview-*")
    for tag in tags.splitlines():
        match = TAG.fullmatch(tag)
        if not match or int(match[2]) >= number:
            continue
        sha = git("rev-parse", f"refs/tags/{tag}^{{commit}}").strip()
        if sha.startswith(match[3]):
            yield int(match[2]), match[1], sha


def next_number(head):
    """Preview 35 combines stages 31–35. Failed and test runs consume no numbers."""
    published = max(previews(head, 100000), default=(0, "", ""))
    number = published[0] + (published[2] != head)
    if number > 65535:
        raise ValueError("Preview does not fit in Windows VERSIONINFO")
    # A rebuild of an existing tag keeps the number advertised to its users.
    return number if published[2] == head else max(35, number)


def entries(message):
    """Optional Silqo-RU / Silqo-EN lines override a technical subject."""
    lines = [" ".join(line.split()) for line in message.splitlines()]
    if not lines or not lines[0]:
        return
    ru = [s.removeprefix("Silqo-RU: ") for s in lines[1:] if s.startswith("Silqo-RU: ")]
    en = [s.removeprefix("Silqo-EN: ") for s in lines[1:] if s.startswith("Silqo-EN: ")]
    if not ru and INTERNAL.search(lines[0]):
        return
    for i, text in enumerate(ru or [lines[0]]):
        yield text, en[i] if i < len(en) else text


def changes(previous, head):
    # A fork's first build must not turn upstream's entire history into release notes.
    revision = [f"{previous}..{head}"] if previous else ["-1", head]
    log = git("log", "--no-merges", "-z", "--format=%B", *revision)
    return list(dict.fromkeys(item for msg in log.split("\0") for item in entries(msg)))


def markdown(text):
    # Do not expand arbitrary HTML, links, mentions or issue references on GitHub.
    text = text.replace("&", "&amp;").replace("<", "&lt;").replace(">", "&gt;")
    text = text.replace("@", "&#64;").replace("#", "&#35;")
    return re.sub(r"([\\*_\x60\[\]~])", r"\\\1", text)


def render(version, number, head):
    history = sorted(previews(head, number), reverse=True)
    records = [f"{version}-beta.{number}"]
    builds = [(number, version, head), *history]
    for i, (run, base, sha) in enumerate(builds):
        if base != version:
            break
        previous = builds[i + 1][2] if i + 1 < len(builds) else None
        items = changes(previous, sha)
        if not items:
            items = [("Сборка без видимых изменений.", "No user-facing changes in this build.")]
        if i == 0:
            current = items
        for ru, en in items:
            records.append(f"{run}\t{ru}")
            if en != ru:
                records.append(f"en\t{en}")

    body = []
    for index, title in enumerate(("Что нового", "What’s new")):
        body.extend([f"### {title}", ""])
        body.extend(f"- {markdown(pair[index])}" for pair in current)
        body.append("")
    return "\n".join(records) + "\n", "\n".join(body)


if __name__ == "__main__":
    if len(sys.argv) == 3 and sys.argv[1] == "--next":
        print(next_number(sys.argv[2]))
        sys.exit(0)
    notes, body = render(sys.argv[1], int(sys.argv[2]), sys.argv[3])
    Path("NOTES.txt").write_text(notes, encoding="utf-8")
    Path("../changes.md").write_text(body, encoding="utf-8")
