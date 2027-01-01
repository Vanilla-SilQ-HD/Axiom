# Проверка пакета silqo-browser-bin

Silqo для Arch Linux доступен в [GitHub Releases](https://github.com/Vanilla-SilQ-HD/Silqo/releases) как `silqo-x86_64.pkg.tar.zst`. Установка этого пакета не требует AUR. Его имя в системе — `silqo-browser`.

Задание `aur` в [Release](../../.github/workflows/release.yml) проверяет альтернативный пакет `silqo-browser-bin`. Файлы `PKGBUILD` и `.SRCINFO` лежат в каталоге `axiom-browser-bin` с историческим именем. Пакет предоставляет и заменяет только `silqo-browser` и может работать рядом с `axiom-browser`.

При проверке CI сверяет `.SRCINFO` с выводом `makepkg --printsrcinfo`, вычисляет SHA-256 только что собранного архива `silqo-linux-x86_64.tar.gz` и вызывает `bump.sh` в рабочей копии. Затем CI устанавливает пакет в контейнере Arch Linux и проверяет команду запуска, файл .desktop, значки, библиотеки, команды `xdg-settings` и `curl` и плагины GStreamer для видео. Эти программы и плагины загружаются во время работы. Поэтому `namcap` может отмечать их как неиспользуемые. Ошибки уровня `E` останавливают выпуск.

В репозитории рецепт привязан к уже опубликованному архиву с проверенной суммой. В CI команда `sh packaging/aur/bump.sh X.Y.ZbetaN SHA256 SHA7` подставляет версию, сумму и короткий SHA нового Preview. Для стабильной версии используется `sh packaging/aur/bump.sh X.Y.Z`. Автоматической публикации в AUR нет.
