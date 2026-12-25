<p align="center">
  <img src="clipbucket.png" alt="ClipBucket logo" width="96" />
</p>

<h1 align="center">ClipBucket</h1>

<p align="center">
  <strong>An ultra-low-footprint, bucketed clipboard manager built in Rust.</strong><br />
  Organize everything you copy into buckets at capture time. Paste with zero focus theft.
</p>

<p align="center">
  <img alt="Platform" src="https://img.shields.io/badge/platform-Windows%2010%2F11-0078D4" />
  <img alt="Idle RAM" src="https://img.shields.io/badge/idle%20RAM-~1.6%20MB-10B981" />
  <img alt="Binary Size" src="https://img.shields.io/badge/binary-~3.5%20MB-3B82F6" />
  <img alt="License" src="https://img.shields.io/badge/license-MIT-64748B" />
</p>

---

## Why ClipBucket?

Most clipboard managers bundle a browser runtime (Electron or WebView2), consume tens or hundreds of megabytes of RAM, or dump text, screenshots, links, and code snippets into one flat list.

ClipBucket is built as a native systems utility:

- **~1.6 MB idle private memory** (even after rendering overlays and image previews) — zero Chromium, zero WebView2, zero Direct2D/D3D11/WARP runtime.
- **~3.5 MB single binary** with bundled SQLite, BLAKE3 hashing, and bounded PNG/JPEG/BMP/GIF/WebP thumbnail decoding.
- **Zero focus theft** — both the Copy HUD and the 2D Paste Deck use non-activating layered windows (`WS_EX_NOACTIVATE`), so your editor, terminal, or browser keeps focus.
- **Zero always-on keyboard hooks** — capture uses native `WM_CLIPBOARDUPDATE` notifications. Transient input hooks run only while an overlay is open.
- **100% local & offline** — zero telemetry, zero outbound network requests, zero accounts.
- **7 built-in languages** (`en`, `zh-CN`, `ja`, `es`, `de`, `fr`, `pt-BR`) with OS locale auto-detection and zero heap overhead.

---

## Installation

### Microsoft Store (Recommended)
Install ClipBucket from the Microsoft Store (Store ID: `9PPL8P99GFJB`) for automatic updates and clean per-user app storage that uninstalls cleanly.

### Portable (GitHub Releases)
Download `clipbucket.exe` from **Releases** and place it in any folder. Portable mode stores `config.toml`, `clipbucket.db`, and `blobs/` right beside the executable so you can copy the entire folder between machines.

---

## Features & Shortcuts

### Copy HUD (triggers automatically on `Ctrl+C`)
- Auto-matches copied content to a bucket using `source_process`, `mime`, or `regex` rules in `config.toml`.
- `Wheel` / `Left` / `Right` — Cycle bucket and reset the 1.5 s auto-commit timer.
- `Enter` / Click pill — Commit immediately to the selected bucket.
- `Esc` — Discard (or silently save to `General`, configurable in `config.toml`).

### 2D Paste Deck (`Ctrl+Shift+V`)

<p align="center">
  <img src="clipbucket-paste-deck.png" alt="ClipBucket 2D Paste Deck overview" width="100%" />
</p>

- Opens on the cross-bucket **`All`** tab and keeps your filter query active while switching buckets.
- `Left` / `Right` / `Tab` / Click tab — Switch buckets.
- `Up` / `Down` / Single-click row — Select item and preview (wrapped text, file paths, metadata badges, and scaled image thumbnails).
- Type / `Backspace` — Live substring filter.
- `Enter` / **Double-click** — Paste full multi-format bundle (`text/plain`, `text/html`, `text/rtf`, `image/png`, `CF_DIB`, `CF_HDROP`).
- `Shift+Enter` — Paste plain text only.
- `Ctrl+C` — Copy selected item to clipboard without pasting (for elevated terminals, VMs, and RDP).
- `Ctrl+Left` / `Ctrl+Right` — Move selected item to an adjacent bucket.
- `Ctrl+P` — Pin / unpin item (pinned items are never evicted).
- `Delete` / `Ctrl+Z` — Delete item / undo last deletion while the deck is open.
- `F1` — Open the built-in offline **Quick Help** cheat sheet.
- `Esc` / Click outside — Close overlay.

