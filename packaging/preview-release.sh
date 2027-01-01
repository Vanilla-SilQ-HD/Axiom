#!/usr/bin/env bash
# Запускается в Release после сборки и проверок всех трёх платформ.
set -euo pipefail

version=$(sed -n '/^\[package\]$/,/^\[dependencies\]$/s/^version = "\(.*\)"/\1/p' Cargo.toml)
[[ $version =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]]
[[ $SILQO_BETA_BUILD =~ ^[1-9][0-9]{0,4}$ && $SILQO_BETA_BUILD -le 65535 ]]
[[ $GITHUB_SHA =~ ^[0-9a-f]{40}$ ]]
# При параллельной публикации пересоберите пакеты с актуальным номером.
[[ $(python3 -B packaging/preview_notes.py --next "$GITHUB_SHA") == "$SILQO_BETA_BUILD" ]]
tag="preview-$version-$SILQO_BETA_BUILD-${GITHUB_SHA:0:7}"
if [[ -n ${GITHUB_OUTPUT:-} ]]; then echo "tag=$tag" >> "$GITHUB_OUTPUT"; fi
repo="$GITHUB_SERVER_URL/$GITHUB_REPOSITORY"
url="$repo/releases/download/$tag"

# Повторное выполнение того же запуска не должно менять опубликованные файлы.
existing=$(gh api "repos/$GITHUB_REPOSITORY/git/matching-refs/tags/$tag" --jq '.[].ref')
if grep -Fxq "refs/tags/$tag" <<< "$existing"; then
  echo "::error::Тег $tag уже существует. Запустите Release заново через Run workflow."
  exit 1
fi

cd dist
files=(Silqo-setup-windows-x64.exe Silqo-windows-x64.exe Silqo-windows-x64.zip silqo-linux-x86_64.tar.gz silqo_amd64.deb silqo-x86_64.pkg.tar.zst)
for file in "${files[@]}"; do
  [[ -s $file && ! -L $file ]] || { echo "::error::Нет файла $file"; exit 1; }
done
unzip -tq Silqo-windows-x64.zip
unzip -p Silqo-windows-x64.zip silqo.exe | cmp - Silqo-windows-x64.exe
[[ $(dpkg-deb -f silqo_amd64.deb Package) == silqo-browser ]]
[[ $(dpkg-deb -f silqo_amd64.deb Architecture) == amd64 ]]
[[ $(dpkg-deb -f silqo_amd64.deb Version) == "$version~beta.$SILQO_BETA_BUILD" ]]
tar --zstd -xOf silqo-x86_64.pkg.tar.zst .PKGINFO | grep -Fx "pkgver = ${version}beta$SILQO_BETA_BUILD-1"
tar -tzf silqo-linux-x86_64.tar.gz silqo/silqo-browser silqo/silqo-browser.desktop
tar -xOzf silqo-linux-x86_64.tar.gz silqo/icons/silqo-browser.svg | cmp - ../assets/logo.svg
tar --zstd -tf silqo-x86_64.pkg.tar.zst usr/bin/silqo-browser usr/share/applications/silqo-browser.desktop
for field in Breaks Replaces Conflicts; do
  [[ -z $(dpkg-deb -f silqo_amd64.deb "$field") ]]
done
dpkg-deb --fsys-tarfile silqo_amd64.deb | tar -tf - > ../deb-files.txt
grep -Eq '^(\./)?usr/bin/silqo-browser$' ../deb-files.txt
grep -Eq '^(\./)?usr/share/applications/silqo-browser.desktop$' ../deb-files.txt
if grep -Eq '/axiom-browser([./]|$)' ../deb-files.txt; then
  echo '::error::Пакет Silqo затрагивает установку Axiom'
  exit 1
fi
cp ../LICENSE LICENSE.txt
python3 -B -m zipfile -c silqo-sync-server.zip ../server/silqo-sync/silqo_sync.py ../server/silqo-sync/README.md ../server/silqo-sync/README.en.md LICENSE.txt
unzip -tq silqo-sync-server.zip
files+=(silqo-sync-server.zip)
# Формат src/update/notes.rs. У каждого Preview неизменяемый файл своего тега.
python3 ../packaging/preview_notes.py "$version" "$SILQO_BETA_BUILD" "$GITHUB_SHA"
sha256sum "${files[@]}" LICENSE.txt NOTES.txt > SHA256SUMS.txt
sha256sum -c SHA256SUMS.txt
python3 -B ../packaging/check_candidate.py . "$version-beta.$SILQO_BETA_BUILD"

