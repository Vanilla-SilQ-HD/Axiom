"""Оценка отдельных изменений Axiom в локальной копии без изменения индекса и файлов."""
import argparse
import re
import subprocess


def git(*args):
    return subprocess.check_output(["git", *args], encoding="utf-8").strip()


def candidates():
    """Патчи, эквивалентные уже перенесённым, Git пропустит."""
    return git("log", "--reverse", "--no-merges", "--cherry-pick", "--right-only",
               "--format=%H %s", "HEAD...refs/remotes/upstream/main")


def resolve(short):
    if not re.fullmatch(r"[a-fA-F0-9]{7,40}", short):
        raise ValueError("Укажите SHA коммита из списка")
    matches = [line.split()[0] for line in candidates().splitlines()
               if line.startswith(short.lower())]
    if len(matches) != 1:
        raise ValueError("Нужен один ещё не перенесённый коммит из upstream/main")
    return matches[0]


def check(commit):
    if git("diff", "--cached", "--name-only", "HEAD"):
        raise ValueError("Для точной проверки нужен индекс без подготовленных изменений")
    parent = commit + "^"
    print(git("diff", "--stat", parent, commit))
    paths = git("diff", "--name-only", "--no-renames", parent, commit).splitlines()
    for prefix, concern in [
        (("src/storage/", "src/settings/", "src/launch.rs"), "профили и перенос данных"),
        (("src/update", "packaging/", ".github/", "install.", "build.rs"), "источник и подписи сборок"),
        (("ui/", "src/ui/"), "переводы, сочетания клавиш и оформление Silqo"),
        (("src/net/", "src/reports/", "server/"), "сетевые запросы и PRIVACY.md"),
    ]:
        if any(path.startswith(prefix) for path in paths):
            print("Проверить — " + concern)
    patch = subprocess.check_output(
        ["git", "diff", "--no-ext-diff", "--no-textconv", "--binary", parent, commit])
    return subprocess.run(["git", "apply", "--cached", "--check", "-"], input=patch).returncode


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--check", metavar="SHA", help="проверить один патч на текущем HEAD")
    args = parser.parse_args()
    try:
        if args.check:
            return check(resolve(args.check))
        print(candidates() or "Нет новых патчей в локальной копии upstream/main.")
        return 0
    except (ValueError, subprocess.CalledProcessError) as err:
        parser.error(str(err))


if __name__ == "__main__":
    raise SystemExit(main())
