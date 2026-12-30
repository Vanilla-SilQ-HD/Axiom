#!/bin/sh
# Установка Silqo из Releases форка. --check только показывает выпуск.
# Весь скрипт должен загрузиться до вызова main, в том числе при curl | sh.
set -eu

die() { printf 'Ошибка: %s\n' "$*" >&2; exit 1; }
fetch() {
    curl -q --proto '=https' --proto-redir '=https' -fsSL --connect-timeout 15 "$@"
}

# GitHub не включает Preview в releases/latest. Сравнение как в src/update.rs:
# базовая версия, затем номер сборки. Выбираем только отдельные пакеты Silqo.
select_tag() {
    python3 -I -c '
import json, re, sys
package, channel = sys.argv[1:]
number = r"(0|[1-9][0-9]{0,8})"
version = r"\.".join([number] * 3)
best = None
for release in json.load(sys.stdin):
    if release.get("draft") is not False:
        continue
    files = {f.get("name") for f in release.get("assets", [])
             if f.get("state") == "uploaded" and f.get("size", 0) > 0}
    if not {package, "SHA256SUMS.txt"} <= files:
        continue
    tag = release.get("tag_name", "")
    if release.get("prerelease") is True:
        if channel == "stable" or "NOTES.txt" not in files:
            continue
        match = re.fullmatch("preview-" + version + "-([1-9][0-9]{0,4})-[0-9a-fA-F]{7}", tag)
        if not match or int(match[4]) > 65535:
            continue
        key = tuple(map(int, match.groups()))
    elif release.get("prerelease") is False:
        match = re.fullmatch("v" + version, tag)
        if not match:
            continue
        key = tuple(map(int, match.groups())) + (65536 if int(match[1]) else 0,)
    else:
        continue
    if best is None or key > best[0]:
        best = key, tag
if best:
    print(best[1])
' "$1" "$2"
}

main() {
    repo=Vanilla-SilQ-HD/Axiom
    releases="https://github.com/$repo/releases"
    channel=all
    check=no
    for arg in "$@"; do
        case "$arg" in
            --check) check=yes ;;
            --stable) channel=stable ;;
            --beta|--preview) channel=all ;;
            *) die "неизвестный параметр $arg. Поддерживаются --check, --stable и --preview." ;;
        esac
    done

    [ "$(uname -s)" = Linux ] && [ "$(uname -m)" = x86_64 ] || die "нужен Linux x86_64"
    if command -v pacman >/dev/null 2>&1; then
        package=silqo-x86_64.pkg.tar.zst
    elif command -v apt-get >/dev/null 2>&1; then
        package=silqo_amd64.deb
    else
        die "не найден apt-get или pacman. Архив silqo-linux-x86_64.tar.gz доступен в $releases"
    fi
    for tool in curl python3 sha256sum; do
        command -v "$tool" >/dev/null 2>&1 || die "нужен $tool. Пакеты также доступны в $releases"
    done

    items=$(fetch --max-time 45 "https://api.github.com/repos/$repo/releases?per_page=20") \
        || die "не удалось получить список выпусков с GitHub"
    tag=$(printf '%s' "$items" | select_tag "$package" "$channel") \
        || die "не удалось прочитать список выпусков Silqo"
    [ -n "$tag" ] || die "нет подходящей сборки Silqo. Проверьте выпуски $releases"
    base="$releases/download/$tag"
    printf 'Silqo %s\n%s/%s\n' "$tag" "$base" "$package"
    [ "$check" = no ] || return 0

    sudo_cmd=""
    if [ "$(id -u)" -ne 0 ]; then
        command -v sudo >/dev/null 2>&1 || die "для установки нужен sudo"
        sudo_cmd=sudo
    fi

    tmp=$(mktemp -d)
    trap 'rm -f -- "$tmp/$package" "$tmp/SHA256SUMS.txt"; rmdir -- "$tmp"' EXIT
    trap 'exit 1' INT TERM
    fetch --max-time 60 -o "$tmp/SHA256SUMS.txt" "$base/SHA256SUMS.txt"
    sum=$(awk -v file="$package" 'NF == 2 && ($2 == file || $2 == "*" file) {print $1}' "$tmp/SHA256SUMS.txt")
    case "$sum" in *[!0-9a-fA-F]*) die "неверная или повторная запись SHA-256 для $package" ;; esac
    [ "${#sum}" -eq 64 ] || die "нет контрольной суммы для $package"
    fetch -o "$tmp/$package" "$base/$package"
    (cd "$tmp" && printf '%s  %s\n' "$sum" "$package" | sha256sum -c --status -) \
        || die "контрольная сумма Silqo не совпала. Установка остановлена."

    # Не добавляем репозитории и ключи. Для зависимостей используем настройки системы.
    chmod 755 "$tmp"
    chmod 644 "$tmp/$package"
    if (exec </dev/tty) 2>/dev/null; then tty=/dev/tty; else tty=/dev/null; fi
    case "$package" in
        *.deb) $sudo_cmd apt-get --no-remove install "$tmp/$package" <"$tty" ;;
        *.pkg.tar.zst) $sudo_cmd pacman -U --needed "$tmp/$package" <"$tty" ;;
    esac
    printf 'Silqo установлен. Команда запуска — silqo-browser. Обновления доступны в %s\n' "$releases"
}

main "$@"
