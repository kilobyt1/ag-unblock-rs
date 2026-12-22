<h1 align="center">ag-unblock-rs</h1>

<p align="center">
  Лёгкая Rust-утилита с нативным <strong>egui</strong> GUI и CLI для снятия клиентской региональной блокировки <strong>Google Antigravity</strong> (Desktop 2.0, IDE, CLI) и проверки сети (DNS / TLS / GeoIP) на <strong>Windows</strong>, <strong>Linux</strong> и <strong>macOS</strong> (Apple Silicon и Intel).
</p>

<p align="center">
  <a href="https://github.com/kilobyt1/ag-unblock-rs/releases/latest"><img src="https://img.shields.io/github/v/release/kilobyt1/ag-unblock-rs" alt="Release"></a>
  <a href="https://github.com/kilobyt1/ag-unblock-rs/actions/workflows/build.yml"><img src="https://img.shields.io/github/actions/workflow/status/kilobyt1/ag-unblock-rs/build.yml?label=build" alt="Build"></a>
  <a href="https://github.com/kilobyt1/ag-unblock-rs/releases"><img src="https://img.shields.io/github/downloads/kilobyt1/ag-unblock-rs/total" alt="Downloads"></a>
  <a href="LICENSE"><img src="https://img.shields.io/github/license/kilobyt1/ag-unblock-rs" alt="License"></a>
  <a href="https://t.me/+_jsj3pvTqwc4Yzg6"><img src="https://img.shields.io/badge/Telegram-Chat-26A5E4?logo=telegram&logoColor=white" alt="Telegram Chat"></a>
</p>

<p align="center">
  Документация: <a href="README.md">🇬🇧 English</a> · <strong>🇷🇺 Русский</strong>
</p>

Без локального прокси, без фоновых служб и без изменения системного DNS / NRPT / `hosts` — сетевой уровень (системный VPN в TUN-режиме или SmartDNS / SNI-прокси, например через [warpforge](https://github.com/kilobyt1/warpforge)) настраивается отдельно, а `ag-unblock` патчит клиентский гейт и проверяет прохождение трафика до серверов Google.

Видеоинструкция: https://youtu.be/8Q700iW13E8

## Возможности

- **Нативный `egui` GUI + полноценный CLI**: запуск без аргументов открывает окно GUI (при отсутствии дисплея/OpenGL автоматически переходит в консольное меню; также доступно через `--cli`).
- **Единый бинарь**: Linux x64 (`Ubuntu 22.04+` / `glibc 2.35`), Windows x64 со статическим CRT (без `VCRUNTIME140.dll`), нативные macOS `arm64` и `x64`.
- **Клиентский патч бинарей**: быстрая SIMD-замена (`memchr::memmem`) литерала `ineligible` → `inexigible` (10 байт → 10 байт, размер и смещения не меняются) в `language_server` и `agy`. На macOS автоматически выполняется ad-hoc `codesign` до атомарной замены и переподпись родительского `.app`-бандла.
- **Патч IDE (`main.js`)**: минималистичный патч условия `isGoogleInternal` в обработчике входа, проверка синтаксиса через `node --check` (или `--no-node`) и автоматическая очистка V8-кеша (`CachedData` / `Code Cache/js`).
- **Безопасные бэкапы и атомарный откат**: сохраняет симлинки, атомарно пишет оригиналы в `backup/` (с fallback в пользовательскую папку, если каталог бинаря read-only) и поддерживает откат.
- **Проверка сети (`verify`)**: системный DNS + проверка сертификатов Google (`rustls` + `webpki-roots`), детект `127.*`, Cloudflare IPv4/IPv6 trace, предупреждение про `colo=DME`, геолокация Google (`policies.google.com`) и пробный запрос `POST /v1internal:loadCodeAssist` (ожидается HTTP `401 UNAUTHENTICATED`).
- **Расширение для Google Flow (вкладка `Google Flow` / `flow-ext`)**: встроенное Manifest V3 расширение (без лишних разрешений и телеметрии), которое распаковывается в один клик с пошаговой инструкцией для снятия клиентской проверки региона на `flow.google.com` поверх вашего VPN.
- **Двуязычный интерфейс (EN / RU)**: английский по умолчанию, переключается в один клик кнопкой с флагом в GUI, пунктом `8` в консольном меню, флагом `--lang ru|en` или переменной `AG_UNBLOCK_LANG=ru`.

## Скачать

Готовые сборки под Windows, Linux и macOS доступны на странице [Releases](https://github.com/kilobyt1/ag-unblock-rs/releases/latest):

- **Windows x64**: `ag-unblock-windows-x64.exe`
- **Linux x64**: `ag-unblock-linux-x64`
- **macOS Apple Silicon (M1–M4)**: `ag-unblock-macos-arm64.tar.gz`
- **macOS Intel**: `ag-unblock-macos-x64.tar.gz`

## Использование

Запуск без аргументов (или двойным кликом) открывает **нативный GUI**. В headless-среде (например, по SSH) утилита автоматически открывает консольное меню (его также можно запустить флагом `ag-unblock --cli`).

Прямой CLI-режим:

```bash
ag-unblock status                    # состояние целей и DNS
ag-unblock apply [--no-node]         # наложить патчи (оригиналы сохраняются в backup/)
ag-unblock revert                    # откатить файлы из backup/
ag-unblock verify                    # проверка DNS, TLS, IPv4/IPv6, геолокации Google и 401
ag-unblock flow-ext                  # распаковать расширение для Google Flow + гайд
ag-unblock add-path "/путь/к/папке"  # сохранить нестандартный путь в paths.txt
ag-unblock --cli                     # открыть консольное меню
```

Флаг `--path "<путь>"` ограничивает `status`, `apply` и `revert` строго указанным файлом/папкой. Перед `apply` / `revert` закройте Antigravity / Antigravity IDE / `agy`.

### macOS (Apple Silicon и Intel)

Быстрый запуск через Терминал (скачивание через `curl` не вешает карантин Gatekeeper):

```bash
curl -fsSL https://github.com/kilobyt1/ag-unblock-rs/releases/latest/download/ag-unblock-macos-arm64.tar.gz | tar -xz
./ag-unblock
```
*(Для Intel Mac замените `arm64` на `x64`.)*

Если macOS запрещает запись внутрь `/Applications/Antigravity.app` (защита App Management / TCC), выдайте Терминалу разрешение в **Системные настройки → Конфиденциальность и безопасность → Управление приложениями**, перезапустите Терминал и повторите запуск (или используйте `sudo ./ag-unblock`).

## Сборка из исходников

```bash
cargo build --release
```

На Linux для сборки GUI потребуются dev-пакеты OpenGL / X11 / Wayland (`libxcb-render0-dev libxcb-shape0-dev libxcb-xfixes0-dev libxkbcommon-dev libgl1-mesa-dev libwayland-dev` в Debian/Ubuntu).

## Лицензия и поддержка

- Чат поддержки (Telegram): https://t.me/+_jsj3pvTqwc4Yzg6
- Лицензия: [GNU GPL v3.0](LICENSE)
