# ag-unblock-rs

**[English](README_EN.md) | [Русский](README.md)**

Lightweight, single-binary Rust utility to remove client-side regional restrictions in **Google Antigravity** (Desktop 2.0, IDE, CLI) on **Windows**, **Linux**, and **macOS** (Apple Silicon `arm64` and Intel `x64`).

No local proxy, no background services, no system DNS / NRPT / hosts modifications — network routing (system VPN in TUN mode or DNS SNI-proxy) is handled externally, while `ag-unblock` patches the local client gates and verifies your DNS, TLS certificates, external IPv4/IPv6, and Google GeoIP.

Video guide: https://youtu.be/8Q700iW13E8

## Features

- **Single self-contained binary** — static Linux (`musl`, no `glibc` dependency), static CRT Windows (no `VCRUNTIME140.dll`), and native macOS (`arm64` + `x64`).
- **Client binary patch**: replaces the 10-byte protobuf literal `ineligible` → `inexigible` in `language_server` and `agy` without shifting offsets or changing file size. On macOS, automatically runs ad-hoc `codesign --force --sign -`.
- **IDE JS patch (`main.js`)**: patches the sign-in handler to proceed to `AUTH_SUCCESS` (`userTier: pro`), verifying brace balance and JS syntax via `node --check` (or `--no-node` if Node.js is not installed).
- **Safe backups & atomic revert**: saves fresh originals to `backup/` next to the binary and writes atomically via temporary files.
- **Network & GeoIP diagnostics (`verify`)**: checks system DNS, TLS certificates (`rustls` + `webpki-roots`), loopback leftovers, Cloudflare IPv4/IPv6 trace, Google GeoIP (`policies.google.com`), and probes `POST /v1internal:loadCodeAssist` (expecting HTTP `401 UNAUTHENTICATED`).
- **Bilingual UI (EN / RU)**: auto-detects OS locale, switchable in the menu (`8`), via `--lang en|ru`, or `AG_UNBLOCK_LANG=en`.

## Download

Prebuilt binaries for Windows, Linux, and macOS are available in [Releases](../../releases):

- **Windows x64**: `ag-unblock-windows-x64.exe`
- **Linux x64 (static)**: `ag-unblock-linux-x64`
- **macOS Apple Silicon (M1–M4)**: `ag-unblock-macos-arm64.tar.gz`
- **macOS Intel**: `ag-unblock-macos-x64.tar.gz`

## Usage

Run without arguments (or double-click) to open the **native GUI** (`egui`). On headless systems (e.g. SSH), it automatically falls back to the interactive console menu (also available via `ag-unblock --cli`):

```text
=== ag-unblock ===
Support chat: https://t.me/+_jsj3pvTqwc4Yzg6
  1. Status (files & DNS)
  2. Apply patch (apply)
  3. Apply patch without Node.js check (apply --no-node)
  4. Revert patch (revert)
  5. Verify network & certificates (verify)
  6. Open support chat (Telegram)
  7. Add custom folder/file path
  8. Language / Язык: EN -> RU
  0. Exit
```

CLI commands:

```bash
ag-unblock status                    # check binaries, IDE main.js, and DNS
ag-unblock apply [--no-node]         # apply patches (saves originals to backup/)
ag-unblock revert                    # restore original files from backup/
ag-unblock verify                    # check DNS, TLS, IPv4/IPv6, Google GeoIP, and API 401
ag-unblock add-path "/custom/path"   # save a custom install folder/file to paths.txt
```

You can also pass `--path "<path>"` once to `status`, `apply`, or `revert`, and `--lang en` / `--lang ru` to force the UI language.

### macOS Notes

```bash
tar -xzf ag-unblock-macos-arm64.tar.gz
xattr -dr com.apple.quarantine ./ag-unblock 2>/dev/null
chmod +x ./ag-unblock
./ag-unblock
```

If macOS blocks writing inside `/Applications/Antigravity.app` (App Management / TCC), grant your Terminal app permission in **System Settings → Privacy & Security → App Management**, restart Terminal, and run again (or use `sudo ./ag-unblock`).

## Build from Source

```bash
cargo build --release
```

## Support & License

- Support chat (Telegram): https://t.me/+_jsj3pvTqwc4Yzg6
- Licensed under the [GNU GPL v3.0](LICENSE).
