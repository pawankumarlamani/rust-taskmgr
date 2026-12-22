use crossterm::event::{KeyEvent, KeyCode, KeyModifiers};
use ratatui::widgets::TableState;
use std::fmt;
use std::time::Instant;
use sysinfo::System;

use crate::metrics::{Metrics, ProcessInfo, collect_metrics, new_system};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SortColumn {
    Pid,
    Name,
    #[default]
    Cpu,
    Memory,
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
    pub sort_column: SortColumn,
    pub sort_ascending: bool,
    pub search_mode: bool,
    pub search_query: String,
    pub filtered_processes: Vec<ProcessInfo>,
    system: System,
    last_selected_pid: Option<u32>,
    pub pending_kill: Option<PendingKill>,
    pub notification: Option<(Notification, Instant)>,
}

impl App {
    pub fn new() -> Self {
        let mut system = new_system();
        // Initial refresh to get first CPU readings
        system.refresh_cpu_all();
        system.refresh_memory();
        let metrics = collect_metrics(&mut system);
        let filtered_processes = metrics.processes.clone();
        let mut process_table_state = TableState::default();
        if !filtered_processes.is_empty() {
            process_table_state.select(Some(0));
        }
        let last_selected_pid = filtered_processes.first().map(|p| p.pid);
        Self {
            metrics,
            should_quit: false,
            process_table_state,
            sort_column: SortColumn::default(),
            sort_ascending: false, // Default descending for CPU
            search_mode: false,
            search_query: String::new(),
            filtered_processes,
            system,
            last_selected_pid,
            pending_kill: None,
            notification: None,
        }
    }