### Quick Help (`F1`)

Press `F1` inside the Paste Deck (or choose **Quick Help (F1)** from the system tray) to view all shortcuts and privacy notes offline without leaving your workflow:

<p align="center">
  <img src="clipbucket-help.png" alt="ClipBucket built-in Quick Help overlay" width="100%" />
</p>

### System Tray
- **Open Paste Deck** / **Pause / Resume** / **Pause for 5 Minutes**
- **Start with Windows** (opt-in registry entry for portable; opens Windows Startup Apps settings for Store installs)
- **Open `config.toml`** (hot-reloaded automatically on save)
- **Clear Unpinned Items** / **Quick Help (F1)** / **About ClipBucket** / **Quit**

---

## Configuration (`config.toml`)

ClipBucket auto-generates `config.toml` on first launch and hot-reloads changes whenever you save it:

```toml
[general]
default_hotkey = "Ctrl+Shift+V"
auto_commit_timeout_ms = 1500
escape_behavior = "discard" # or "silent_general"
language = "auto"           # "auto", "en", "zh-CN", "ja", "es", "de", "fr", "pt-BR"
ignore_processes = []
ignore_regex = [
  "-----BEGIN [A-Z0-9 ]*PRIVATE KEY-----",
  "\\b(ghp_[A-Za-z0-9]{36}|AKIA[0-9A-Z]{16})\\b",
]

[[buckets]]
id = "dev"
name = "Dev"
accent_color = "#3B82F6"
max_items = 100
auto_match_rules = [
  { type = "source_process", names = ["Code.exe", "devenv.exe", "WindowsTerminal.exe"] },
]
```

---

## Privacy

- Respects Windows clipboard privacy markers (`ExcludeClipboardContentFromMonitorProcessing` and `CanIncludeInClipboardHistory = 0`) so password managers are never captured.
- Skips configurable secret patterns (`ignore_regex`) and processes (`ignore_processes`).
- Never makes network connections or sends telemetry.

---

## Architecture

ClipBucket is a layered Rust workspace designed for Windows first, with clean OS abstraction boundaries for future macOS and Linux backends:

```text
crates/
├── clipbucket-core        # SQLite WAL storage, BLAKE3 dedup, .thumb cache, classifier, config
├── clipbucket-ui          # Platform-agnostic HUD, Paste Deck, Quick Help, layout & hit-testing
├── clipbucket-platform    # OS-agnostic traits, DrawScene/DrawCommand, static Tier-1 i18n
├── clipbucket-softrender  # Shared pure-Rust premultiplied BGRA8888 2D rasterizer (Win + Linux)
├── clipbucket-plugin-api  # Declarative PreviewDocument IR and plugin traits
├── clipbucket-win         # Win32 backend (UpdateLayeredWindow + GDI alpha-mask text)
└── clipbucket             # Thin binary entrypoint & PerMonitorV2 manifest
```

---

## Building from Source

Requires Rust (stable) and Windows 10/11:

```powershell
cargo test --workspace
cargo build --release
```

The release executable is built at `target\release\clipbucket.exe`.

To pack an MSIX package (requires Windows 10/11 SDK with `makeappx.exe`):

```powershell
.\packaging\msix\build-msix.ps1
```

---

## Links & License

- **Website:** [https://nerveandnode.dev/clip-bucket](https://nerveandnode.dev/clip-bucket)
- **Issues:** [https://github.com/mkgn/ClipBucket/issues](https://github.com/mkgn/ClipBucket/issues)
- **License:** [MIT](LICENSE) © 2026 Nerve and Node
