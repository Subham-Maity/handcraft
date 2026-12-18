# Changelog

All notable changes to Handcraft are documented in this file.

## [2.0.1] - 2026-12-18

### Fixed
- Windows shell and smoke test checks, plus popup layout and quick-fix improvements.

## [0.2.0] - 2026-12-18

### Added
- **Auto mode:** after a short typing pause, the sentence you just wrote is fixed in place on the active engine. Newer typing cancels the request, the text is checked again before it is replaced, and only trustworthy edits are applied; anything bigger appears as a suggestion in the pill.
- A floating glass pill with a stitch motif: rest, checking, waking up, fixed, suggestion, setup and error states, an Undo chip, a draggable and edge-snapping position remembered per monitor, and a quiet fade while you type.
- A dotted-thread stitch drawn under fixed text, and soft synthesized sounds (off with one setting, volume adjustable).
- A first-run setup card: the model recommended for your hardware, or connect an API.
- Real API engine switching: the key is stored in the OS secret vault, connecting frees the local model, and disconnecting deletes the key.
- Settings for auto mode, API opt-in with per-app allow and block lists, sound, accent presets and hiding the pill.
- Shortcuts: `Ctrl+Alt+Z` undo, `Ctrl+Alt+H` hide or show the pill, `Ctrl+Alt+P` pause in the current app, `Tab` to accept a suggestion.
- The release workflow now publishes a GitHub release with the installer, the portable zip and SHA-256 checksums.

### Changed
- Without a model or API, Handcraft says so and offers setup instead of claiming the text looks fine.
- API keys and text are sent to `curl` over stdin, so they never appear in the process list.
- The model catalog is a clean user-facing list.
- The README privacy section now describes the API option honestly.

### Fixed
- The popup no longer shows "No spelling mistakes found" when no engine is available.

## [0.1.0] - 2026-12-16

### Added
- Private, offline writing assistant for Windows, macOS, and Linux.
- Global hotkey (`Ctrl+Alt+Space`) popup with Fix, Rewrite by instruction, and Improve prompt.
- Encrypted local SQLite suggestion cache (XChaCha20-Poly1305 + OS secret vault).
- Model manager with resumable SHA-256-verified downloads, local GGUF import, and hardware-based recommendations.
