<!-- translate-readme:badges -->
[![العربية](https://custom-icon-badges.demolab.com/badge/%D8%A7%D9%84%D8%B9%D8%B1%D8%A8%D9%8A%D8%A9--white.svg?logo=ghtr-ar&labelColor=white&color=white)](README.ar.md) [![العربية المصرية](https://custom-icon-badges.demolab.com/badge/%D8%A7%D9%84%D8%B9%D8%B1%D8%A8%D9%8A%D8%A9%20%D8%A7%D9%84%D9%85%D8%B5%D8%B1%D9%8A%D8%A9--white.svg?logo=ghtr-arz&labelColor=white&color=white&v=1)](README.arz.md) [![বাংলা](https://custom-icon-badges.demolab.com/badge/%E0%A6%AC%E0%A6%BE%E0%A6%82%E0%A6%B2%E0%A6%BE--white.svg?logo=ghtr-bn&labelColor=white&color=white)](README.bn.md) [![Deutsch](https://custom-icon-badges.demolab.com/badge/Deutsch--white.svg?logo=ghtr-de&labelColor=white&color=white)](README.de.md) [![Español](https://custom-icon-badges.demolab.com/badge/Espa%C3%B1ol--white.svg?logo=ghtr-es&labelColor=white&color=white)](README.es.md) [![Français](https://custom-icon-badges.demolab.com/badge/Fran%C3%A7ais--white.svg?logo=ghtr-fr&labelColor=white&color=white)](README.fr.md) [![हिन्दी](https://custom-icon-badges.demolab.com/badge/%E0%A4%B9%E0%A4%BF%E0%A4%A8%E0%A5%8D%E0%A4%A6%E0%A5%80--white.svg?logo=ghtr-hi&labelColor=white&color=white)](README.hi.md) [![Bahasa Indonesia](https://custom-icon-badges.demolab.com/badge/Bahasa%20Indonesia--white.svg?logo=ghtr-id&labelColor=white&color=white)](README.id.md) [![日本語](https://custom-icon-badges.demolab.com/badge/%E6%97%A5%E6%9C%AC%E8%AA%9E--white.svg?logo=ghtr-ja&labelColor=white&color=white&v=1)](README.ja.md) [![Naijá](https://custom-icon-badges.demolab.com/badge/Naij%C3%A1--white.svg?logo=ghtr-pcm&labelColor=white&color=white&v=1)](README.pcm.md) [![Português](https://custom-icon-badges.demolab.com/badge/Portugu%C3%AAs--white.svg?logo=ghtr-pt&labelColor=white&color=white)](README.pt.md) [![Русский](https://custom-icon-badges.demolab.com/badge/%D0%A0%D1%83%D1%81%D1%81%D0%BA%D0%B8%D0%B9--white.svg?logo=ghtr-ru&labelColor=white&color=white&v=1)](README.ru.md) [![اردو](https://custom-icon-badges.demolab.com/badge/%D8%A7%D8%B1%D8%AF%D9%88--white.svg?logo=ghtr-ur&labelColor=white&color=white)](README.ur.md) [![简体中文](https://custom-icon-badges.demolab.com/badge/%E7%AE%80%E4%BD%93%E4%B8%AD%E6%96%87--white.svg?logo=ghtr-zh-cn&labelColor=white&color=white)](README.zh-CN.md)

<picture><source srcset="./static/docs_logo_dark.png" media="(prefers-color-scheme: dark)" /> <img src="./static/docs_logo_light.png" alt="Updainium Logo" /></picture>

# Updainium — форк lgg

[Скачать Windows x64 Portable ZIP](https://github.com/lgg/Updainium/releases/latest/download/Updainium_x64_portable.zip) · [SHA256SUMS](https://github.com/lgg/Updainium/releases/latest/download/SHA256SUMS) · [Релизы](https://github.com/lgg/Updainium/releases) · [Windows CI](https://github.com/lgg/Updainium/actions/workflows/audit-candidate.yml)

**Версия исходников:** v2.0.4. Ссылки на скачивание ведут на последний опубликованный стабильный релиз, который может отличаться от версии исходников. CI-артефакты не являются опубликованными релизами. [Изменения](CHANGELOG.md) · [Проверка релиза](RELEASE.md) · [Ручная приёмка](https://github.com/lgg/Updainium/issues/24).

Updainium — бесплатный менеджер отслеживания и обновления настольных приложений с открытым исходным кодом, основанный на [livrasand/Updainium](https://github.com/livrasand/Updainium). Форк добавляет управляемые portable-установки, нативные менеджеры пакетов, резервные копии, каталоги и интеграцию с внешними лаунчерами.

## Быстрый старт

1. Скачайте ZIP для Windows x64, проверьте SHA-256 по SHA256SUMS и распакуйте в отдельную папку.
2. Запустите updainium.exe. Не удаляйте updainium.portable и сохраняйте app-data при ручном обновлении.
3. Добавьте HTTPS-ссылку на репозиторий, выберите канал, архитектуру и файл релиза. Проверьте предложенное действие перед установкой.

| Добавление источника | Просмотр релиза | Библиотека |
| :---: | :---: | :---: |
| <picture><source srcset="./static/3-dark.png" media="(prefers-color-scheme: dark)" /><img src="./static/3.png" alt="Добавление источника" width="300" /></picture> | <picture><source srcset="./static/2-dark.png" media="(prefers-color-scheme: dark)" /><img src="./static/2.png" alt="Просмотр релиза" width="300" /></picture> | <picture><source srcset="./static/1-dark.png" media="(prefers-color-scheme: dark)" /><img src="./static/1.png" alt="Библиотека" width="300" /></picture> |

Скриншоты исторические: текущий интерфейс может отличаться.

## Возможности

- GitHub, GitLab, Gitea/Forgejo, публичные и явно авторизованные приватные источники; поиск GitHub с токеном по умолчанию, анонимный поиск по отдельному согласию.
- История релизов, фильтрация файлов, закрепление и пропуск версий, категории, теги и избранное.
- Управляемые Windows portable ZIP/EXE: выделенная папка, проверка целостности, обновление, откат, перенос и восстановление транзакций.
- Нативные менеджеры пакетов с отдельным разрешением на устройстве, точной идентификацией и подтверждением действий. Неполные наблюдения не дают права на установку.
- Очереди, планирование, уведомления и автоматические операции только в пределах отдельного локального согласия.
- JSON-резервные копии, опциональная синхронизация Gist, общие каталоги, локальные и удалённые темы, управление автозапуском и хранилищем.
- CLI и deep links: проверяемые JSON-ответы и интерактивные команды с подтверждением.

## Платформы и безопасность

Сейчас форк выпускает **только Windows x64 Portable ZIP**. Исходная поддержка macOS/Linux и её тесты сохранены, но сборки и нативная приёмка этих платформ отложены. Windows portable-операции используют Windows PowerShell 5.1 и .NET Framework 4.7.2 или новее. Токены хранятся в системном хранилище учётных данных; разрешения, локальные пути и секреты не переносятся через резервные копии. Не смешивайте файлы оригинального проекта и форка.

Для перехода с опубликованной v2.0.1 на постоянное имя ZIP может потребоваться однократное ручное обновление: полностью завершите приложение, замените файлы программы и сохраните app-data.

## Документация и разработка

[Полное описание на английском](README.md) · [Возможности](docs/features.md) · [Нативные менеджеры](docs/native-managers.md) · [Резервные копии](docs/backups.md) · [CLI](docs/external-integration.md) · [Каталоги](docs/shared-catalogs.md) · [Темы](docs/themes.md) · [Сайт](docs/website.md)

Для разработки используйте Node.js 24.23.0, npm 11.21.3 и Rust 1.100.1 с Windows MSVC x64. Установка зависимостей: npm ci. Проверки: npm run check, npm test, cargo test --locked --manifest-path src-tauri/Cargo.toml. Подробный порядок сборки и релиза — [RELEASE.md](RELEASE.md). Удалённая проверка выполняется единственным явно авторизованным пайплайном GitHub-hosted windows-2022.

Оригинальный проект и его авторы: [livrasand/Updainium](https://github.com/livrasand/Updainium). Лицензия [GPL-3.0](LICENSE).

Лицензии и происхождение исходников доступны без сети в настройках или командой `updainium-cli.exe --licenses`. [Сведения о сторонних компонентах](third-party/README.md).

Поиск релизов встроенных провайдеров ограничен пятью страницами (до 500 релизов); неполный результат не считается подтверждением отсутствия обновлений.
