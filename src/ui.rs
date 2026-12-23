use ratatui::{
    layout::{Alignment, Constraint, Direction, Layout, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Borders, Clear, Gauge, Paragraph, Row, Table},
    Frame,
};

use crate::app::{App, PortSortColumn, SortColumn, ViewTab};
use crate::metrics::Metrics;

const DARK_BG: Color = Color::Rgb(0x1e, 0x1e, 0x2e);
const PANEL_BG: Color = Color::Rgb(0x28, 0x2a, 0x36);
const FG: Color = Color::Rgb(0xf8, 0xf8, 0xf2);
const MUTED: Color = Color::Rgb(0x62, 0x72, 0xa4);
const ACCENT_CYAN: Color = Color::Rgb(0x8b, 0xe9, 0xfd);
const ACCENT_GREEN: Color = Color::Rgb(0x50, 0xfa, 0x7b);
const ACCENT_ORANGE: Color = Color::Rgb(0xff, 0xb8, 0x6c);
const ACCENT_RED: Color = Color::Rgb(0xff, 0x55, 0x55);
const ACCENT_PURPLE: Color = Color::Rgb(0xbd, 0x93, 0xf9);
const SELECTED_BG: Color = Color::Rgb(0x44, 0x47, 0x5a);
const SEARCH_BG: Color = Color::Rgb(0x3a, 0x3c, 0x4e);

pub fn draw(frame: &mut Frame, app: &App) {
    let area = frame.area();
    frame.render_widget(background_block(), area);

    // Main vertical split: tabs, system metrics, table, footer
    let main_chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(1),    // Tab bar
            Constraint::Length(6),    // System metrics (compact: header + 1 row for gauges + 2 rows for per-core grid)
            Constraint::Min(6),       // Process/Port table
            Constraint::Length(2),    // Footer
        ])
        .margin(1)
        .split(area);

    draw_tab_bar(frame, app, main_chunks[0]);
    draw_system_metrics(frame, app, main_chunks[1]);
    match app.current_tab {
        ViewTab::Processes => draw_process_table(frame, app, main_chunks[2]),
        ViewTab::Ports => draw_port_table(frame, app, main_chunks[2]),
    }
    draw_footer(frame, app, main_chunks[3]);

    // Render kill confirmation modal on top
    if app.pending_kill.is_some() {
        draw_kill_confirmation_modal(frame, app, area);
    }
}

fn background_block() -> Block<'static> {
    Block::default()
        .style(Style::default().bg(DARK_BG))
        .borders(Borders::NONE)
}

fn panel_block(title: &'static str) -> Block<'static> {
    Block::default()
        .title(Line::from(title).style(Style::default().fg(ACCENT_CYAN).add_modifier(Modifier::BOLD)))
        .borders(Borders::ALL)
        .border_style(Style::default().fg(MUTED))
        .style(Style::default().bg(PANEL_BG))
}

fn draw_tab_bar(frame: &mut Frame, app: &App, area: Rect) {
    let tabs = [
        ("[1] Processes", app.current_tab == ViewTab::Processes),
        ("[2] Ports", app.current_tab == ViewTab::Ports),
    ];

    let tab_chunks = Layout::default()
        .direction(Direction::Horizontal)
        .constraints(tabs.iter().map(|_| Constraint::Percentage(100 / tabs.len() as u16)).collect::<Vec<_>>())
        .split(area);

    for (i, (label, active)) in tabs.iter().enumerate() {
        let style = if *active {
            Style::default().fg(ACCENT_GREEN).bg(PANEL_BG).add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(MUTED).bg(DARK_BG)
        };

        let tab = Paragraph::new(*label)
            .style(style)
            .alignment(Alignment::Center)
            .block(
                Block::default()
                    .borders(Borders::BOTTOM)
                    .border_style(Style::default().fg(if *active { ACCENT_GREEN } else { MUTED }))
                    .style(Style::default().bg(if *active { PANEL_BG } else { DARK_BG }))
            );
        frame.render_widget(tab, tab_chunks[i]);
    }
}

fn draw_system_metrics(frame: &mut Frame, app: &App, area: Rect) {
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(1),    // Header
            Constraint::Length(3),    // Horizontal bar: Total CPU | RAM | Swap | GPU
            Constraint::Length(2),    // Per-core CPU grid (2 rows max, 4 cores per row)
        ])
        .split(area);

    draw_header(frame, chunks[0]);
    draw_horizontal_gauges(frame, app, chunks[1]);
    draw_per_core_cpu_grid(frame, chunks[2], &app.metrics);
}

