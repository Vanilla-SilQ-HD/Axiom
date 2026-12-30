#!/usr/bin/env bash
# Запускается в Release после сборки и проверок всех трёх платформ.
set -euo pipefail

version=$(sed -n '/^\[package\]$/,/^\[dependencies\]$/s/^version = "\(.*\)"/\1/p' Cargo.toml)
[[ $version =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]]
tag="preview-$version-$GITHUB_RUN_NUMBER-${GITHUB_SHA:0:7}"
repo="$GITHUB_SERVER_URL/$GITHUB_REPOSITORY"
url="$repo/releases/download/$tag"

# Повторное выполнение того же запуска не должно менять опубликованные файлы.
existing=$(gh api "repos/$GITHUB_REPOSITORY/git/matching-refs/tags/$tag" --jq '.[].ref')
if grep -Fxq "refs/tags/$tag" <<< "$existing"; then
  echo "::error::Тег $tag уже существует. Запустите Release заново через Run workflow."
  exit 1
fi

cd dist
files=(Axiom-windows-x64.exe Axiom-windows-x64.zip axiom-linux-x86_64.tar.gz axiom_amd64.deb axiom-x86_64.pkg.tar.zst)
for file in "${files[@]}"; do
  [[ -s $file && ! -L $file ]] || { echo "::error::Нет файла $file"; exit 1; }
done
unzip -tq Axiom-windows-x64.zip
unzip -p Axiom-windows-x64.zip axiom.exe | cmp - Axiom-windows-x64.exe
[[ $(dpkg-deb -f axiom_amd64.deb Package) == axiom-browser ]]
[[ $(dpkg-deb -f axiom_amd64.deb Architecture) == amd64 ]]
tar -tzf axiom-linux-x86_64.tar.gz axiom/axiom-browser
tar --zstd -tf axiom-x86_64.pkg.tar.zst usr/bin/axiom-browser
cp ../LICENSE LICENSE.txt
sha256sum "${files[@]}" LICENSE.txt > SHA256SUMS.txt
sha256sum -c SHA256SUMS.txt

signature=""
if [[ ${SIGNED:-false} != true ]]; then
  signature="Windows EXE без цифровой подписи · Unsigned Windows EXE"
fi

cat > ../notes.md <<EOF
**Axiom $version · RU/EN · Windows & Linux x64**

| Система / Platform | Скачать / Download |
| --- | --- |
| Windows 10/11 · WebView2 | [EXE]($url/Axiom-windows-x64.exe) · [ZIP]($url/Axiom-windows-x64.zip) |
| Ubuntu 22.04+, Debian 12+, Kali | [DEB]($url/axiom_amd64.deb) |
| Arch Linux | [pkg.tar.zst]($url/axiom-x86_64.pkg.tar.zst) |
| Linux x86_64 · WebKitGTK 4.1 | [tar.gz]($url/axiom-linux-x86_64.tar.gz) |

$signature

Переключение языка — **Настройки → Внешний вид → Язык интерфейса → English**.

Предварительная сборка форка [Axiom](https://github.com/mylifeitsbest/axiom). Использует обычный профиль Axiom. При установке может заменить исходную версию. В Windows более старая установленная копия может обновиться при запуске. Встроенное обновление обращается к исходному проекту. Новые сборки форка доступны в [Releases]($repo/releases).

This preview shares the Axiom profile and can replace an existing installation. The built-in updater checks the upstream project. Download fork updates from [Releases]($repo/releases).

[SHA-256]($url/SHA256SUMS.txt) · [Исходники / Source]($repo/tree/$GITHUB_SHA) · [Сборка / Build]($repo/actions/runs/$GITHUB_RUN_ID) · [MIT]($url/LICENSE.txt) · [EasyList & RuAdList]($repo/tree/$GITHUB_SHA/assets/adblock) · [adblock (MPL-2.0)](https://github.com/brave/adblock-rust)
EOF

head=$(gh api "repos/$GITHUB_REPOSITORY/git/ref/heads/main" --jq '.object.sha')
if [[ $head != "$GITHUB_SHA" ]]; then
  echo "::error::Ветка main изменилась за время сборки. Запустите Release заново."
  exit 1
fi

gh release create "$tag" "${files[@]}" LICENSE.txt SHA256SUMS.txt \
  --repo "$GITHUB_REPOSITORY" --target "$GITHUB_SHA" --prerelease --latest=false \
  --title "Axiom $version · Windows + Linux x64 · RU/EN · Preview $GITHUB_RUN_NUMBER" \
  --notes-file ../notes.md