signature="Браузер и установщик подписаны · Signed browser and installer"
if [[ ${SETUP_SIGNED:-false} != true ]]; then
  signature="Подписан EXE браузера, установщик без подписи · Signed browser, unsigned installer"
fi
if [[ ${SIGNED:-false} != true ]]; then
  signature="Установщик и EXE без цифровой подписи · Unsigned Windows installer and EXE"
fi

cat > ../notes.md <<EOF
**Silqo $version-beta.$SILQO_BETA_BUILD · RU/EN · Windows & Linux x64**

[Скачать](https://vanilla-silq-hd.github.io/Silqo/downloads/) · [Downloads](https://vanilla-silq-hd.github.io/Silqo/en/downloads/) · [Сообщить об ошибке / Report an issue]($repo/issues/new/choose)

| Система / Platform | Скачать / Download |
| --- | --- |
| Windows 10/11 · WebView2 | [Установщик / Setup]($url/Silqo-setup-windows-x64.exe) · [EXE]($url/Silqo-windows-x64.exe) · [ZIP]($url/Silqo-windows-x64.zip) |
| Ubuntu 22.04+, Debian 12+, Kali | [DEB]($url/silqo_amd64.deb) |
| Arch Linux | [pkg.tar.zst]($url/silqo-x86_64.pkg.tar.zst) |
| Linux x86_64 · WebKitGTK 4.1 | [tar.gz]($url/silqo-linux-x86_64.tar.gz) |

$signature

[Silqo Sync · сервер для самостоятельного запуска / self-hosted server]($url/silqo-sync-server.zip) · [Инструкция / Setup]($repo/tree/$GITHUB_SHA/server/silqo-sync)

$(cat ../changes.md)

**Ctrl+Shift+P** открывает команды, «Сегодня», проекты, карту вкладок и устройства. Для передачи вкладок задач через Silqo Sync 5.0 обновите оба браузера и скрипт своего сервера. Для общей папки достаточно обновить браузеры. Подключайте только свои устройства.

**Ctrl+Shift+P** opens commands, Today, projects, the tab map and devices. To share task tabs through Silqo Sync 5.0, update both browsers and your server script. With a shared folder, update just the browsers. Only pair your own trusted devices.

Переключение языка — **Настройки → Внешний вид → Язык интерфейса → English**.

**Отдельная установка.** Silqo можно установить рядом с [Axiom](https://github.com/mylifeitsbest/axiom). Новый профиль создаётся при первом запуске. Для перехода с Axiom или Preview 5 скачайте один из файлов выше. В **Настройки → Данные** можно перенести закладки, историю и выбранные параметры Axiom. Исходный профиль останется на месте. На Windows закройте Silqo и запустите установщик. Обычный EXE и ZIP доступны для запуска без установки. На Linux команда запуска — **silqo-browser**. Обновления доступны в [Releases форка]($repo/releases).

**Separate installation.** Silqo can run alongside Axiom. To switch from Axiom or Preview 5, download one of the files above. Open **Settings → Data** to import bookmarks, history and selected Axiom preferences. The original profile stays in place. On Windows, close Silqo and run Setup. The standalone EXE and ZIP also work without installation. On Linux, run **silqo-browser**. Updates come from [this fork]($repo/releases).

[SHA-256]($url/SHA256SUMS.txt) · [Исходники / Source]($repo/tree/$GITHUB_SHA) · [Сборка / Build]($repo/actions/runs/$GITHUB_RUN_ID) · [MIT]($url/LICENSE.txt) · [EasyList & RuAdList]($repo/tree/$GITHUB_SHA/assets/adblock) · [adblock (MPL-2.0)](https://github.com/brave/adblock-rust)
EOF

head=$(gh api "repos/$GITHUB_REPOSITORY/git/ref/heads/main" --jq '.object.sha')
if [[ $head != "$GITHUB_SHA" ]]; then
  echo "::error::Ветка main изменилась за время сборки. Запустите Release заново."
  exit 1
fi

gh release create "$tag" "${files[@]}" LICENSE.txt NOTES.txt SHA256SUMS.txt \
  --repo "$GITHUB_REPOSITORY" --target "$GITHUB_SHA" --prerelease --latest=false \
  --title "Silqo $version-beta.$SILQO_BETA_BUILD · Windows + Linux x64 · RU/EN · Preview $SILQO_BETA_BUILD" \
  --notes-file ../notes.md
