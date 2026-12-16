# Handcraft

A private, offline writing assistant for any app's text box.

## Features
- **Fix**, **Rewrite** by instruction, and **Improve prompt** powered by local GGUF models via `llama.cpp`.
- **Non-English safety:** Non-English text (including Hinglish and Devanagari) is left untouched by Fix.
- **Encrypted local cache:** Identical requests return instantly from an encrypted SQLite cache.
- **Model manager:** Resumable, SHA-256-verified downloads, local GGUF import, and hardware-based recommendations.

## Privacy
- All inference runs locally on your machine.
- The only network activity is model downloads you explicitly start (via OS `curl`).
- Password fields are never read, and the clipboard is restored after replacement.

## Usage
- Press `Ctrl+Alt+Space` in any text box to open the popup.
- Windows SmartScreen (unsigned v1): click **More info** -> **Run anyway**.
