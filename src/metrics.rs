use sysinfo::{System, CpuRefreshKind, MemoryRefreshKind, ProcessRefreshKind, ProcessesToUpdate, RefreshKind, Pid};

#[derive(Debug, Clone, Default)]
pub struct ProcessInfo {
    pub pid: u32,
    pub name: String,
    pub cpu_usage: f32,
    pub memory_mib: f32,
}

#[derive(Debug, Clone, Default)]
pub struct Metrics {
    pub total_cpu_usage: f32,
    pub per_core_usage: Vec<f32>,
    pub total_memory: u64,
    pub used_memory: u64,
    pub total_swap: u64,
    pub used_swap: u64,
    pub processes: Vec<ProcessInfo>,
}

impl Metrics {
    pub fn memory_usage_percent(&self) -> f32 {
        if self.total_memory == 0 {
            0.0
        } else {
            (self.used_memory as f32 / self.total_memory as f32) * 100.0
        }
    }

    pub fn swap_usage_percent(&self) -> f32 {
        if self.total_swap == 0 {
            0.0
        } else {
            (self.used_swap as f32 / self.total_swap as f32) * 100.0
        }
    }

    /// Kill a process by PID. Returns Ok(()) on success, or an error message string.
    /// Guards against self-termination and handles common error cases.
    pub fn kill_process(&mut self, sys: &mut System, pid: u32) -> Result<(), String> {
        // Guard against self-termination
        let self_pid = std::process::id();
        if pid == self_pid {
            return Err(format!("Cannot kill rust-taskmgr itself (PID {self_pid})"));
        }

        let pid = Pid::from_u32(pid);
        let process = sys.processes().get(&pid).ok_or_else(|| {
            format!("Process with PID {pid} not found (already exited?)")
        })?;

        // Attempt to kill the process
        if !process.kill() {
            return Err(format!(
                "Failed to kill process {pid} ('{}'). Access denied or insufficient privileges.",
                process.name().to_string_lossy()
            ));
        }

        // Refresh the process list so the terminated row disappears immediately
        sys.refresh_processes(ProcessesToUpdate::All, true);
        self.processes = sys
            .processes()
            .values()
            .map(|p| ProcessInfo {
                pid: p.pid().as_u32(),
                name: p.name().to_string_lossy().to_string(),
                cpu_usage: p.cpu_usage(),
                memory_mib: p.memory() as f32 / (1024.0 * 1024.0),
            })
            .collect();

        // Re-apply default sort (CPU descending)
        self.processes
            .sort_by(|a, b| b.cpu_usage.partial_cmp(&a.cpu_usage).unwrap_or(std::cmp::Ordering::Equal));

        Ok(())
    }
}

pub fn collect_metrics(sys: &mut System) -> Metrics {
    sys.refresh_cpu_all();
    sys.refresh_memory();
    sys.refresh_processes(ProcessesToUpdate::All, true);

    let total_cpu_usage = sys.global_cpu_usage();
    let per_core_usage: Vec<f32> = sys.cpus().iter().map(|c| c.usage()).collect();

    let mut processes: Vec<ProcessInfo> = sys
        .processes()
        .values()
        .map(|p| ProcessInfo {
            pid: p.pid().as_u32(),
            name: p.name().to_string_lossy().to_string(),
            cpu_usage: p.cpu_usage(),
            memory_mib: p.memory() as f32 / (1024.0 * 1024.0), // Convert bytes to MiB
        })
        .collect();

    // Sort by CPU usage descending by default
    processes.sort_by(|a, b| b.cpu_usage.partial_cmp(&a.cpu_usage).unwrap_or(std::cmp::Ordering::Equal));

    Metrics {
        total_cpu_usage,
        per_core_usage,
        total_memory: sys.total_memory(),
        used_memory: sys.used_memory(),
        total_swap: sys.total_swap(),
        used_swap: sys.used_swap(),
        processes,
    }
}

pub fn new_system() -> System {
    System::new_with_specifics(
        RefreshKind::everything()
            .with_cpu(CpuRefreshKind::everything())
            .with_memory(MemoryRefreshKind::everything())
            .with_processes(ProcessRefreshKind::everything()),
    ).expect("Failed to create System")
}

#[cfg(test)]
mod tests {
    use super::ProcessInfo;

    fn sample_processes() -> Vec<ProcessInfo> {
        vec![
            ProcessInfo { pid: 100, name: "chrome".to_string(), cpu_usage: 15.5, memory_mib: 512.0 },
            ProcessInfo { pid: 50, name: "firefox".to_string(), cpu_usage: 25.0, memory_mib: 1024.0 },
            ProcessInfo { pid: 200, name: "code".to_string(), cpu_usage: 5.0, memory_mib: 256.0 },
            ProcessInfo { pid: 10, name: "systemd".to_string(), cpu_usage: 0.5, memory_mib: 64.0 },
        ]
    }

