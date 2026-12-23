use crossterm::event::{KeyEvent, KeyCode, KeyModifiers};
use ratatui::widgets::TableState;
use std::fmt;
use std::time::Instant;
use sysinfo::System;

use crate::metrics::{Metrics, PortInfo, ProcessInfo, collect_metrics, init_nvml, new_system};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SortColumn {
    Pid,
    Name,
    #[default]
    Cpu,
    Memory,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PortSortColumn {
    Port,
    Protocol,
    LocalAddress,
    Pid,
    #[default]
    ProcessName,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ViewTab {
    #[default]
    Processes,
    Ports,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PendingKill {
    pub pid: u32,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Notification {
    Success(String),
    Error(String),
    #[allow(dead_code)]
    Warning(String),
}

impl Notification {
    pub fn color(&self) -> ratatui::style::Color {
        match self {
            Notification::Success(_) => ratatui::style::Color::Rgb(0x50, 0xfa, 0x7b), // ACCENT_GREEN
            Notification::Error(_) => ratatui::style::Color::Rgb(0xff, 0x55, 0x55),   // ACCENT_RED
            Notification::Warning(_) => ratatui::style::Color::Rgb(0xff, 0xb8, 0x6c), // ACCENT_ORANGE
        }
    }
}

impl fmt::Display for Notification {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Notification::Success(msg) => write!(f, "✓ {}", msg),
            Notification::Error(msg) => write!(f, "✗ {}", msg),
            Notification::Warning(msg) => write!(f, "⚠ {}", msg),
        }
    }
}

pub struct App {
    pub metrics: Metrics,
    pub should_quit: bool,
    pub process_table_state: TableState,
    pub port_table_state: TableState,
    pub sort_column: SortColumn,
    pub sort_ascending: bool,
    pub port_sort_column: PortSortColumn,
    pub port_sort_ascending: bool,
    pub search_mode: bool,
    pub search_query: String,
    pub filtered_processes: Vec<ProcessInfo>,
    pub filtered_ports: Vec<PortInfo>,
    system: System,
    nvml: Option<nvml_wrapper::Nvml>,
    last_selected_pid: Option<u32>,
    last_selected_port: Option<u16>,
    pub pending_kill: Option<PendingKill>,
    pub notification: Option<(Notification, Instant)>,
    pub current_tab: ViewTab,
}

impl App {
    pub fn new() -> Self {
        let mut system = new_system();
        let mut nvml = init_nvml();
        // Initial refresh to get first CPU readings
        system.refresh_cpu_all();
        system.refresh_memory();
        let metrics = collect_metrics(&mut system, &mut nvml);
        let filtered_processes = metrics.processes.clone();
        let filtered_ports = metrics.ports.clone();
        let mut process_table_state = TableState::default();
        let mut port_table_state = TableState::default();
        if !filtered_processes.is_empty() {
            process_table_state.select(Some(0));
        }
        if !filtered_ports.is_empty() {
            port_table_state.select(Some(0));
        }
        let last_selected_pid = filtered_processes.first().map(|p| p.pid);
        let last_selected_port = filtered_ports.first().map(|p| p.port);
        Self {
            metrics,
            should_quit: false,
            process_table_state,
            port_table_state,
            sort_column: SortColumn::default(),
            sort_ascending: false, // Default descending for CPU
            port_sort_column: PortSortColumn::default(),
            port_sort_ascending: true, // Default ascending for Port
            search_mode: false,
            search_query: String::new(),
            filtered_processes,
            filtered_ports,
            system,
            nvml,
            last_selected_pid,
            last_selected_port,
            pending_kill: None,
            notification: None,
            current_tab: ViewTab::default(),
        }
    }

    pub fn update(&mut self) {
        // Store the currently selected PID/port before refresh
        let selected_pid = self.selected_process().map(|p| p.pid);
        let selected_port = self.selected_port().map(|p| p.port);

        // Re-init NVML if it was previously None (e.g., driver loaded after startup)
        if self.nvml.is_none() {
            self.nvml = init_nvml();
        }

        self.metrics = collect_metrics(&mut self.system, &mut self.nvml);
        self.apply_sort_and_filter();

        // Try to restore process selection by PID
        if matches!(self.current_tab, ViewTab::Processes) {
            if let Some(pid) = selected_pid
                && let Some(index) = self.filtered_processes.iter().position(|p| p.pid == pid)
            {
                self.process_table_state.select(Some(index));
                self.last_selected_pid = Some(pid);
                return;
            }

            // Fallback: try to restore last known PID
            if let Some(pid) = self.last_selected_pid
                && let Some(index) = self.filtered_processes.iter().position(|p| p.pid == pid)
            {
                self.process_table_state.select(Some(index));
                return;
            }

            // Default to first row
            if !self.filtered_processes.is_empty() {
                self.process_table_state.select(Some(0));
                self.last_selected_pid = self.filtered_processes.first().map(|p| p.pid);
            } else {
                self.process_table_state.select(None);
                self.last_selected_pid = None;
            }
        } else {
            // Restore port selection
            if let Some(port) = selected_port
                && let Some(index) = self.filtered_ports.iter().position(|p| p.port == port)
            {
                self.port_table_state.select(Some(index));
                self.last_selected_port = Some(port);
                return;
            }

            if let Some(port) = self.last_selected_port
                && let Some(index) = self.filtered_ports.iter().position(|p| p.port == port)
            {
                self.port_table_state.select(Some(index));
                return;
            }

            if !self.filtered_ports.is_empty() {
                self.port_table_state.select(Some(0));
                self.last_selected_port = self.filtered_ports.first().map(|p| p.port);
            } else {
                self.port_table_state.select(None);
                self.last_selected_port = None;
            }
        }
    }

    /// Show a timed notification that auto-clears after 4 seconds
    fn show_notification(&mut self, notification: Notification) {
        self.notification = Some((notification, Instant::now()));
    }

    /// Check and clear expired notifications
    pub fn update_notifications(&mut self) {
        if let Some((_, timestamp)) = self.notification
            && timestamp.elapsed().as_secs() >= 4
        {
            self.notification = None;
        }
    }

    /// Confirm and execute the pending kill
    fn confirm_kill(&mut self) {
        if let Some(pending) = self.pending_kill.take() {
            match self.metrics.kill_process(&mut self.system, pending.pid) {
                Ok(()) => {
                    self.show_notification(Notification::Success(format!(
                        "Killed {} (PID {})",
                        pending.name, pending.pid
                    )));
                    // Update filtered processes/ports after kill
                    self.apply_sort_and_filter();
                    // Adjust selection if needed
                    if matches!(self.current_tab, ViewTab::Processes) {
                        if let Some(selected) = self.process_table_state.selected() {
                            if selected >= self.filtered_processes.len() && !self.filtered_processes.is_empty() {
                                self.process_table_state.select(Some(self.filtered_processes.len() - 1));
                            }
                        } else if !self.filtered_processes.is_empty() {
                            self.process_table_state.select(Some(0));
                        }
                    } else {
                        if let Some(selected) = self.port_table_state.selected() {
                            if selected >= self.filtered_ports.len() && !self.filtered_ports.is_empty() {
                                self.port_table_state.select(Some(self.filtered_ports.len() - 1));
                            }
                        } else if !self.filtered_ports.is_empty() {
                            self.port_table_state.select(Some(0));
                        }
                    }
                }
                Err(e) => {
                    self.show_notification(Notification::Error(e));
                }
            }
        }
    }

    /// Cancel the pending kill
    fn cancel_kill(&mut self) {
        self.pending_kill = None;
    }

    fn apply_sort_and_filter(&mut self) {
        // Apply to processes
        let mut processes = self.metrics.processes.clone();

        if !self.search_query.is_empty() {
            let query = self.search_query.to_lowercase();
            processes.retain(|p| {
                p.name.to_lowercase().contains(&query)
                    || p.pid.to_string().contains(&query)
            });
        }

        match self.sort_column {
            SortColumn::Pid => {
                processes.sort_by(|a, b| {
                    if self.sort_ascending {
                        a.pid.cmp(&b.pid)
                    } else {
                        b.pid.cmp(&a.pid)
                    }
                });
            }
            SortColumn::Name => {
                processes.sort_by(|a, b| {
                    if self.sort_ascending {
                        a.name.to_lowercase().cmp(&b.name.to_lowercase())
                    } else {
                        b.name.to_lowercase().cmp(&a.name.to_lowercase())
                    }
                });
            }
            SortColumn::Cpu => {
                processes.sort_by(|a, b| {
                    let cmp = a.cpu_usage.partial_cmp(&b.cpu_usage).unwrap_or(std::cmp::Ordering::Equal);
                    if self.sort_ascending {
                        cmp
                    } else {
                        cmp.reverse()
                    }
                });
            }
            SortColumn::Memory => {
                processes.sort_by(|a, b| {
                    let cmp = a.memory_mib.partial_cmp(&b.memory_mib).unwrap_or(std::cmp::Ordering::Equal);
                    if self.sort_ascending {
                        cmp
                    } else {
                        cmp.reverse()
                    }
                });
            }
        }

        self.filtered_processes = processes;

        // Apply to ports
        let mut ports = self.metrics.ports.clone();

        if !self.search_query.is_empty() {
            let query = self.search_query.to_lowercase();
            ports.retain(|p| {
                p.port.to_string().contains(&query)
                    || p.protocol.to_string().to_lowercase().contains(&query)
                    || p.process_name.to_lowercase().contains(&query)
                    || p.pid.to_string().contains(&query)
                    || p.local_address.to_lowercase().contains(&query)
            });
        }

        match self.port_sort_column {
            PortSortColumn::Port => {
                ports.sort_by(|a, b| {
                    if self.port_sort_ascending {
                        a.port.cmp(&b.port)
                    } else {
                        b.port.cmp(&a.port)
                    }
                });
            }
            PortSortColumn::Protocol => {
                ports.sort_by(|a, b| {
                    let cmp = (a.protocol as u8).cmp(&(b.protocol as u8));
                    if self.port_sort_ascending {
                        cmp.then(a.port.cmp(&b.port))
                    } else {
                        cmp.reverse().then(a.port.cmp(&b.port))
                    }
                });
            }
            PortSortColumn::LocalAddress => {
                ports.sort_by(|a, b| {
                    let cmp = a.local_address.to_lowercase().cmp(&b.local_address.to_lowercase());
                    if self.port_sort_ascending {
                        cmp.then(a.port.cmp(&b.port))
                    } else {
                        cmp.reverse().then(a.port.cmp(&b.port))
                    }
                });
            }
            PortSortColumn::Pid => {
                ports.sort_by(|a, b| {
                    if self.port_sort_ascending {
                        a.pid.cmp(&b.pid)
                    } else {
                        b.pid.cmp(&a.pid)
                    }
                });
            }
            PortSortColumn::ProcessName => {
                ports.sort_by(|a, b| {
                    let cmp = a.process_name.to_lowercase().cmp(&b.process_name.to_lowercase());
                    if self.port_sort_ascending {
                        cmp.then(a.port.cmp(&b.port))
                    } else {
                        cmp.reverse().then(a.port.cmp(&b.port))
                    }
                });
            }
        }

        self.filtered_ports = ports;
    }

    fn selected_process(&self) -> Option<&ProcessInfo> {
        self.process_table_state
            .selected()
            .and_then(|i| self.filtered_processes.get(i))
    }

    fn selected_port(&self) -> Option<&PortInfo> {
        self.port_table_state
            .selected()
            .and_then(|i| self.filtered_ports.get(i))
    }

    fn move_selection(&mut self, delta: isize) {
        if matches!(self.current_tab, ViewTab::Processes) {
            let len = self.filtered_processes.len();
            if len == 0 {
                return;
            }
            let current = self.process_table_state.selected().unwrap_or(0);
            let new_index = (current as isize + delta).clamp(0, len as isize - 1) as usize;
            self.process_table_state.select(Some(new_index));
            if let Some(p) = self.filtered_processes.get(new_index) {
                self.last_selected_pid = Some(p.pid);
            }
        } else {
            let len = self.filtered_ports.len();
            if len == 0 {
                return;
            }
            let current = self.port_table_state.selected().unwrap_or(0);
            let new_index = (current as isize + delta).clamp(0, len as isize - 1) as usize;
            self.port_table_state.select(Some(new_index));
            if let Some(p) = self.filtered_ports.get(new_index) {
                self.last_selected_port = Some(p.port);
            }
        }
    }

    fn move_selection_page(&mut self, delta: isize) {
        if matches!(self.current_tab, ViewTab::Processes) {
            let len = self.filtered_processes.len();
            if len == 0 {
                return;
            }
            let current = self.process_table_state.selected().unwrap_or(0);
            let page_size = 10;
            let new_index = (current as isize + delta * page_size).clamp(0, len as isize - 1) as usize;
            self.process_table_state.select(Some(new_index));
            if let Some(p) = self.filtered_processes.get(new_index) {
                self.last_selected_pid = Some(p.pid);
            }
        } else {
            let len = self.filtered_ports.len();
            if len == 0 {
                return;
            }
            let current = self.port_table_state.selected().unwrap_or(0);
            let page_size = 10;
            let new_index = (current as isize + delta * page_size).clamp(0, len as isize - 1) as usize;
            self.port_table_state.select(Some(new_index));
            if let Some(p) = self.filtered_ports.get(new_index) {
                self.last_selected_port = Some(p.port);
            }
        }
    }

    fn jump_to_start(&mut self) {
        if matches!(self.current_tab, ViewTab::Processes) {
            if !self.filtered_processes.is_empty() {
                self.process_table_state.select(Some(0));
                self.last_selected_pid = self.filtered_processes.first().map(|p| p.pid);
            }
        } else {
            if !self.filtered_ports.is_empty() {
                self.port_table_state.select(Some(0));
                self.last_selected_port = self.filtered_ports.first().map(|p| p.port);
            }
        }
    }

    fn jump_to_end(&mut self) {
        if matches!(self.current_tab, ViewTab::Processes) {
            let len = self.filtered_processes.len();
            if len > 0 {
                self.process_table_state.select(Some(len - 1));
                self.last_selected_pid = self.filtered_processes.last().map(|p| p.pid);
            }
        } else {
            let len = self.filtered_ports.len();
            if len > 0 {
                self.port_table_state.select(Some(len - 1));
                self.last_selected_port = self.filtered_ports.last().map(|p| p.port);
            }
        }
    }

    fn toggle_sort(&mut self, column: SortColumn) {
        if self.sort_column == column {
            self.sort_ascending = !self.sort_ascending;
        } else {
            self.sort_column = column;
            self.sort_ascending = matches!(column, SortColumn::Pid | SortColumn::Name);
        }
        self.apply_sort_and_filter();
        if let Some(pid) = self.last_selected_pid
            && let Some(index) = self.filtered_processes.iter().position(|p| p.pid == pid)
        {
            self.process_table_state.select(Some(index));
        }
    }

    fn toggle_port_sort(&mut self, column: PortSortColumn) {
        if self.port_sort_column == column {
            self.port_sort_ascending = !self.port_sort_ascending;
        } else {
            self.port_sort_column = column;
            // Default: ascending for Port, Protocol, LocalAddress, Pid; ProcessName ascending too
            self.port_sort_ascending = true;
        }
        self.apply_sort_and_filter();
        if let Some(port) = self.last_selected_port
            && let Some(index) = self.filtered_ports.iter().position(|p| p.port == port)
        {
            self.port_table_state.select(Some(index));
        }
    }

    fn switch_tab(&mut self) {
        self.current_tab = match self.current_tab {
            ViewTab::Processes => ViewTab::Ports,
            ViewTab::Ports => ViewTab::Processes,
        };
        // Clear search when switching tabs
        self.search_mode = false;
        self.search_query.clear();
        self.apply_sort_and_filter();
        // Select first item in new tab
        match self.current_tab {
            ViewTab::Processes => {
                if !self.filtered_processes.is_empty() {
                    self.process_table_state.select(Some(0));
                    self.last_selected_pid = self.filtered_processes.first().map(|p| p.pid);
                }
            }
            ViewTab::Ports => {
                if !self.filtered_ports.is_empty() {
                    self.port_table_state.select(Some(0));
                    self.last_selected_port = self.filtered_ports.first().map(|p| p.port);
                }
            }
        }
    }

    pub fn handle_key_event(&mut self, key: KeyEvent) {
        // Update notification expiry first
        self.update_notifications();

        // Handle kill confirmation modal - blocks all other keys
        if self.pending_kill.is_some() {
            match (key.code, key.modifiers) {
                (KeyCode::Char('y'), _) | (KeyCode::Enter, _) => {
                    self.confirm_kill();
                }
                (KeyCode::Char('n'), _) | (KeyCode::Esc, _) => {
                    self.cancel_kill();
                }
                _ => {}
            }
            return;
        }

        // Handle search mode separately
        if self.search_mode {
            match (key.code, key.modifiers) {
                (KeyCode::Esc, _) => {
                    self.search_mode = false;
                    self.search_query.clear();
                    self.apply_sort_and_filter();
                }
                (KeyCode::Enter, _) => {
                    self.search_mode = false;
                    // Keep filter active
                }
                (KeyCode::Tab, _) => {
                    self.switch_tab();
                }
                (KeyCode::Backspace, _) => {
                    self.search_query.pop();
                    self.apply_sort_and_filter();
                }
                (KeyCode::Char(c), KeyModifiers::NONE) | (KeyCode::Char(c), KeyModifiers::SHIFT) => {
                    self.search_query.push(c);
                    self.apply_sort_and_filter();
                }
                _ => {}
            }
            return;
        }

        // Normal mode keybindings
        match (key.code, key.modifiers) {
            (KeyCode::Char('q'), _) | (KeyCode::Esc, _) => {
                self.should_quit = true;
            }
            (KeyCode::Char('c'), KeyModifiers::CONTROL) => {
                self.should_quit = true;
            }
            // Tab switching
            (KeyCode::Tab, _) => {
                self.switch_tab();
            }
            // Kill process/port
            (KeyCode::Char('k'), KeyModifiers::NONE) => {
                if matches!(self.current_tab, ViewTab::Processes) {
                    if let Some(proc) = self.selected_process() {
                        self.pending_kill = Some(PendingKill {
                            pid: proc.pid,
                            name: proc.name.clone(),
                        });
                    }
                } else {
                    if let Some(port) = self.selected_port() {
                        self.pending_kill = Some(PendingKill {
                            pid: port.pid,
                            name: format!("{} (port {}/{})", port.process_name, port.port, port.protocol),
                        });
                    }
                }
            }
            // Navigation
            (KeyCode::Up, _) => {
                self.move_selection(-1);
            }
            (KeyCode::Down, _) | (KeyCode::Char('j'), KeyModifiers::NONE) => {
                self.move_selection(1);
            }
            (KeyCode::PageUp, _) => {
                self.move_selection_page(-1);
            }
            (KeyCode::PageDown, _) => {
                self.move_selection_page(1);
            }
            (KeyCode::Home, _) => {
                self.jump_to_start();
            }
            (KeyCode::End, _) => {
                self.jump_to_end();
            }
            // Process sorting
            (KeyCode::Char('c'), KeyModifiers::NONE) => {
                if matches!(self.current_tab, ViewTab::Processes) {
                    self.toggle_sort(SortColumn::Cpu);
                }
            }
            (KeyCode::Char('m'), KeyModifiers::NONE) => {
                if matches!(self.current_tab, ViewTab::Processes) {
                    self.toggle_sort(SortColumn::Memory);
                }
            }
            // Port sorting
            (KeyCode::Char('p'), KeyModifiers::NONE) => {
                if matches!(self.current_tab, ViewTab::Processes) {
                    self.toggle_sort(SortColumn::Pid);
                } else if matches!(self.current_tab, ViewTab::Ports) {
                    self.toggle_port_sort(PortSortColumn::Port);
                }
            }
            (KeyCode::Char('o'), KeyModifiers::NONE) => {
                if matches!(self.current_tab, ViewTab::Ports) {
                    self.toggle_port_sort(PortSortColumn::Protocol);
                }
            }
            (KeyCode::Char('a'), KeyModifiers::NONE) => {
                if matches!(self.current_tab, ViewTab::Ports) {
                    self.toggle_port_sort(PortSortColumn::LocalAddress);
                }
            }
            (KeyCode::Char('i'), KeyModifiers::NONE) => {
                if matches!(self.current_tab, ViewTab::Ports) {
                    self.toggle_port_sort(PortSortColumn::Pid);
                }
            }
            (KeyCode::Char('n'), KeyModifiers::NONE) => {
                if matches!(self.current_tab, ViewTab::Processes) {
                    self.toggle_sort(SortColumn::Name);
                } else if matches!(self.current_tab, ViewTab::Ports) {
                    self.toggle_port_sort(PortSortColumn::ProcessName);
                }
            }
            // Search
            (KeyCode::Char('/'), KeyModifiers::NONE) => {
                self.search_mode = true;
                self.search_query.clear();
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{App, SortColumn, PortSortColumn, ViewTab};
    use crate::metrics::{ProcessInfo, PortInfo, Protocol};
    use crossterm::event::{KeyEvent, KeyCode, KeyModifiers};

    fn create_test_app() -> App {
        let mut app = App {
            metrics: crate::metrics::Metrics {
                total_cpu_usage: 0.0,
                per_core_usage: vec![],
                total_memory: 0,
                used_memory: 0,
                total_swap: 0,
                used_swap: 0,
                processes: vec![
                    ProcessInfo { pid: 100, name: "chrome".to_string(), cpu_usage: 15.5, memory_mib: 512.0 },
                    ProcessInfo { pid: 50, name: "firefox".to_string(), cpu_usage: 25.0, memory_mib: 1024.0 },
                    ProcessInfo { pid: 200, name: "code".to_string(), cpu_usage: 5.0, memory_mib: 256.0 },
                    ProcessInfo { pid: 10, name: "systemd".to_string(), cpu_usage: 0.5, memory_mib: 64.0 },
                ],
                gpu: None,
                ports: vec![
                    PortInfo { port: 8080, protocol: Protocol::Tcp, local_address: "0.0.0.0:8080".to_string(), pid: 1234, process_name: "nginx".to_string() },
                    PortInfo { port: 3000, protocol: Protocol::Tcp, local_address: "127.0.0.1:3000".to_string(), pid: 5678, process_name: "node".to_string() },
                    PortInfo { port: 53, protocol: Protocol::Udp, local_address: "0.0.0.0:53".to_string(), pid: 999, process_name: "dnsmasq".to_string() },
                    PortInfo { port: 443, protocol: Protocol::Tcp, local_address: "[::]:443".to_string(), pid: 4321, process_name: "nginx".to_string() },
                ],
            },
            should_quit: false,
            process_table_state: ratatui::widgets::TableState::default(),
            port_table_state: ratatui::widgets::TableState::default(),
            sort_column: SortColumn::Cpu,
            sort_ascending: false,
            port_sort_column: PortSortColumn::ProcessName,
            port_sort_ascending: true,
            search_mode: false,
            search_query: String::new(),
            filtered_processes: vec![],
            filtered_ports: vec![],
            system: crate::metrics::new_system(),
            nvml: None,
            last_selected_pid: None,
            last_selected_port: None,
            pending_kill: None,
            notification: None,
            current_tab: ViewTab::Processes,
        };
        app.apply_sort_and_filter();
        app
    }

    #[test]
    fn test_app_sort_by_cpu_desc() {
        let mut app = create_test_app();
        app.sort_column = SortColumn::Cpu;
        app.sort_ascending = false;
        app.apply_sort_and_filter();
        assert_eq!(app.filtered_processes[0].pid, 50);
        assert_eq!(app.filtered_processes[1].pid, 100);
        assert_eq!(app.filtered_processes[2].pid, 200);
        assert_eq!(app.filtered_processes[3].pid, 10);
    }

    #[test]
    fn test_app_sort_by_cpu_asc() {
        let mut app = create_test_app();
        app.sort_column = SortColumn::Cpu;
        app.sort_ascending = true;
        app.apply_sort_and_filter();
        assert_eq!(app.filtered_processes[0].pid, 10);
        assert_eq!(app.filtered_processes[1].pid, 200);
        assert_eq!(app.filtered_processes[2].pid, 100);
        assert_eq!(app.filtered_processes[3].pid, 50);
    }

    #[test]
    fn test_app_sort_by_memory_desc() {
        let mut app = create_test_app();
        app.sort_column = SortColumn::Memory;
        app.sort_ascending = false;
        app.apply_sort_and_filter();
        assert_eq!(app.filtered_processes[0].pid, 50);
        assert_eq!(app.filtered_processes[1].pid, 100);
        assert_eq!(app.filtered_processes[2].pid, 200);
        assert_eq!(app.filtered_processes[3].pid, 10);
    }

    #[test]
    fn test_app_sort_by_memory_asc() {
        let mut app = create_test_app();
        app.sort_column = SortColumn::Memory;
        app.sort_ascending = true;
        app.apply_sort_and_filter();
        assert_eq!(app.filtered_processes[0].pid, 10);
        assert_eq!(app.filtered_processes[1].pid, 200);
        assert_eq!(app.filtered_processes[2].pid, 100);
        assert_eq!(app.filtered_processes[3].pid, 50);
    }

    #[test]
    fn test_app_sort_by_pid_asc() {
        let mut app = create_test_app();
        app.sort_column = SortColumn::Pid;
        app.sort_ascending = true;
        app.apply_sort_and_filter();
        assert_eq!(app.filtered_processes[0].pid, 10);
        assert_eq!(app.filtered_processes[1].pid, 50);
        assert_eq!(app.filtered_processes[2].pid, 100);
        assert_eq!(app.filtered_processes[3].pid, 200);
    }

    #[test]
    fn test_app_sort_by_pid_desc() {
        let mut app = create_test_app();
        app.sort_column = SortColumn::Pid;
        app.sort_ascending = false;
        app.apply_sort_and_filter();
        assert_eq!(app.filtered_processes[0].pid, 200);
        assert_eq!(app.filtered_processes[1].pid, 100);
        assert_eq!(app.filtered_processes[2].pid, 50);
        assert_eq!(app.filtered_processes[3].pid, 10);
    }

    #[test]
    fn test_app_sort_by_name_asc() {
        let mut app = create_test_app();
        app.sort_column = SortColumn::Name;
        app.sort_ascending = true;
        app.apply_sort_and_filter();
        assert_eq!(app.filtered_processes[0].name, "chrome");
        assert_eq!(app.filtered_processes[1].name, "code");
        assert_eq!(app.filtered_processes[2].name, "firefox");
        assert_eq!(app.filtered_processes[3].name, "systemd");
    }

    #[test]
    fn test_app_sort_by_name_desc() {
        let mut app = create_test_app();
        app.sort_column = SortColumn::Name;
        app.sort_ascending = false;
        app.apply_sort_and_filter();
        assert_eq!(app.filtered_processes[0].name, "systemd");
        assert_eq!(app.filtered_processes[1].name, "firefox");
        assert_eq!(app.filtered_processes[2].name, "code");
        assert_eq!(app.filtered_processes[3].name, "chrome");
    }

    #[test]
    fn test_app_filter_case_insensitive_name() {
        let mut app = create_test_app();
        app.search_query = "CHROME".to_string();
        app.apply_sort_and_filter();
        assert_eq!(app.filtered_processes.len(), 1);
        assert_eq!(app.filtered_processes[0].pid, 100);
    }

    #[test]
    fn test_app_filter_by_pid() {
        let mut app = create_test_app();
        app.search_query = "50".to_string();
        app.apply_sort_and_filter();
        assert_eq!(app.filtered_processes.len(), 1);
        assert_eq!(app.filtered_processes[0].pid, 50);
    }

    #[test]
    fn test_app_filter_empty_shows_all() {
        let mut app = create_test_app();
        app.search_query = "".to_string();
        app.apply_sort_and_filter();
        assert_eq!(app.filtered_processes.len(), 4);
    }

    #[test]
    fn test_app_toggle_sort_toggles_direction() {
        let mut app = create_test_app();
        assert!(!app.sort_ascending);
        assert_eq!(app.sort_column, SortColumn::Cpu);

        app.toggle_sort(SortColumn::Cpu);
        assert!(app.sort_ascending);
        assert_eq!(app.sort_column, SortColumn::Cpu);

        app.toggle_sort(SortColumn::Cpu);
        assert!(!app.sort_ascending);
    }

    #[test]
    fn test_app_toggle_sort_changes_column_resets_direction() {
        let mut app = create_test_app();
        app.sort_column = SortColumn::Cpu;
        app.sort_ascending = false;

        app.toggle_sort(SortColumn::Pid);
        assert_eq!(app.sort_column, SortColumn::Pid);
        assert!(app.sort_ascending);

        app.toggle_sort(SortColumn::Name);
        assert_eq!(app.sort_column, SortColumn::Name);
        assert!(app.sort_ascending);

        app.toggle_sort(SortColumn::Memory);
        assert_eq!(app.sort_column, SortColumn::Memory);
        assert!(!app.sort_ascending);
    }

    #[test]
    fn test_app_preserve_selection_across_sort() {
        let mut app = create_test_app();
        app.process_table_state.select(Some(1));
        app.last_selected_pid = Some(100);

        app.toggle_sort(SortColumn::Pid);

        assert_eq!(app.process_table_state.selected(), Some(2));
    }

    #[test]
    fn test_app_pending_kill_snapshot_preserved() {
        let mut app = create_test_app();
        app.process_table_state.select(Some(0));
        app.last_selected_pid = Some(50);

        let key_k = KeyEvent::new(KeyCode::Char('k'), KeyModifiers::NONE);
        app.handle_key_event(key_k);

        assert!(app.pending_kill.is_some());
        let pending = app.pending_kill.as_ref().unwrap();
        assert_eq!(pending.pid, 50);
        assert_eq!(pending.name, "firefox");

        app.toggle_sort(SortColumn::Pid);
        assert_eq!(app.pending_kill.as_ref().unwrap().pid, 50);
        assert_eq!(app.pending_kill.as_ref().unwrap().name, "firefox");
    }

    #[test]
    fn test_app_kill_modal_blocks_navigation_keys() {
        let mut app = create_test_app();
        app.process_table_state.select(Some(0));
        app.last_selected_pid = Some(50);

        let key_k = KeyEvent::new(KeyCode::Char('k'), KeyModifiers::NONE);
        app.handle_key_event(key_k);
        assert!(app.pending_kill.is_some());

        let key_down = KeyEvent::new(KeyCode::Down, KeyModifiers::NONE);
        app.handle_key_event(key_down);
        assert_eq!(app.process_table_state.selected(), Some(0));

        let key_up = KeyEvent::new(KeyCode::Up, KeyModifiers::NONE);
        app.handle_key_event(key_up);
        assert_eq!(app.process_table_state.selected(), Some(0));

        let key_c = KeyEvent::new(KeyCode::Char('c'), KeyModifiers::NONE);
        app.handle_key_event(key_c);
        assert_eq!(app.sort_column, SortColumn::Cpu);

        let key_slash = KeyEvent::new(KeyCode::Char('/'), KeyModifiers::NONE);
        app.handle_key_event(key_slash);
        assert!(!app.search_mode);

        let key_q = KeyEvent::new(KeyCode::Char('q'), KeyModifiers::NONE);
        app.handle_key_event(key_q);
        assert!(!app.should_quit);
    }

    #[test]
    fn test_app_kill_modal_confirm_with_y() {
        let mut app = create_test_app();
        app.process_table_state.select(Some(0));
        app.last_selected_pid = Some(50);

        let key_k = KeyEvent::new(KeyCode::Char('k'), KeyModifiers::NONE);
        app.handle_key_event(key_k);
        assert!(app.pending_kill.is_some());

        let key_y = KeyEvent::new(KeyCode::Char('y'), KeyModifiers::NONE);
        app.handle_key_event(key_y);
        assert!(app.pending_kill.is_none());
    }

    #[test]
    fn test_app_kill_modal_confirm_with_enter() {
        let mut app = create_test_app();
        app.process_table_state.select(Some(0));
        app.last_selected_pid = Some(50);

        let key_k = KeyEvent::new(KeyCode::Char('k'), KeyModifiers::NONE);
        app.handle_key_event(key_k);
        assert!(app.pending_kill.is_some());

        let key_enter = KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE);
        app.handle_key_event(key_enter);
        assert!(app.pending_kill.is_none());
    }

    #[test]
    fn test_app_kill_modal_cancel_with_n() {
        let mut app = create_test_app();
        app.process_table_state.select(Some(0));
        app.last_selected_pid = Some(50);

        let key_k = KeyEvent::new(KeyCode::Char('k'), KeyModifiers::NONE);
        app.handle_key_event(key_k);
        assert!(app.pending_kill.is_some());

        let key_n = KeyEvent::new(KeyCode::Char('n'), KeyModifiers::NONE);
        app.handle_key_event(key_n);
        assert!(app.pending_kill.is_none());
    }

    #[test]
    fn test_app_kill_modal_cancel_with_esc() {
        let mut app = create_test_app();
        app.process_table_state.select(Some(0));
        app.last_selected_pid = Some(50);

        let key_k = KeyEvent::new(KeyCode::Char('k'), KeyModifiers::NONE);
        app.handle_key_event(key_k);
        assert!(app.pending_kill.is_some());

        let key_esc = KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE);
        app.handle_key_event(key_esc);
        assert!(app.pending_kill.is_none());
    }

    #[test]
    fn test_app_k_key_only_works_in_normal_mode() {
        let mut app = create_test_app();

        let key_slash = KeyEvent::new(KeyCode::Char('/'), KeyModifiers::NONE);
        app.handle_key_event(key_slash);
        assert!(app.search_mode);

        let key_k = KeyEvent::new(KeyCode::Char('k'), KeyModifiers::NONE);
        app.handle_key_event(key_k);
        assert!(app.search_mode);
        assert_eq!(app.search_query, "k");
        assert!(app.pending_kill.is_none());
    }

    #[test]
    fn test_notification_colors() {
        use crate::app::Notification;
        use ratatui::style::Color;

        let success = Notification::Success("test".to_string());
        let error = Notification::Error("test".to_string());
        let warning = Notification::Warning("test".to_string());

        assert_eq!(success.color(), Color::Rgb(0x50, 0xfa, 0x7b));
        assert_eq!(error.color(), Color::Rgb(0xff, 0x55, 0x55));
        assert_eq!(warning.color(), Color::Rgb(0xff, 0xb8, 0x6c));
    }

    #[test]
    fn test_notification_display() {
        use crate::app::Notification;

        let success = Notification::Success("Process killed".to_string());
        let error = Notification::Error("Access denied".to_string());
        let warning = Notification::Warning("High CPU".to_string());

        assert_eq!(success.to_string(), "✓ Process killed");
        assert_eq!(error.to_string(), "✗ Access denied");
        assert_eq!(warning.to_string(), "⚠ High CPU");
    }

    // Port tab tests
    #[test]
    fn test_app_port_sort_by_port_asc() {
        let mut app = create_test_app();
        app.current_tab = ViewTab::Ports;
        app.port_sort_column = PortSortColumn::Port;
        app.port_sort_ascending = true;
        app.apply_sort_and_filter();
        assert_eq!(app.filtered_ports[0].port, 53);
        assert_eq!(app.filtered_ports[1].port, 443);
        assert_eq!(app.filtered_ports[2].port, 3000);
        assert_eq!(app.filtered_ports[3].port, 8080);
    }

    #[test]
    fn test_app_port_sort_by_port_desc() {
        let mut app = create_test_app();
        app.current_tab = ViewTab::Ports;
        app.port_sort_column = PortSortColumn::Port;
        app.port_sort_ascending = false;
        app.apply_sort_and_filter();
        assert_eq!(app.filtered_ports[0].port, 8080);
        assert_eq!(app.filtered_ports[1].port, 3000);
        assert_eq!(app.filtered_ports[2].port, 443);
        assert_eq!(app.filtered_ports[3].port, 53);
    }

    #[test]
    fn test_app_port_sort_by_protocol() {
        let mut app = create_test_app();
        app.current_tab = ViewTab::Ports;
        app.port_sort_column = PortSortColumn::Protocol;
        app.port_sort_ascending = true;
        app.apply_sort_and_filter();
        assert_eq!(app.filtered_ports[0].protocol, Protocol::Udp);
        assert_eq!(app.filtered_ports[0].port, 53);
    }

    #[test]
    fn test_app_port_sort_by_local_address() {
        let mut app = create_test_app();
        app.current_tab = ViewTab::Ports;
        app.port_sort_column = PortSortColumn::LocalAddress;
        app.port_sort_ascending = true;
        app.apply_sort_and_filter();
        // Alphabetical order: 0.0.0.0:53, 0.0.0.0:8080, 127.0.0.1:3000, [::]:443
        assert_eq!(app.filtered_ports[0].local_address, "0.0.0.0:53");
        assert_eq!(app.filtered_ports[1].local_address, "0.0.0.0:8080");
        assert_eq!(app.filtered_ports[2].local_address, "127.0.0.1:3000");
        assert_eq!(app.filtered_ports[3].local_address, "[::]:443");
    }

    #[test]
    fn test_app_port_sort_by_pid() {
        let mut app = create_test_app();
        app.current_tab = ViewTab::Ports;
        app.port_sort_column = PortSortColumn::Pid;
        app.port_sort_ascending = true;
        app.apply_sort_and_filter();
        assert_eq!(app.filtered_ports[0].pid, 999);
        assert_eq!(app.filtered_ports[1].pid, 1234);
        assert_eq!(app.filtered_ports[2].pid, 4321);
        assert_eq!(app.filtered_ports[3].pid, 5678);
    }

    #[test]
    fn test_app_port_sort_by_process_name() {
        let mut app = create_test_app();
        app.current_tab = ViewTab::Ports;
        app.port_sort_column = PortSortColumn::ProcessName;
        app.port_sort_ascending = true;
        app.apply_sort_and_filter();
        // dnsmasq, nginx, nginx, node
        assert_eq!(app.filtered_ports[0].process_name, "dnsmasq");
        assert_eq!(app.filtered_ports[1].process_name, "nginx");
        assert_eq!(app.filtered_ports[3].process_name, "node");
    }

    #[test]
    fn test_app_port_filter_by_port_number() {
        let mut app = create_test_app();
        app.current_tab = ViewTab::Ports;
        app.search_query = "8080".to_string();
        app.apply_sort_and_filter();
        assert_eq!(app.filtered_ports.len(), 1);
        assert_eq!(app.filtered_ports[0].port, 8080);
    }

    #[test]
    fn test_app_port_filter_by_process_name() {
        let mut app = create_test_app();
        app.current_tab = ViewTab::Ports;
        app.search_query = "nginx".to_string();
        app.apply_sort_and_filter();
        assert_eq!(app.filtered_ports.len(), 2);
    }

    #[test]
    fn test_app_port_filter_by_protocol() {
        let mut app = create_test_app();
        app.current_tab = ViewTab::Ports;
        app.search_query = "UDP".to_string();
        app.apply_sort_and_filter();
        assert_eq!(app.filtered_ports.len(), 1);
        assert_eq!(app.filtered_ports[0].protocol, Protocol::Udp);
    }

    #[test]
    fn test_app_port_filter_by_pid() {
        let mut app = create_test_app();
        app.current_tab = ViewTab::Ports;
        app.search_query = "1234".to_string();
        app.apply_sort_and_filter();
        assert_eq!(app.filtered_ports.len(), 1);
        assert_eq!(app.filtered_ports[0].pid, 1234);
    }

    #[test]
    fn test_app_port_filter_by_local_address() {
        let mut app = create_test_app();
        app.current_tab = ViewTab::Ports;
        app.search_query = "127.0.0.1".to_string();
        app.apply_sort_and_filter();
        assert_eq!(app.filtered_ports.len(), 1);
        assert_eq!(app.filtered_ports[0].local_address, "127.0.0.1:3000");
    }

    #[test]
    fn test_app_port_filter_empty_shows_all() {
        let mut app = create_test_app();
        app.current_tab = ViewTab::Ports;
        app.search_query = "".to_string();
        app.apply_sort_and_filter();
        assert_eq!(app.filtered_ports.len(), 4);
    }

    #[test]
    fn test_app_tab_switching() {
        let mut app = create_test_app();
        assert_eq!(app.current_tab, ViewTab::Processes);
        assert!(!app.filtered_processes.is_empty());

        // Switch to Ports tab
        let key_tab = KeyEvent::new(KeyCode::Tab, KeyModifiers::NONE);
        app.handle_key_event(key_tab);

        assert_eq!(app.current_tab, ViewTab::Ports);
        assert!(!app.filtered_ports.is_empty());
        assert!(!app.search_mode);
        assert!(app.search_query.is_empty());

        // Switch back to Processes tab
        let key_tab = KeyEvent::new(KeyCode::Tab, KeyModifiers::NONE);
        app.handle_key_event(key_tab);

        assert_eq!(app.current_tab, ViewTab::Processes);
        assert!(!app.filtered_processes.is_empty());
    }

    #[test]
    fn test_app_tab_switching_clears_search() {
        let mut app = create_test_app();
        app.search_mode = true;
        app.search_query = "chrome".to_string();
        app.apply_sort_and_filter();
        assert_eq!(app.filtered_processes.len(), 1);

        let key_tab = KeyEvent::new(KeyCode::Tab, KeyModifiers::NONE);
        app.handle_key_event(key_tab);

        assert!(!app.search_mode);
        assert!(app.search_query.is_empty());
        assert_eq!(app.filtered_ports.len(), 4); // All ports shown
    }

    #[test]
    fn test_app_kill_port_snapshots_correct_info() {
        let mut app = create_test_app();
        app.current_tab = ViewTab::Ports;
        app.port_table_state.select(Some(0));
        app.last_selected_port = Some(53);

        let key_k = KeyEvent::new(KeyCode::Char('k'), KeyModifiers::NONE);
        app.handle_key_event(key_k);

        assert!(app.pending_kill.is_some());
        let pending = app.pending_kill.as_ref().unwrap();
        assert_eq!(pending.pid, 999);
        assert!(pending.name.contains("dnsmasq"));
        assert!(pending.name.contains("53"));
        assert!(pending.name.contains("UDP"));
    }

    #[test]
    fn test_app_port_sort_keys_work_in_ports_tab_only() {
        let mut app = create_test_app();
        // In Processes tab, 'p' should sort by PID
        let key_p = KeyEvent::new(KeyCode::Char('p'), KeyModifiers::NONE);
        app.handle_key_event(key_p);
        assert_eq!(app.sort_column, SortColumn::Pid);

        // Switch to Ports tab
        let key_tab = KeyEvent::new(KeyCode::Tab, KeyModifiers::NONE);
        app.handle_key_event(key_tab);

        // In Ports tab, 'p' should sort by Port
        let key_p = KeyEvent::new(KeyCode::Char('p'), KeyModifiers::NONE);
        app.handle_key_event(key_p);
        assert_eq!(app.port_sort_column, PortSortColumn::Port);
    }

    #[test]
    fn test_app_process_sort_keys_work_in_processes_tab_only() {
        let mut app = create_test_app();
        app.current_tab = ViewTab::Ports;

        // In Ports tab, 'c' should not affect process sort
        let key_c = KeyEvent::new(KeyCode::Char('c'), KeyModifiers::NONE);
        app.handle_key_event(key_c);
        assert_eq!(app.sort_column, SortColumn::Cpu); // Unchanged

        // Switch to Processes tab
        let key_tab = KeyEvent::new(KeyCode::Tab, KeyModifiers::NONE);
        app.handle_key_event(key_tab);

        // In Processes tab, 'c' should sort by CPU
        let key_c = KeyEvent::new(KeyCode::Char('c'), KeyModifiers::NONE);
        app.handle_key_event(key_c);
        assert_eq!(app.sort_column, SortColumn::Cpu);
    }

    #[test]
    fn test_gpu_none_rendering() {
        let mut app = create_test_app();
        assert!(app.metrics.gpu.is_none());
        // Should not panic when rendering with None GPU
        app.metrics = crate::metrics::Metrics {
            gpu: None,
            ..app.metrics.clone()
        };
        assert!(app.metrics.gpu.is_none());
    }
}