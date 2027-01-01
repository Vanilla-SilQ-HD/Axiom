# Подпись Silqo для Windows

Сборки Windows выходят без цифровой подписи, пока для форка не настроен SignPath. Старые настройки и заявки проекта Axiom не относятся к форку. Мастер установки `Silqo-setup-windows-x64.exe` упаковывается отдельно. Шаг подписи основного EXE не подписывает сам мастер. При упаковке CI проверяет побайтовое совпадение вложенного EXE с самостоятельным файлом выпуска.

[Release](../../.github/workflows/release.yml) проверяет переменную репозитория `SIGNPATH_ORGANIZATION_ID`. Если она задана, задание Windows передаёт `Silqo-windows-x64.exe` на подпись через артефакт `windows-unsigned`. При ошибке подписи выпуск останавливается.

Для подключения используйте проект SignPath, связанный с [Vanilla-SilQ-HD/Silqo](https://github.com/Vanilla-SilQ-HD/Silqo), и [конфигурацию артефакта](artifact-configuration.xml). По умолчанию используются проект `silqo` и политика `release-signing`. Их можно изменить переменными `SIGNPATH_PROJECT_SLUG` и `SIGNPATH_POLICY_SLUG`. Для API используется секрет GitHub Actions `SIGNPATH_API_TOKEN`.

Для проверки запустите Release с выключенным флажком публикации. Задание ждёт одобрения до часа. Перед упаковкой оно проверяет подпись SignPath Foundation, временную метку, имя продукта, исходное имя файла и номер сборки. Готовые файлы будут доступны в артефакте `windows`.
