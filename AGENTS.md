# Repository Guidelines

## Project Structure & Module Organization

`realread` is a Rust 2024 TUI text-to-speech reader. Core code lives in `src/`.
`src/main.rs` owns terminal setup, shutdown, and the async event loop. `src/lib.rs`
exports the module set for tests and reuse. Use `src/app.rs` for application
state and playback flow, `src/ui.rs` for Ratatui rendering, `src/event.rs` for
keyboard and terminal input, `src/tts.rs` for Piper catalog/download/playback
logic, `src/lang.rs` for language detection helpers, and `src/config.rs` for
settings. There is no separate `tests/` directory today; unit tests live beside
the code they cover.

## Build, Test, and Development Commands

- `cargo build` compiles the crate and catches type errors.
- `cargo run` starts the TUI locally. Runtime use requires Piper; install it or
  set `PIPER_BIN` to the binary path.
- `cargo test` runs the inline unit tests, currently covering language and TTS
  helper behavior.
- `cargo fmt --all` formats the full workspace before committing.
- `cargo clippy --all-targets --all-features` checks for common Rust issues.

## Coding Style & Naming Conventions

Follow standard rustfmt output with 4-space indentation. Use `snake_case` for
modules, functions, variables, and test names; use `UpperCamelCase` for types
such as `Settings` and `Voice`. Keep module responsibilities narrow: terminal
I/O belongs in `main.rs` or `event.rs`, visual layout in `ui.rs`, and external
TTS/process work in `tts.rs`. Prefer `anyhow::Result` for fallible application
paths, matching the existing code.

## Testing Guidelines

Place fast unit tests in a `mod tests` block in the module under test. Name tests
after the behavior, for example `detects_english_text` or `maps_piper_language`.
Avoid tests that require live audio, downloaded models, or network access unless
they are explicitly isolated. Use environment variables such as `PIPER_BIN` and
`PIPER_MODELS_DIR` when manually testing alternate Piper installations.

## Commit & Pull Request Guidelines

Recent history uses short, lowercase, imperative-style summaries, for example
`remove bifrost` and `support for automatically playing out the voices`. Keep the
first line concise and focused on user-visible behavior or the affected area.
Pull requests should describe the change, list validation commands run, link any
related issue, and include screenshots or terminal notes when the TUI behavior
changes.

## Security & Configuration Tips

Do not commit downloaded Piper models, generated audio, local caches, or machine
specific binary paths. Keep runtime configuration in environment variables rather
than hardcoded paths.