    pub fn update(&mut self) {
        // Store the currently selected PID before refresh
        let selected_pid = self.selected_process().map(|p| p.pid);

        self.metrics = collect_metrics(&mut self.system);
        self.apply_sort_and_filter();

        // Try to restore selection by PID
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
                    // Update filtered processes after kill
                    self.apply_sort_and_filter();
                    // Adjust selection if needed
                    if let Some(selected) = self.process_table_state.selected() {
                        if selected >= self.filtered_processes.len() && !self.filtered_processes.is_empty() {
                            self.process_table_state.select(Some(self.filtered_processes.len() - 1));
                        }
                    } else if !self.filtered_processes.is_empty() {
                        self.process_table_state.select(Some(0));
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
        let mut processes = self.metrics.processes.clone();

        // Apply filter
        if !self.search_query.is_empty() {
            let query = self.search_query.to_lowercase();
            processes.retain(|p| {
                p.name.to_lowercase().contains(&query)
                    || p.pid.to_string().contains(&query)
            });
        }

        // Apply sort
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
    }

    fn selected_process(&self) -> Option<&ProcessInfo> {
        self.process_table_state
            .selected()
            .and_then(|i| self.filtered_processes.get(i))
    }

    fn move_selection(&mut self, delta: isize) {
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
    }

    fn move_selection_page(&mut self, delta: isize) {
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
    }

    fn jump_to_start(&mut self) {
        if !self.filtered_processes.is_empty() {
            self.process_table_state.select(Some(0));
            self.last_selected_pid = self.filtered_processes.first().map(|p| p.pid);
        }
    }

    fn jump_to_end(&mut self) {
        let len = self.filtered_processes.len();
        if len > 0 {
            self.process_table_state.select(Some(len - 1));
            self.last_selected_pid = self.filtered_processes.last().map(|p| p.pid);
        }
    }

    fn toggle_sort(&mut self, column: SortColumn) {
        if self.sort_column == column {
            self.sort_ascending = !self.sort_ascending;
        } else {
            self.sort_column = column;
            // Default sort direction: ascending for PID/Name, descending for CPU/Memory
            self.sort_ascending = matches!(column, SortColumn::Pid | SortColumn::Name);
        }
        self.apply_sort_and_filter();
        // Preserve selection by PID
        if let Some(pid) = self.last_selected_pid
            && let Some(index) = self.filtered_processes.iter().position(|p| p.pid == pid)
        {
            self.process_table_state.select(Some(index));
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
            // Kill process
            (KeyCode::Char('k'), KeyModifiers::NONE) => {
                if let Some(proc) = self.selected_process() {
                    self.pending_kill = Some(PendingKill {
                        pid: proc.pid,
                        name: proc.name.clone(),
                    });
                }
            }
            // Navigation (k is now used for kill, so only arrow keys and j for down)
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
            // Sorting
            (KeyCode::Char('c'), KeyModifiers::NONE) => {
                self.toggle_sort(SortColumn::Cpu);
            }
            (KeyCode::Char('m'), KeyModifiers::NONE) => {
                self.toggle_sort(SortColumn::Memory);
            }
            (KeyCode::Char('p'), KeyModifiers::NONE) => {
                self.toggle_sort(SortColumn::Pid);
            }
            (KeyCode::Char('n'), KeyModifiers::NONE) => {
                self.toggle_sort(SortColumn::Name);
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
    use super::{App, SortColumn};
    use crate::metrics::ProcessInfo;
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
            },
            should_quit: false,
            process_table_state: ratatui::widgets::TableState::default(),
            sort_column: SortColumn::Cpu,
            sort_ascending: false,
            search_mode: false,
            search_query: String::new(),
            filtered_processes: vec![],
            system: crate::metrics::new_system(),
            last_selected_pid: None,
            pending_kill: None,
            notification: None,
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
        assert_eq!(app.filtered_processes[0].pid, 50); // firefox - highest CPU
        assert_eq!(app.filtered_processes[1].pid, 100); // chrome
        assert_eq!(app.filtered_processes[2].pid, 200); // code
        assert_eq!(app.filtered_processes[3].pid, 10); // systemd
    }

    #[test]
    fn test_app_sort_by_cpu_asc() {
        let mut app = create_test_app();
        app.sort_column = SortColumn::Cpu;
        app.sort_ascending = true;
        app.apply_sort_and_filter();
        assert_eq!(app.filtered_processes[0].pid, 10); // systemd - lowest CPU
        assert_eq!(app.filtered_processes[1].pid, 200); // code
        assert_eq!(app.filtered_processes[2].pid, 100); // chrome
        assert_eq!(app.filtered_processes[3].pid, 50); // firefox
    }

    #[test]
    fn test_app_sort_by_memory_desc() {
        let mut app = create_test_app();
        app.sort_column = SortColumn::Memory;
        app.sort_ascending = false;
        app.apply_sort_and_filter();
        assert_eq!(app.filtered_processes[0].pid, 50); // firefox - highest memory
        assert_eq!(app.filtered_processes[1].pid, 100); // chrome
        assert_eq!(app.filtered_processes[2].pid, 200); // code
        assert_eq!(app.filtered_processes[3].pid, 10); // systemd
    }

    #[test]
    fn test_app_sort_by_memory_asc() {
        let mut app = create_test_app();
        app.sort_column = SortColumn::Memory;
        app.sort_ascending = true;
        app.apply_sort_and_filter();
        assert_eq!(app.filtered_processes[0].pid, 10); // systemd - lowest memory
        assert_eq!(app.filtered_processes[1].pid, 200); // code
        assert_eq!(app.filtered_processes[2].pid, 100); // chrome
        assert_eq!(app.filtered_processes[3].pid, 50); // firefox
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
        // Initial: CPU desc
        assert!(!app.sort_ascending);
        assert_eq!(app.sort_column, SortColumn::Cpu);

        // Toggle CPU sort -> should become asc
        app.toggle_sort(SortColumn::Cpu);
        assert!(app.sort_ascending);
        assert_eq!(app.sort_column, SortColumn::Cpu);

        // Toggle again -> should become desc
        app.toggle_sort(SortColumn::Cpu);
        assert!(!app.sort_ascending);
    }

    #[test]
    fn test_app_toggle_sort_changes_column_resets_direction() {
        let mut app = create_test_app();
        // Start with CPU desc
        app.sort_column = SortColumn::Cpu;
        app.sort_ascending = false;

        // Switch to PID -> should default to asc
        app.toggle_sort(SortColumn::Pid);
        assert_eq!(app.sort_column, SortColumn::Pid);
        assert!(app.sort_ascending);

        // Switch to Name -> should default to asc
        app.toggle_sort(SortColumn::Name);
        assert_eq!(app.sort_column, SortColumn::Name);
        assert!(app.sort_ascending);

        // Switch to Memory -> should default to desc
        app.toggle_sort(SortColumn::Memory);
        assert_eq!(app.sort_column, SortColumn::Memory);
        assert!(!app.sort_ascending);
    }

    #[test]
    fn test_app_preserve_selection_across_sort() {
        let mut app = create_test_app();
        app.process_table_state.select(Some(1)); // Select second item (chrome initially)
        app.last_selected_pid = Some(100);

        // Change sort to PID asc
        app.toggle_sort(SortColumn::Pid);

        // Selection should follow PID 100
        assert_eq!(app.process_table_state.selected(), Some(2)); // PID 100 is at index 2 in PID asc order
    }

    #[test]
    fn test_app_pending_kill_snapshot_preserved() {
        let mut app = create_test_app();
        // Select firefox (PID 50)
        app.process_table_state.select(Some(0));
        app.last_selected_pid = Some(50);

        // Press 'k' to open kill modal - this snapshots the PID
        let key_k = KeyEvent::new(KeyCode::Char('k'), KeyModifiers::NONE);
        app.handle_key_event(key_k);

        // Verify modal is open with snapshotted PID
        assert!(app.pending_kill.is_some());
        let pending = app.pending_kill.as_ref().unwrap();
        assert_eq!(pending.pid, 50);
        assert_eq!(pending.name, "firefox");

        // Even if we simulate a sort change (which would reorder), the pending kill should keep the original PID
        app.toggle_sort(SortColumn::Pid); // This would move firefox to a different position
        assert_eq!(app.pending_kill.as_ref().unwrap().pid, 50); // Still 50
        assert_eq!(app.pending_kill.as_ref().unwrap().name, "firefox");
    }

    #[test]
    fn test_app_kill_modal_blocks_navigation_keys() {
        let mut app = create_test_app();
        app.process_table_state.select(Some(0));
        app.last_selected_pid = Some(50);

        // Open kill modal
        let key_k = KeyEvent::new(KeyCode::Char('k'), KeyModifiers::NONE);
        app.handle_key_event(key_k);
        assert!(app.pending_kill.is_some());

        // Try navigation keys - should be blocked
        let key_down = KeyEvent::new(KeyCode::Down, KeyModifiers::NONE);
        app.handle_key_event(key_down);
        // Selection should not change
        assert_eq!(app.process_table_state.selected(), Some(0));

        let key_up = KeyEvent::new(KeyCode::Up, KeyModifiers::NONE);
        app.handle_key_event(key_up);
        assert_eq!(app.process_table_state.selected(), Some(0));

        // Try sort keys - should be blocked
        let key_c = KeyEvent::new(KeyCode::Char('c'), KeyModifiers::NONE);
        app.handle_key_event(key_c);
        // Sort column should not change
        assert_eq!(app.sort_column, SortColumn::Cpu);

        // Try search - should be blocked
        let key_slash = KeyEvent::new(KeyCode::Char('/'), KeyModifiers::NONE);
        app.handle_key_event(key_slash);
        assert!(!app.search_mode);

        // Try quit - should be blocked
        let key_q = KeyEvent::new(KeyCode::Char('q'), KeyModifiers::NONE);
        app.handle_key_event(key_q);
        assert!(!app.should_quit);
    }

    #[test]
    fn test_app_kill_modal_confirm_with_y() {
        let mut app = create_test_app();
        app.process_table_state.select(Some(0));
        app.last_selected_pid = Some(50);

        // Open kill modal
        let key_k = KeyEvent::new(KeyCode::Char('k'), KeyModifiers::NONE);
        app.handle_key_event(key_k);
        assert!(app.pending_kill.is_some());

        // Confirm with 'y'
        let key_y = KeyEvent::new(KeyCode::Char('y'), KeyModifiers::NONE);
        app.handle_key_event(key_y);
        // Modal should be closed
        assert!(app.pending_kill.is_none());
        // Note: actual kill would fail in test since process doesn't exist, but we test state transition
    }

    #[test]
    fn test_app_kill_modal_confirm_with_enter() {
        let mut app = create_test_app();
        app.process_table_state.select(Some(0));
        app.last_selected_pid = Some(50);

        // Open kill modal
        let key_k = KeyEvent::new(KeyCode::Char('k'), KeyModifiers::NONE);
        app.handle_key_event(key_k);
        assert!(app.pending_kill.is_some());

        // Confirm with Enter
        let key_enter = KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE);
        app.handle_key_event(key_enter);
        // Modal should be closed
        assert!(app.pending_kill.is_none());
    }

    #[test]
    fn test_app_kill_modal_cancel_with_n() {
        let mut app = create_test_app();
        app.process_table_state.select(Some(0));
        app.last_selected_pid = Some(50);

        // Open kill modal
        let key_k = KeyEvent::new(KeyCode::Char('k'), KeyModifiers::NONE);
        app.handle_key_event(key_k);
        assert!(app.pending_kill.is_some());

        // Cancel with 'n'
        let key_n = KeyEvent::new(KeyCode::Char('n'), KeyModifiers::NONE);
        app.handle_key_event(key_n);
        // Modal should be closed
        assert!(app.pending_kill.is_none());
    }

    #[test]
    fn test_app_kill_modal_cancel_with_esc() {
        let mut app = create_test_app();
        app.process_table_state.select(Some(0));
        app.last_selected_pid = Some(50);

        // Open kill modal
        let key_k = KeyEvent::new(KeyCode::Char('k'), KeyModifiers::NONE);
        app.handle_key_event(key_k);
        assert!(app.pending_kill.is_some());

        // Cancel with Esc
        let key_esc = KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE);
        app.handle_key_event(key_esc);
        // Modal should be closed
        assert!(app.pending_kill.is_none());
    }

    #[test]
    fn test_app_k_key_only_works_in_normal_mode() {
        let mut app = create_test_app();

        // Enter search mode
        let key_slash = KeyEvent::new(KeyCode::Char('/'), KeyModifiers::NONE);
        app.handle_key_event(key_slash);
        assert!(app.search_mode);

        // Press 'k' in search mode - should be treated as search input, not kill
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
}