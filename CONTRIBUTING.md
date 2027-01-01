# Разработка Silqo

Silqo развивается в [Vanilla-SilQ-HD/Silqo](https://github.com/Vanilla-SilQ-HD/Silqo). Вопросы о сборках Silqo и изменения для них относятся к этому форку. Оригинальный [Axiom](https://github.com/mylifeitsbest/axiom) выпускается отдельно.

## Изменения

- Создайте ветку от свежего `main`. Для исправления опишите шаги воспроизведения, версию Silqo и операционную систему. Используйте отдельный тестовый профиль через `SILQO_PROFILE`.
- Проверьте изменённые экраны на русском и английском языках. К изменению поведения добавьте тест.
- Сообщение коммита — по-русски и о том, что изменилось для человека в браузере, а не только в коде (примеры — в `git log`).
- Перед push — то же, что гоняет CI:

  ```
  cargo fmt --check
  cargo clippy --locked --all-targets -- -D warnings
  cargo test --locked
  python3 -B -m unittest discover -s packaging -p "test_*.py"
  ```

- Код только для Linux на Windows не проверить: запустите CI на своей ветке (`gh workflow run ci.yml --ref <ветка>`) до слияния.

## Выборочный перенос из Axiom

Убедитесь, что `git remote get-url upstream` показывает `https://github.com/mylifeitsbest/axiom.git`. Для клона без этого remote добавьте его через `git remote add upstream https://github.com/mylifeitsbest/axiom.git`.

1. Обновите ссылку командой `git fetch --no-tags upstream main:refs/remotes/upstream/main`.
2. Запустите `python -B packaging/review_upstream.py`. Скрипт показывает локальный список новых патчей, исключая слияния и эквивалентные изменения.
3. Для выбранного коммита выполните `git show SHA` и `python -B packaging/review_upstream.py --check SHA`. Последняя команда сверяет патч с индексом без записи. Проверьте вручную назначение сетевых запросов, совместимость с профилями и тексты RU/EN.
4. Переносите одобренные изменения в отдельной ветке. Команда `git cherry-pick -x SHA` сохраняет автора и исходный хеш. Если адаптируете вручную, укажите автора и ссылку на коммит Axiom. Прогоните проверки Silqo перед слиянием.

## Выпуски

Проверки запускаются при обновлении `main` и в pull request. Для публикации владелец вручную запускает [Release](https://github.com/Vanilla-SilQ-HD/Silqo/actions/workflows/release.yml) на `main`. Новый Preview выходит после проверок Windows и Linux, включая установку пакетов на чистых машинах GitHub. После публикации [Verify Preview](.github/workflows/beta.yml) сверяет файлы с SHA-256, затем [Silqo website](.github/workflows/repos.yml) обновляет GitHub Pages из каталога `packaging/site`. Обе проверки можно повторить вручную для готового выпуска без нового номера.

Для локального просмотра сайта из корня проекта запустите `python3 -B packaging/site/build.py --help`. Снимки в `packaging/site/screens` используют демонстрационные профили. Новые снимки проверяйте на наличие личных данных.

Для текста «Что нового» добавьте строки `Silqo-RU` и `Silqo-EN` в тело коммита. Подробности и пример приведены в [README](README.md#предварительные-выпуски). Нумерацию стабильных версий ведём в `Cargo.toml`, журнал стабильных версий в `CHANGELOG.md`.

## Конфиденциальность

Любой новый сетевой запрос, который браузер делает сам, без действия человека (проверки, статистика, отчёты), — только вместе с описанием в [PRIVACY.md](PRIVACY.md) и переключателем, который его выключает.

## Уязвимости

Не в открытые Issues — как сообщить, сказано в [SECURITY.md](SECURITY.md#нашли-уязвимость).