fn draw_header(frame: &mut Frame, area: Rect) {
    let title = Paragraph::new("rust-taskmgr")
        .style(Style::default().fg(ACCENT_GREEN).add_modifier(Modifier::BOLD).bg(DARK_BG))
        .alignment(Alignment::Center)
        .block(Block::default().borders(Borders::NONE).style(Style::default().bg(DARK_BG)));
    frame.render_widget(title, area);
}

fn draw_horizontal_gauges(frame: &mut Frame, app: &App, area: Rect) {
    let gpu_available = app.metrics.gpu.is_some();
    let gauge_count = if gpu_available { 4 } else { 3 };
    let percentage = 100 / gauge_count;

    let mut constraints = vec![
        Constraint::Percentage(percentage), // Total CPU
        Constraint::Percentage(percentage), // RAM
        Constraint::Percentage(percentage), // Swap
    ];
    if gpu_available {
        constraints.push(Constraint::Percentage(percentage)); // GPU
    }

    let gauge_chunks = Layout::default()
        .direction(Direction::Horizontal)
        .constraints(constraints)
        .split(area);

    let mut idx = 0;
    draw_total_cpu_gauge(frame, gauge_chunks[idx], &app.metrics);
    idx += 1;
    draw_ram_gauge(frame, gauge_chunks[idx], &app.metrics);
    idx += 1;
    draw_swap_gauge(frame, gauge_chunks[idx], &app.metrics);
    idx += 1;
    if gpu_available {
        draw_gpu_gauge(frame, gauge_chunks[idx], &app.metrics);
    }
}

fn draw_total_cpu_gauge(frame: &mut Frame, area: Rect, metrics: &Metrics) {
    let block = panel_block("Total CPU");
    let inner = block.inner(area);
    frame.render_widget(block, area);

    let cpu_percent = metrics.total_cpu_usage.clamp(0.0, 100.0);
    let gauge = Gauge::default()
        .gauge_style(Style::default().fg(ACCENT_GREEN).bg(PANEL_BG))
        .label(format!("{:.1}%", cpu_percent))
        .ratio((cpu_percent / 100.0) as f64)
        .block(Block::default().borders(Borders::NONE).style(Style::default().bg(PANEL_BG)));
    frame.render_widget(gauge, inner);
}

fn draw_ram_gauge(frame: &mut Frame, area: Rect, metrics: &Metrics) {
    let block = panel_block("RAM");
    let inner = block.inner(area);
    frame.render_widget(block, area);

    let used = metrics.used_memory as f64;
    let total = metrics.total_memory as f64;
    let percent = metrics.memory_usage_percent();

    let used_mib = used / (1024.0 * 1024.0);
    let total_mib = total / (1024.0 * 1024.0);

    let gauge = Gauge::default()
        .gauge_style(Style::default().fg(ACCENT_CYAN).bg(PANEL_BG))
        .label(format!("{:.1} / {:.1} MiB ({:.1}%)", used_mib, total_mib, percent))
        .ratio((percent.clamp(0.0, 100.0) / 100.0) as f64)
        .block(Block::default().borders(Borders::NONE).style(Style::default().bg(PANEL_BG)));
    frame.render_widget(gauge, inner);
}

