# realread

A fully-local TUI text-to-speech reader powered by [Piper](https://github.com/rhasspy/piper).

Paste or type text in any language, and realread speaks it aloud — no cloud, no
telemetry, no network needed after voice models are downloaded.

![License: GPL-3.0](https://img.shields.io/badge/license-GPL--3.0-blue)

## Features

- **Fully local** — TTS runs via Piper on your machine; no audio leaves your device
- **Language auto-detection** — detects the input language and picks a matching voice
- **Voice catalog** — browse and download Piper voices from Hugging Face right inside the TUI
- **Playback controls** — play/pause, stop, volume, and speed adjustment
- **Progress bars** — visual download and synthesis progress
- **Cross-platform** — runs on macOS, Linux, and Windows (wherever Piper runs)

## Requirements

- [Rust](https://www.rust-lang.org/tools/install) (edition 2024, stable or newer)
- [Piper](https://github.com/rhasspy/piper) — the TTS engine binary
  - macOS: `brew install piper`
  - Linux: `pip3 install piper-tts` or build from source
  - Or set `PIPER_BIN` to the path of your `piper` binary

## Installation

```bash
git clone https://github.com/foundev/realread.git
cd realread
cargo build --release
```

The binary is at `target/release/realread`.

## Usage

```bash
cargo run
```

### Key bindings

| Key              | Action                    |
|------------------|---------------------------|
| Type / paste     | Enter text                |
| `Ctrl+Enter`     | Speak text                |
| `Ctrl+P`         | Play / Pause              |
| `Ctrl+S`         | Stop                      |
| `Ctrl+V`         | Voice menu                |
| `Ctrl+[` / `Ctrl+]` | Volume down / up       |
| `Ctrl+-` / `Ctrl+=` | Speed down / up         |
| `Ctrl+Q`         | Quit                      |

All shortcuts also have F-key equivalents (F1–F10).

## Configuration

realread uses environment variables for setup:

| Variable            | Purpose                            | Default                                      |
|---------------------|------------------------------------|----------------------------------------------|
| `PIPER_BIN`         | Path to the `piper` binary         | auto-detect (`brew`/`$HOME/.local/bin/piper`) |
| `PIPER_MODELS_DIR`  | Where to store downloaded voices   | `$HOME/.local/share/piper-tts`               |

Voice models are downloaded on demand from
[rhasspy/piper-voices](https://huggingface.co/rhasspy/piper-voices) on
Hugging Face and cached locally.

## Project structure

```
src/
├── main.rs      # Terminal setup, event loop
├── lib.rs       # Module re-exports
├── app.rs       # Application state and playback flow
├── ui.rs        # Ratatui rendering (text area, controls, voice menu)
├── event.rs     # Keyboard and terminal input handling
├── tts.rs       # Piper catalog, download, synthesis, WAV encoding
├── lang.rs      # Language detection (whatlang)
├── config.rs    # Settings struct
└── player.rs    # Audio playback (rodio)
```

## Development

```bash
cargo build                    # compile
cargo run                      # launch the TUI
cargo test                     # run unit tests
cargo fmt --all                # format code
cargo clippy --all-targets     # lint
```

Unit tests live alongside the code in `mod tests` blocks.

## License

[GPL-3.0](LICENSE)