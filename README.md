# rust-taskmgr

A lightweight Windows Task Manager TUI built with `ratatui`, `crossterm`, and `sysinfo`.

![rust-taskmgr screenshot](assets/screenshot.png)

## Features

- **Live system metrics** — Total CPU, per-core CPU, RAM, Swap with color-coded gauges
- **Optional NVIDIA GPU telemetry** — GPU utilization, VRAM usage, temperature via NVML (auto-detected)
- **Sortable & fuzzy-filterable process table** — PID, Name, CPU%, Memory (MiB); case-insensitive search on name or PID
- **Listening TCP/UDP ports tab** — Port, Protocol, Local Address, PID, Process Name with sorting on all columns
- **Safe process termination** — Confirmation modal with self-kill guard (prevents killing rust-taskmgr itself)
- **Timed notifications** — Success/error toasts auto-dismiss after 4 seconds

## Keybindings

| Key | Context | Action |
|-----|---------|--------|
| `q` / `Esc` | Global | Quit |
| `Ctrl+C` | Global | Quit |
| `Tab` | Global | Switch tabs (Processes ↔ Ports) |
| `k` | Normal | Open kill confirmation for selected row |
| `↑` / `k` | Normal | Move selection up |
| `↓` / `j` | Normal | Move selection down |
| `PgUp` | Normal | Page up (10 rows) |
| `PgDown` | Normal | Page down (10 rows) |
| `Home` | Normal | Jump to first row |
| `End` | Normal | Jump to last row |
| `c` | Processes tab | Toggle sort by CPU% |
| `m` | Processes tab | Toggle sort by Memory |
| `p` | Processes tab | Toggle sort by PID |
| `n` | Processes tab | Toggle sort by Name |
| `p` | Ports tab | Toggle sort by Port |
| `o` | Ports tab | Toggle sort by Protocol |
| `a` | Ports tab | Toggle sort by Local Address |
| `i` | Ports tab | Toggle sort by PID |
| `n` | Ports tab | Toggle sort by Process Name |
| `/` | Normal | Enter search mode |
| `Esc` | Search mode | Clear filter & exit |
| `Enter` | Search mode | Keep filter & exit |
| `Backspace` | Search mode | Delete character |
| `y` / `Enter` | Kill modal | Confirm kill |
| `n` / `Esc` | Kill modal | Cancel kill |

## Quick Start

### Prerequisites

- **Rust** (stable, MSVC toolchain) — `rustup default stable-x86_64-pc-windows-msvc`
- **Windows 10/11** with Windows Terminal or PowerShell 7+

### Run from source

```bash
cargo run
```

### Install locally

```bash
cargo install --path .
```

After installation, run `rust-taskmgr` from any terminal.

## Tech Stack

| Crate | Purpose |
|-------|---------|
| `ratatui` `0.30` | Terminal UI framework |
| `crossterm` `0.29` | Cross-platform terminal manipulation |
| `sysinfo` `0.40` | System metrics (CPU, memory, processes) |
| `nvml-wrapper` `0.13` | NVIDIA GPU telemetry (optional, auto-detected) |
| `netstat2` `0.11` | Listening TCP/UDP socket enumeration |
| `thiserror` `2.0` | Error handling |

## Architecture

```
src/
├── main.rs       # Entry point, event loop, terminal setup/teardown
├── app.rs        # App state, keybindings, sorting, filtering, kill logic
├── metrics.rs    # System polling (CPU, RAM, Swap, GPU, ports, processes)
└── ui.rs         # Ratatui rendering (gauges, tables, modal, footer)
```

- **Clean terminal restoration** — `crossterm` raw mode + alternate screen enter/exit on start/quit/panic
- **Per-core CPU grid** — Up to 8 cores displayed in a 2×4 compact layout
- **Persistent selection** — Selected PID/port preserved across refreshes and sorts

## Notes

- NVIDIA GPU metrics require an NVIDIA driver with NVML support; the GPU panel hides automatically if unavailable.
- Port enumeration uses `netstat2` and requires no elevated privileges for listening sockets.
- The self-kill guard compares the target PID against `std::process::id()` before issuing a kill.

## License

MIT