fn draw_swap_gauge(frame: &mut Frame, area: Rect, metrics: &Metrics) {
    let block = panel_block("Swap");
    let inner = block.inner(area);
    frame.render_widget(block, area);

    let used = metrics.used_swap as f64;
    let total = metrics.total_swap as f64;
    let percent = metrics.swap_usage_percent();

    let used_mib = used / (1024.0 * 1024.0);
    let total_mib = total / (1024.0 * 1024.0);

    let gauge = Gauge::default()
        .gauge_style(Style::default().fg(ACCENT_PURPLE).bg(PANEL_BG))
        .label(format!("{:.1} / {:.1} MiB ({:.1}%)", used_mib, total_mib, percent))
        .ratio((percent.clamp(0.0, 100.0) / 100.0) as f64)
        .block(Block::default().borders(Borders::NONE).style(Style::default().bg(PANEL_BG)));
    frame.render_widget(gauge, inner);
}

fn draw_gpu_gauge(frame: &mut Frame, area: Rect, metrics: &Metrics) {
    let Some(gpu) = &metrics.gpu else { return };

    let block = panel_block("GPU");
    let inner = block.inner(area);
    frame.render_widget(block, area);

    let gpu_percent = gpu.gpu_utilization.clamp(0.0, 100.0);
    let vram_percent = if gpu.vram_total_mib > 0.0 {
        (gpu.vram_used_mib / gpu.vram_total_mib * 100.0).clamp(0.0, 100.0)
    } else {
        0.0
    };

    // Use GPU utilization as the main gauge, show VRAM and temp in label
    let label = format!(
        "{} | GPU {:.1}% | VRAM {:.0}/{:.0} MiB ({:.1}%) | {:.0}°C",
        gpu.name, gpu_percent, gpu.vram_used_mib, gpu.vram_total_mib, vram_percent, gpu.temperature_c
    );

    let color = if gpu_percent > 80.0 { ACCENT_RED } else if gpu_percent > 50.0 { ACCENT_ORANGE } else { ACCENT_GREEN };

    let gauge = Gauge::default()
        .gauge_style(Style::default().fg(color).bg(PANEL_BG))
        .label(label)
        .ratio((gpu_percent / 100.0) as f64)
        .block(Block::default().borders(Borders::NONE).style(Style::default().bg(PANEL_BG)));
    frame.render_widget(gauge, inner);
}

fn draw_per_core_cpu_grid(frame: &mut Frame, area: Rect, metrics: &Metrics) {
    let block = panel_block("Per-Core CPU");
    let inner = block.inner(area);
    frame.render_widget(block, area);

    if metrics.per_core_usage.is_empty() {
        let msg = Paragraph::new("No CPU data available")
            .style(Style::default().fg(MUTED).bg(PANEL_BG))
            .alignment(Alignment::Center);
        frame.render_widget(msg, inner);
        return;
    }

    // 4 cores per row, max 2 rows = 8 cores displayed
    let cores_per_row = 4;
    let max_rows = 2;
    let core_count = metrics.per_core_usage.len();
    let display_count = core_count.min(cores_per_row * max_rows);

    let row_chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints(vec![Constraint::Length(1); max_rows])
        .split(inner);

    for row_idx in 0..max_rows {
        let start = row_idx * cores_per_row;
        if start >= display_count {
            break;
        }
        let end = (start + cores_per_row).min(display_count);
        let row_cores = &metrics.per_core_usage[start..end];

        let col_chunks = Layout::default()
            .direction(Direction::Horizontal)
            .constraints(vec![Constraint::Percentage(100 / cores_per_row as u16); row_cores.len()])
            .split(row_chunks[row_idx]);

        for (col_idx, &usage) in row_cores.iter().enumerate() {
            let core_idx = start + col_idx;
            let clamped = usage.clamp(0.0, 100.0);
            let color = if clamped > 80.0 { ACCENT_RED } else if clamped > 50.0 { ACCENT_ORANGE } else { ACCENT_GREEN };

            // Compact inline bar: "C0 [██░░] 12.5%"
            let bar_width = 8;
            let filled = ((clamped / 100.0) * bar_width as f32).round() as usize;
            let bar = "█".repeat(filled) + &"░".repeat(bar_width - filled);
            let label = format!("C{:<2} [{}] {:>5.1}%", core_idx, bar, clamped);

            let paragraph = Paragraph::new(label)
                .style(Style::default().fg(color).bg(PANEL_BG))
                .block(Block::default().borders(Borders::NONE).style(Style::default().bg(PANEL_BG)))
                .alignment(Alignment::Left);
            frame.render_widget(paragraph, col_chunks[col_idx]);
        }
    }
}

