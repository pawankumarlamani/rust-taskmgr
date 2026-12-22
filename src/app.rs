use crossterm::event::{KeyEvent, KeyCode, KeyModifiers};
use ratatui::widgets::TableState;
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
            // Navigation
            (KeyCode::Up, _) | (KeyCode::Char('k'), KeyModifiers::NONE) => {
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
}