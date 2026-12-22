<h1 align="center">ag-unblock-rs</h1>

<p align="center">
  Lightweight Rust utility with a native <strong>egui</strong> GUI and CLI to remove client-side regional restrictions in <strong>Google Antigravity</strong> (Desktop 2.0, IDE, CLI) and verify DNS / TLS / GeoIP on <strong>Windows</strong>, <strong>Linux</strong>, and <strong>macOS</strong> (Apple Silicon &amp; Intel).
</p>

<p align="center">
  <a href="https://github.com/kilobyt1/ag-unblock-rs/releases/latest"><img src="https://img.shields.io/github/v/release/kilobyt1/ag-unblock-rs" alt="Release"></a>
  <a href="https://github.com/kilobyt1/ag-unblock-rs/actions/workflows/build.yml"><img src="https://img.shields.io/github/actions/workflow/status/kilobyt1/ag-unblock-rs/build.yml?label=build" alt="Build"></a>
  <a href="https://github.com/kilobyt1/ag-unblock-rs/releases"><img src="https://img.shields.io/github/downloads/kilobyt1/ag-unblock-rs/total" alt="Downloads"></a>
  <a href="LICENSE"><img src="https://img.shields.io/github/license/kilobyt1/ag-unblock-rs" alt="License"></a>
  <a href="https://t.me/+_jsj3pvTqwc4Yzg6"><img src="https://img.shields.io/badge/Telegram-Chat-26A5E4?logo=telegram&logoColor=white" alt="Telegram Chat"></a>
</p>

<p align="center">
  Documentation: <strong>🇬🇧 English</strong> · <a href="README.ru.md">🇷🇺 Русский</a>
</p>

No local proxy, no background services, no system DNS / NRPT / hosts modifications — network routing (system VPN in TUN mode or SmartDNS / SNI-proxy, e.g. via [warpforge](https://github.com/kilobyt1/warpforge)) is handled externally, while `ag-unblock` patches local client gates and verifies your DNS, TLS certificates, IPv4/IPv6, and Google GeoIP.

Video guide: https://youtu.be/8Q700iW13E8

## Features

- **Native `egui` GUI + full CLI**: double-click or run without arguments to open the GUI (with automatic fallback to an interactive console menu on headless/SSH systems or via `--cli`).
- **Single self-contained binary**: Linux x64 (`Ubuntu 22.04+` / `glibc 2.35`), static CRT Windows x64 (no `VCRUNTIME140.dll`), and native macOS (`arm64` + `x64`).
- **Client binary patch**: replaces the 10-byte protobuf literal `ineligible` → `inexigible` in `language_server` and `agy` using SIMD (`memchr::memmem`) without shifting offsets or changing file size. On macOS, automatically runs ad-hoc `codesign` before atomic replacement and re-signs the parent `.app` bundle.
- **IDE JS patch (`main.js`)**: minimal `isGoogleInternal` gate patch in the sign-in handler, syntax-checked via `node --check` (or `--no-node`), with automatic Electron V8 bytecode cache cleanup.
- **Safe backups & atomic revert**: preserves symlinks, saves atomic backups to `backup/` (falling back to user data dir if the binary folder is read-only), and supports atomic revert.
- **Network & GeoIP diagnostics (`verify`)**: checks system DNS, Google TLS certificates (`rustls` + `webpki-roots`), loopback leftovers, Cloudflare IPv4/IPv6 trace, WARP `DME` node warning, Google GeoIP (`policies.google.com`), and probes `POST /v1internal:loadCodeAssist` (expecting HTTP `401 UNAUTHENTICATED`).
- **Google Flow browser extension (`Google Flow` tab / `flow-ext`)**: built-in Manifest V3 extension (zero extra permissions, zero telemetry) extracted on demand with a step-by-step install guide to remove the client-side region gate on `flow.google.com` when used with your own VPN.
- **Bilingual UI (EN / RU)**: English by default, switchable anytime via the flag button in the GUI, console menu (`8`), `--lang ru|en`, or `AG_UNBLOCK_LANG=ru`.

## Download

Prebuilt binaries for Windows, Linux, and macOS are available on the [Releases page](https://github.com/kilobyt1/ag-unblock-rs/releases/latest):

- **Windows x64**: `ag-unblock-windows-x64.exe`
- **Linux x64**: `ag-unblock-linux-x64`
- **macOS Apple Silicon (M1–M4)**: `ag-unblock-macos-arm64.tar.gz`
- **macOS Intel**: `ag-unblock-macos-x64.tar.gz`

## Usage

Run without arguments (or double-click) to open the **native GUI**. On headless systems (e.g. SSH), it automatically falls back to the interactive console menu (also available via `ag-unblock --cli`).

Direct CLI commands:

```bash
ag-unblock status                    # check binaries, IDE main.js, and DNS
ag-unblock apply [--no-node]         # apply patches (saves originals to backup/)
ag-unblock revert                    # restore original files from backup/
ag-unblock verify                    # check DNS, TLS, IPv4/IPv6, Google GeoIP, and API 401
ag-unblock flow-ext                  # extract Google Flow browser extension + install guide
ag-unblock add-path "/custom/path"   # save a custom install folder/file to paths.txt
ag-unblock --cli                     # open interactive console menu
```

You can also pass `--path "<path>"` to scope `status`, `apply`, or `revert` strictly to a specific folder/file, and `--lang en` / `--lang ru` to force the UI language.

### macOS Notes

Download and run via Terminal (downloading with `curl` avoids macOS Gatekeeper quarantine prompts):

```bash
curl -fsSL https://github.com/kilobyt1/ag-unblock-rs/releases/latest/download/ag-unblock-macos-arm64.tar.gz | tar -xz
./ag-unblock
```
*(For Intel Macs, replace `arm64` with `x64`.)*

If macOS blocks writing inside `/Applications/Antigravity.app` (App Management / TCC), grant your Terminal app permission in **System Settings → Privacy & Security → App Management**, restart Terminal, and run again (or use `sudo ./ag-unblock`).

## Build from Source

```bash
cargo build --release
```

On Linux, install OpenGL / X11 / Wayland dev headers (`libxcb-render0-dev libxcb-shape0-dev libxcb-xfixes0-dev libxkbcommon-dev libgl1-mesa-dev libwayland-dev` on Debian/Ubuntu).

## License & Support

- Support chat (Telegram): https://t.me/+_jsj3pvTqwc4Yzg6
- Licensed under the [GNU GPL v3.0](LICENSE).