    #[test]
    fn test_sort_by_cpu_desc() {
        let mut procs = sample_processes();
        procs.sort_by(|a, b| b.cpu_usage.partial_cmp(&a.cpu_usage).unwrap());
        assert_eq!(procs[0].pid, 50); // firefox - highest CPU
        assert_eq!(procs[1].pid, 100); // chrome
        assert_eq!(procs[2].pid, 200); // code
        assert_eq!(procs[3].pid, 10); // systemd - lowest CPU
    }

    #[test]
    fn test_sort_by_cpu_asc() {
        let mut procs = sample_processes();
        procs.sort_by(|a, b| a.cpu_usage.partial_cmp(&b.cpu_usage).unwrap());
        assert_eq!(procs[0].pid, 10); // systemd - lowest CPU
        assert_eq!(procs[1].pid, 200); // code
        assert_eq!(procs[2].pid, 100); // chrome
        assert_eq!(procs[3].pid, 50); // firefox - highest CPU
    }

    #[test]
    fn test_sort_by_memory_desc() {
        let mut procs = sample_processes();
        procs.sort_by(|a, b| b.memory_mib.partial_cmp(&a.memory_mib).unwrap());
        assert_eq!(procs[0].pid, 50); // firefox - highest memory
        assert_eq!(procs[1].pid, 100); // chrome
        assert_eq!(procs[2].pid, 200); // code
        assert_eq!(procs[3].pid, 10); // systemd - lowest memory
    }

    #[test]
    fn test_sort_by_memory_asc() {
        let mut procs = sample_processes();
        procs.sort_by(|a, b| a.memory_mib.partial_cmp(&b.memory_mib).unwrap());
        assert_eq!(procs[0].pid, 10); // systemd - lowest memory
        assert_eq!(procs[1].pid, 200); // code
        assert_eq!(procs[2].pid, 100); // chrome
        assert_eq!(procs[3].pid, 50); // firefox - highest memory
    }

    #[test]
    fn test_sort_by_pid_asc() {
        let mut procs = sample_processes();
        procs.sort_by(|a, b| a.pid.cmp(&b.pid));
        assert_eq!(procs[0].pid, 10);
        assert_eq!(procs[1].pid, 50);
        assert_eq!(procs[2].pid, 100);
        assert_eq!(procs[3].pid, 200);
    }

    #[test]
    fn test_sort_by_pid_desc() {
        let mut procs = sample_processes();
        procs.sort_by(|a, b| b.pid.cmp(&a.pid));
        assert_eq!(procs[0].pid, 200);
        assert_eq!(procs[1].pid, 100);
        assert_eq!(procs[2].pid, 50);
        assert_eq!(procs[3].pid, 10);
    }

    #[test]
    fn test_sort_by_name_asc() {
        let mut procs = sample_processes();
        procs.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
        assert_eq!(procs[0].name, "chrome");
        assert_eq!(procs[1].name, "code");
        assert_eq!(procs[2].name, "firefox");
        assert_eq!(procs[3].name, "systemd");
    }

    #[test]
    fn test_sort_by_name_desc() {
        let mut procs = sample_processes();
        procs.sort_by(|a, b| b.name.to_lowercase().cmp(&a.name.to_lowercase()));
        assert_eq!(procs[0].name, "systemd");
        assert_eq!(procs[1].name, "firefox");
        assert_eq!(procs[2].name, "code");
        assert_eq!(procs[3].name, "chrome");
    }

    #[test]
    fn test_filter_case_insensitive_name() {
        let procs = sample_processes();
        let query = "CHROME";
        let filtered: Vec<_> = procs.iter()
            .filter(|p| p.name.to_lowercase().contains(&query.to_lowercase()))
            .collect();
        assert_eq!(filtered.len(), 1);
        assert_eq!(filtered[0].pid, 100);
    }

    #[test]
    fn test_filter_by_pid() {
        let procs = sample_processes();
        let query = "50";
        let filtered: Vec<_> = procs.iter()
            .filter(|p| p.pid.to_string().contains(query))
            .collect();
        assert_eq!(filtered.len(), 1);
        assert_eq!(filtered[0].pid, 50);
    }

    #[test]
    fn test_filter_empty_shows_all() {
        let procs = sample_processes();
        let query = "";
        let filtered: Vec<_> = procs.iter()
            .filter(|p| p.name.to_lowercase().contains(&query.to_lowercase()) || p.pid.to_string().contains(query))
            .collect();
        assert_eq!(filtered.len(), 4);
    }
}