fn draw_process_table(frame: &mut Frame, app: &App, area: Rect) {
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(if app.search_mode || !app.search_query.is_empty() { 3 } else { 0 }),
            Constraint::Min(5),
        ])
        .split(area);

    // Search bar
    if app.search_mode || !app.search_query.is_empty() {
        draw_search_bar(frame, app, chunks[0]);
    }

    // Process table
    draw_table(frame, app, chunks[1]);
}

fn draw_port_table(frame: &mut Frame, app: &App, area: Rect) {
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(if app.search_mode || !app.search_query.is_empty() { 3 } else { 0 }),
            Constraint::Min(5),
        ])
        .split(area);

    // Search bar
    if app.search_mode || !app.search_query.is_empty() {
        draw_search_bar(frame, app, chunks[0]);
    }

    // Port table
    draw_port_table_inner(frame, app, chunks[1]);
}

fn draw_search_bar(frame: &mut Frame, app: &App, area: Rect) {
    let block = Block::default()
        .title(Line::from(" Search (Esc to clear, Enter to keep filter) ").style(Style::default().fg(ACCENT_CYAN).add_modifier(Modifier::BOLD)))
        .borders(Borders::ALL)
        .border_style(Style::default().fg(if app.search_mode { ACCENT_GREEN } else { MUTED }))
        .style(Style::default().bg(SEARCH_BG));

    let inner = block.inner(area);
    frame.render_widget(block, area);

    let prefix = if app.search_mode { "/ " } else { "Filter: " };
    let search_text = format!("{}{}", prefix, app.search_query);
    let cursor_pos = if app.search_mode { prefix.len() + app.search_query.len() } else { 0 };

    let paragraph = Paragraph::new(search_text)
        .style(Style::default().fg(FG).bg(SEARCH_BG))
        .block(Block::default().borders(Borders::NONE).style(Style::default().bg(SEARCH_BG)));

    frame.render_widget(paragraph, inner);

    if app.search_mode {
        frame.set_cursor_position((
            inner.x + cursor_pos as u16,
            inner.y,
        ));
    }
}

fn draw_table(frame: &mut Frame, app: &App, area: Rect) {
    let block = panel_block("Processes");
    let inner = block.inner(area);
    frame.render_widget(block, area);

    if app.filtered_processes.is_empty() {
        let msg = Paragraph::new("No processes found")
            .style(Style::default().fg(MUTED).bg(PANEL_BG))
            .alignment(Alignment::Center);
        frame.render_widget(msg, inner);
        return;
    }

    // Header row with sort indicators
    let header_cells = ["PID", "Name", "CPU%", "Memory (MiB)"]
        .iter()
        .enumerate()
        .map(|(i, &title)| {
            let sort_column = match i {
                0 => SortColumn::Pid,
                1 => SortColumn::Name,
                2 => SortColumn::Cpu,
                3 => SortColumn::Memory,
                _ => return Span::styled(title, Style::default().fg(ACCENT_CYAN).add_modifier(Modifier::BOLD)),
            };
            let is_active = app.sort_column == sort_column;
            let indicator = if is_active {
                if app.sort_ascending { " ▲" } else { " ▼" }
            } else {
                ""
            };
            Span::styled(
                format!("{}{}", title, indicator),
                Style::default()
                    .fg(if is_active { ACCENT_GREEN } else { ACCENT_CYAN })
                    .add_modifier(Modifier::BOLD),
            )
        })
        .collect::<Vec<_>>();

    let header = Row::new(header_cells)
        .style(Style::default().fg(ACCENT_CYAN).add_modifier(Modifier::BOLD))
        .height(1);

    // Data rows
    let rows: Vec<Row> = app
        .filtered_processes
        .iter()
        .enumerate()
        .map(|(i, p)| {
            let style = if app.process_table_state.selected() == Some(i) {
                Style::default().fg(FG).bg(SELECTED_BG).add_modifier(Modifier::BOLD)
            } else if i % 2 == 0 {
                Style::default().fg(FG).bg(PANEL_BG)
            } else {
                Style::default().fg(FG).bg(Color::Rgb(0x2d, 0x2f, 0x3e))
            };

            Row::new(vec![
                Span::styled(p.pid.to_string(), style),
                Span::styled(p.name.clone(), style),
                Span::styled(format!("{:.1}", p.cpu_usage), style),
                Span::styled(format!("{:.1}", p.memory_mib), style),
            ])
            .style(style)
            .height(1)
        })
        .collect();

    let widths = [
        Constraint::Length(8),   // PID
        Constraint::Min(20),     // Name
        Constraint::Length(8),   // CPU%
        Constraint::Length(12),  // Memory (MiB)
    ];

    let table = Table::new(rows, widths)
        .header(header)
        .block(Block::default().borders(Borders::NONE).style(Style::default().bg(PANEL_BG)))
        .row_highlight_style(Style::default().bg(SELECTED_BG).add_modifier(Modifier::BOLD))
        .column_spacing(1);

    frame.render_stateful_widget(table, inner, &mut app.process_table_state.clone());
}

