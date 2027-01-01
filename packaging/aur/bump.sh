#!/bin/sh
# Новая версия пакета silqo-browser-bin для AUR: подставляет версию и SHA-256
# архива silqo-linux-x86_64.tar.gz в PKGBUILD и .SRCINFO, pkgrel снова 1.
#   sh packaging/aur/bump.sh 0.5.0            # сумма из SHA256SUMS.txt релиза v0.5.0
#   sh packaging/aur/bump.sh 1.0.0beta8 <sha256> <sha7>   # проверка Preview в CI
# Работает и в Git Bash на Windows: makepkg не нужен. CI сверяет .SRCINFO
# с `makepkg --printsrcinfo`, так что ошибка здесь не пройдёт незамеченной.
set -eu

die() { printf 'Ошибка: %s\n' "$*" >&2; exit 1; }

[ $# -ge 1 ] && [ $# -le 3 ] || die "нужна версия: sh $0 1.0.0 [sha256 [sha7]]"
ver=$1
pattern='[0-9]+\.[0-9]+\.[0-9]+'
tag="v$ver"
if [ $# -eq 3 ]; then
  pattern="${pattern}beta[1-9][0-9]*"
  printf '%s\n' "$3" | grep -Eqx '[0-9a-f]{7}' || die "некорректный SHA"
  tag="preview-${ver%beta*}-${ver#*beta}-$3"
fi
printf '%s\n' "$ver" | grep -Eqx "$pattern" || die "некорректная версия $ver"

if [ $# -ge 2 ]; then
  sum=$2
else
  sums_url="https://github.com/Vanilla-SilQ-HD/Silqo/releases/download/v$ver/SHA256SUMS.txt"
  sum=$(curl -fsSL "$sums_url" | awk '$2 == "silqo-linux-x86_64.tar.gz" { print $1 }')
  [ -n "$sum" ] || die "нет суммы архива в $sums_url (релиз уже опубликован?)"
fi
printf '%s\n' "$sum" | grep -Eqx '[0-9a-f]{64}' || die "нет SHA-256 архива (получено: '$sum')"

dir=$(dirname "$0")/axiom-browser-bin
old=$(sed -n 's/^pkgver=//p' "$dir/PKGBUILD")
oldsum=$(sed -n "s/^sha256sums=('\([0-9a-f]\{64\}\)')\$/\1/p" "$dir/PKGBUILD")
[ -n "$old" ] && [ -n "$oldsum" ] || die "не нашёл pkgver и sha256sums в $dir/PKGBUILD"
oldre=$(printf '%s' "$old" | sed 's/\./\\./g')

# sed -i пишется по-разному в GNU и BSD, поэтому через временный файл.
edit() {
  file=$1
  shift
  sed "$@" "$file" > "$file.new"
  mv "$file.new" "$file"
}

edit "$dir/PKGBUILD" \
  -e "s/^pkgver=.*/pkgver=$ver/" \
  -e "s/^pkgrel=.*/pkgrel=1/" \
  -e "s/^_tag=.*/_tag=$tag/" \
  -e "s/^sha256sums=.*/sha256sums=('$sum')/"
# В .SRCINFO версия встречается в pkgver, provides и source.
edit "$dir/.SRCINFO" \
  -e "/^[[:space:]]pkgver = /s/$oldre/$ver/" \
  -e "/^[[:space:]]provides = /s/=$oldre\$/=$ver/" \
  -e "/^[[:space:]]source = /s/$oldre.tar.gz::/$ver.tar.gz::/" \
  -e "/^[[:space:]]source = /s|/download/[^/]*/|/download/$tag/|" \
  -e "s/^\([[:space:]]\)pkgrel = .*/\1pkgrel = 1/" \
  -e "s/^\([[:space:]]\)sha256sums = .*/\1sha256sums = $sum/"

printf 'silqo-browser-bin: %s -> %s-1, sha256 %s\n' "$old" "$ver" "$sum"
