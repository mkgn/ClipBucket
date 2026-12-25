# ClipBucket Privacy Policy

**Effective Date:** December 24, 2026

ClipBucket is designed from the ground up as a local-only, zero-telemetry desktop utility. Your clipboard history belongs solely to you and never leaves your device.

---

## 1. Data Stored Locally on Your Device

When ClipBucket is running and clipboard capture is enabled, it reads content you copy to the operating system clipboard (such as text, rich text, images, and file paths) along with the name of the foreground application (used solely for local bucket auto-classification rules).

- **Microsoft Store (MSIX) version:** Stores your configuration (`config.toml`), SQLite database (`clipbucket.db`), and cached binary payloads/thumbnails (`blobs/`) exclusively inside Windows' managed per-user app storage location for the Microsoft Store package. Uninstalling the app removes this local data automatically.
- **Portable (GitHub) version:** Stores `config.toml`, `clipbucket.db`, and `blobs/` in the same folder where you placed `clipbucket.exe`.

## 2. Sensitive Clipboard Protection

Before reading clipboard content, ClipBucket inspects standard Windows clipboard privacy markers:

- `ExcludeClipboardContentFromMonitorProcessing`
- `CanIncludeInClipboardHistory` (when set to `0`)

If either marker indicates sensitive or excluded content (such as entries copied from password managers like KeePass, Bitwarden, or 1Password), ClipBucket immediately skips capture. Such content is never cached in memory, processed, or written to disk.

In addition, ClipBucket applies configurable local secret guardrails (`ignore_processes` and `ignore_regex` in `config.toml`), which by default skip common sensitive patterns such as PEM private keys, GitHub tokens (`ghp_*`), and AWS access key IDs (`AKIA*`).

## 3. Zero Data Collection, Zero Network Activity

- **No Telemetry or Analytics:** ClipBucket does not collect usage metrics, crash reports, device identifiers, or diagnostics.
- **No Network Requests:** ClipBucket makes zero outbound network connections. It does not sync your clipboard to any cloud server, does not phone home, and does not include third-party advertising or tracking SDKs.
- **No Third-Party Sharing:** Because no data is ever transmitted off your device, no data is shared with or sold to third parties.

## 4. User Control and Deletion

You have full control over your locally stored clipboard data at all times:

- **Pause Capture:** Pause or resume clipboard monitoring at any time from the system tray menu.
- **Delete Individual Items:** Press `Delete` on any item in the Paste Deck to remove it immediately (`Ctrl+Z` undoes the last deletion while the deck remains open; orphaned blob and thumbnail files are cleaned up when the Paste Deck closes).
- **Clear History:** Use **Clear Unpinned Items** from the system tray menu, or close ClipBucket and delete `clipbucket.db` and the `blobs/` folder.
- **Uninstall:** Uninstalling the Microsoft Store version removes the application and its virtualized local storage cleanly.

## 5. Contact

- **Website:** [https://nerveandnode.dev/clip-bucket](https://nerveandnode.dev/clip-bucket)

Raise any issues on the official GitHub repository:

- **GitHub:** [https://github.com/mkgn/ClipBucket](https://github.com/mkgn/ClipBucket)