fn draw_port_table_inner(frame: &mut Frame, app: &App, area: Rect) {
    let block = panel_block("Listening Ports");
    let inner = block.inner(area);
    frame.render_widget(block, area);

    if app.filtered_ports.is_empty() {
        let msg = Paragraph::new("No listening ports found")
            .style(Style::default().fg(MUTED).bg(PANEL_BG))
            .alignment(Alignment::Center);
        frame.render_widget(msg, inner);
        return;
    }

    // Header row with sort indicators
    let header_cells = ["Port", "Protocol", "Local Address", "PID", "Process Name"]
        .iter()
        .enumerate()
        .map(|(i, &title)| {
            let sort_column = match i {
                0 => PortSortColumn::Port,
                1 => PortSortColumn::Protocol,
                2 => PortSortColumn::LocalAddress,
                3 => PortSortColumn::Pid,
                4 => PortSortColumn::ProcessName,
                _ => return Span::styled(title, Style::default().fg(ACCENT_CYAN).add_modifier(Modifier::BOLD)),
            };
            let is_active = app.port_sort_column == sort_column;
            let indicator = if is_active {
                if app.port_sort_ascending { " ▲" } else { " ▼" }
            } else {
                ""
            };
            Span::styled(
                format!("{}{}", title, indicator),
                Style::default()
                    .fg(if is_active { ACCENT_GREEN } else { ACCENT_CYAN })
                    .add_modifier(Modifier::BOLD),
            )
        })
        .collect::<Vec<_>>();

    let header = Row::new(header_cells)
        .style(Style::default().fg(ACCENT_CYAN).add_modifier(Modifier::BOLD))
        .height(1);

    // Data rows
    let rows: Vec<Row> = app
        .filtered_ports
        .iter()
        .enumerate()
        .map(|(i, p)| {
            let style = if app.port_table_state.selected() == Some(i) {
                Style::default().fg(FG).bg(SELECTED_BG).add_modifier(Modifier::BOLD)
            } else if i % 2 == 0 {
                Style::default().fg(FG).bg(PANEL_BG)
            } else {
                Style::default().fg(FG).bg(Color::Rgb(0x2d, 0x2f, 0x3e))
            };

            Row::new(vec![
                Span::styled(p.port.to_string(), style),
                Span::styled(p.protocol.to_string(), style),
                Span::styled(p.local_address.clone(), style),
                Span::styled(p.pid.to_string(), style),
                Span::styled(p.process_name.clone(), style),
            ])
            .style(style)
            .height(1)
        })
        .collect();

    let widths = [
        Constraint::Length(8),   // Port
        Constraint::Length(10),  // Protocol
        Constraint::Min(20),     // Local Address
        Constraint::Length(8),   // PID
        Constraint::Min(20),     // Process Name
    ];

    let table = Table::new(rows, widths)
        .header(header)
        .block(Block::default().borders(Borders::NONE).style(Style::default().bg(PANEL_BG)))
        .row_highlight_style(Style::default().bg(SELECTED_BG).add_modifier(Modifier::BOLD))
        .column_spacing(1);

    frame.render_stateful_widget(table, inner, &mut app.port_table_state.clone());
}

