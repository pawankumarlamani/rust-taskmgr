use ratatui::{
    layout::{Alignment, Constraint, Direction, Layout, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Borders, Gauge, Paragraph},
    Frame,
};

use crate::app::App;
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

pub fn draw(frame: &mut Frame, app: &App) {
    let area = frame.area();
    frame.render_widget(background_block(), area);

    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(3),    // Header
            Constraint::Length(5),    // Total CPU
            Constraint::Min(8),       // Per-core CPU
            Constraint::Length(5),    // RAM
            Constraint::Length(5),    // Swap
            Constraint::Length(2),    // Footer
        ])
        .margin(1)
        .split(area);

    draw_header(frame, chunks[0]);
    draw_total_cpu(frame, chunks[1], &app.metrics);
    draw_per_core_cpu(frame, chunks[2], &app.metrics);
    draw_memory(frame, chunks[3], &app.metrics, "RAM", ACCENT_CYAN);
    draw_memory(frame, chunks[4], &app.metrics, "Swap", ACCENT_PURPLE);
    draw_footer(frame, chunks[5]);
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

fn draw_header(frame: &mut Frame, area: Rect) {
    let title = Paragraph::new("rust-taskmgr")
        .style(Style::default().fg(ACCENT_GREEN).add_modifier(Modifier::BOLD).bg(DARK_BG))
        .alignment(Alignment::Center)
        .block(Block::default().borders(Borders::NONE).style(Style::default().bg(DARK_BG)));
    frame.render_widget(title, area);
}

fn draw_total_cpu(frame: &mut Frame, area: Rect, metrics: &Metrics) {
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

fn draw_per_core_cpu(frame: &mut Frame, area: Rect, metrics: &Metrics) {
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

    let core_count = metrics.per_core_usage.len();
    let display_count = core_count.min(inner.height.saturating_sub(1) as usize);

    let core_chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints(vec![Constraint::Length(1); display_count])
        .split(inner);

    for (i, &usage) in metrics.per_core_usage.iter().take(display_count).enumerate() {
        let clamped = usage.clamp(0.0, 100.0);
        let color = if clamped > 80.0 { ACCENT_RED } else if clamped > 50.0 { ACCENT_ORANGE } else { ACCENT_GREEN };

        let gauge = Gauge::default()
            .gauge_style(Style::default().fg(color).bg(PANEL_BG))
            .label(Span::styled(
                format!("C{:<2} {:>5.1}%", i, clamped),
                Style::default().fg(FG).bg(PANEL_BG),
            ))
            .ratio((clamped / 100.0) as f64)
            .block(Block::default().borders(Borders::NONE).style(Style::default().bg(PANEL_BG)));
        frame.render_widget(gauge, core_chunks[i]);
    }
}

fn draw_memory(frame: &mut Frame, area: Rect, metrics: &Metrics, label: &'static str, accent: Color) {
    let block = panel_block(label);
    let inner = block.inner(area);
    frame.render_widget(block, area);

    let (used, total, percent) = match label {
        "RAM" => (metrics.used_memory, metrics.total_memory, metrics.memory_usage_percent()),
        "Swap" => (metrics.used_swap, metrics.total_swap, metrics.swap_usage_percent()),
        _ => (0, 0, 0.0),
    };

    let used_gib = used as f64 / 1024.0 / 1024.0 / 1024.0;
    let total_gib = total as f64 / 1024.0 / 1024.0 / 1024.0;

    let gauge = Gauge::default()
        .gauge_style(Style::default().fg(accent).bg(PANEL_BG))
        .label(format!("{:.2} / {:.2} GiB ({:.1}%)", used_gib, total_gib, percent))
        .ratio((percent.clamp(0.0, 100.0) / 100.0) as f64)
        .block(Block::default().borders(Borders::NONE).style(Style::default().bg(PANEL_BG)));
    frame.render_widget(gauge, inner);
}

fn draw_footer(frame: &mut Frame, area: Rect) {
    let footer = Paragraph::new("Press 'q' or 'Esc' to quit")
        .style(Style::default().fg(MUTED).bg(DARK_BG))
        .alignment(Alignment::Center)
        .block(Block::default().borders(Borders::NONE).style(Style::default().bg(DARK_BG)));
    frame.render_widget(footer, area);
}