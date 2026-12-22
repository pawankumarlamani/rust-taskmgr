use crossterm::event::{KeyEvent, KeyCode, KeyModifiers};
use sysinfo::System;

use crate::metrics::{Metrics, collect_metrics, new_system};

pub struct App {
    pub metrics: Metrics,
    pub should_quit: bool,
    system: System,
}

impl App {
    pub fn new() -> Self {
        let mut system = new_system();
        // Initial refresh to get first CPU readings
        system.refresh_cpu_all();
        system.refresh_memory();
        let metrics = collect_metrics(&mut system);
        Self {
            metrics,
            should_quit: false,
            system,
        }
    }

    pub fn update(&mut self) {
        self.metrics = collect_metrics(&mut self.system);
    }

    pub fn handle_key_event(&mut self, key: KeyEvent) {
        match (key.code, key.modifiers) {
            (KeyCode::Char('q'), _) | (KeyCode::Esc, _) => {
                self.should_quit = true;
            }
            (KeyCode::Char('c'), KeyModifiers::CONTROL) => {
                self.should_quit = true;
            }
            _ => {}
        }
    }
}