fn draw_footer(frame: &mut Frame, app: &App, area: Rect) {
    // Show notification if active, otherwise keybinding hints
    let (text, color) = if let Some((notification, _)) = &app.notification {
        (notification.to_string(), notification.color())
    } else if app.search_mode {
        ("Type to filter | Enter: keep filter | Esc: clear filter | q: type 'q'".to_string(), MUTED)
    } else {
        match app.current_tab {
            ViewTab::Processes => (
                "Tab: View | ↑/k ↓/j: Navigate | PgUp/PgDown: Page | Home/End: Jump | c/m/p/n: Sort | /: Search | k: Kill | q/Esc: Quit".to_string(),
                MUTED
            ),
            ViewTab::Ports => (
                "Tab: View | ↑/k ↓/j: Navigate | PgUp/PgDown: Page | Home/End: Jump | p/o/a/i/n: Sort | /: Search | k: Kill | q/Esc: Quit".to_string(),
                MUTED
            ),
        }
    };

    let footer = Paragraph::new(text)
        .style(Style::default().fg(color).bg(DARK_BG))
        .alignment(Alignment::Center)
        .block(Block::default().borders(Borders::NONE).style(Style::default().bg(DARK_BG)));
    frame.render_widget(footer, area);
}

fn draw_kill_confirmation_modal(frame: &mut Frame, app: &App, area: Rect) {
    if let Some(pending) = &app.pending_kill {
        // Clear the area first so underlying text doesn't bleed through
        frame.render_widget(Clear, area);

        // Create a centered popup area (60% width, 7 lines height)
        let popup_width = (area.width as f32 * 0.6) as u16;
        let popup_height = 7;
        let popup_area = Rect {
            x: area.x + (area.width.saturating_sub(popup_width)) / 2,
            y: area.y + (area.height.saturating_sub(popup_height)) / 2,
            width: popup_width.min(area.width),
            height: popup_height.min(area.height),
        };

        let block = Block::default()
            .title(Line::from(" Confirm Kill ").style(Style::default().fg(ACCENT_RED).add_modifier(Modifier::BOLD)))
            .borders(Borders::ALL)
            .border_style(Style::default().fg(ACCENT_RED))
            .style(Style::default().bg(PANEL_BG));

        let inner = block.inner(popup_area);
        frame.render_widget(block, popup_area);

        // Content inside the modal
        let content_chunks = Layout::default()
            .direction(Direction::Vertical)
            .constraints([
                Constraint::Length(1), // Empty line
                Constraint::Length(1), // Process name and PID
                Constraint::Length(1), // Empty line
                Constraint::Length(1), // Action hint
                Constraint::Length(1), // Keybindings
            ])
            .split(inner);

        // Process info line
        let proc_text = format!("  Kill {} (PID {})?", pending.name, pending.pid);
        let proc_paragraph = Paragraph::new(proc_text)
            .style(Style::default().fg(FG).bg(PANEL_BG))
            .alignment(Alignment::Center);
        frame.render_widget(proc_paragraph, content_chunks[1]);

        // Action hint
        let hint_text = "  This action cannot be undone.";
        let hint_paragraph = Paragraph::new(hint_text)
            .style(Style::default().fg(MUTED).bg(PANEL_BG))
            .alignment(Alignment::Center);
        frame.render_widget(hint_paragraph, content_chunks[3]);

        // Keybindings
        let keys_text = "  [y] Confirm    [n] Cancel    [Enter] Confirm    [Esc] Cancel";
        let keys_paragraph = Paragraph::new(keys_text)
            .style(Style::default().fg(ACCENT_CYAN).bg(PANEL_BG).add_modifier(Modifier::BOLD))
            .alignment(Alignment::Center);
        frame.render_widget(keys_paragraph, content_chunks[4]);
    }
}