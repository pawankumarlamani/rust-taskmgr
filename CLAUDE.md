# rust-taskmgr

A lightweight Windows Task Manager TUI built in Rust with `ratatui`, `crossterm`, and `sysinfo`.

## Verification Commands
- Typecheck: `cargo check`
- Lint: `cargo clippy -- -D warnings`
- Test: `cargo test`
- Run: `cargo run`

## Architecture & Git Rules
- Separate code into `src/metrics.rs` (system polling), `src/app.rs` (state & keybindings), and `src/ui.rs` (ratatui rendering).
- Target Windows Terminal / PowerShell compatibility; always restore terminal state cleanly on exit or panic.
- Run `cargo check` and `cargo clippy -- -D warnings` after every change and fix all warnings before finishing.
- Use Conventional Commits (`feat:`, `fix:`, `refactor:`). Never run `git push` until I explicitly confirm.
