# Проверка пакета silqo-browser-bin

Silqo для Arch Linux доступен в [GitHub Releases](https://github.com/Vanilla-SilQ-HD/Axiom/releases) как `silqo-x86_64.pkg.tar.zst`. Установка этого пакета не требует AUR. Его имя в системе — `silqo-browser`.

Задание `aur` в [Release](../../.github/workflows/release.yml) проверяет альтернативный пакет `silqo-browser-bin`. Файлы `PKGBUILD` и `.SRCINFO` лежат в каталоге `axiom-browser-bin` с историческим именем. Пакет предоставляет и заменяет только `silqo-browser` и может работать рядом с `axiom-browser`.

При проверке CI сверяет `.SRCINFO` с выводом `makepkg --printsrcinfo`, вычисляет SHA-256 только что собранного архива `silqo-linux-x86_64.tar.gz` и вызывает `bump.sh` в рабочей копии. Затем CI устанавливает пакет в контейнере Arch Linux и проверяет команду запуска, файл .desktop, значки и библиотеки.

Рецепт рассчитан на стабильный тег `vX.Y.Z`. Для Preview CI подставляет локальный архив и его контрольную сумму. Автоматической публикации в AUR нет. Перед использованием рецепта для стабильного релиза обновите его командой `sh packaging/aur/bump.sh X.Y.Z` и проверьте контрольную сумму архива этого релиза.
