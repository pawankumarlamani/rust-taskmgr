use sysinfo::{System, CpuRefreshKind, MemoryRefreshKind, RefreshKind};

#[derive(Debug, Clone, Default)]
pub struct Metrics {
    pub total_cpu_usage: f32,
    pub per_core_usage: Vec<f32>,
    pub total_memory: u64,
    pub used_memory: u64,
    pub total_swap: u64,
    pub used_swap: u64,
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
}

pub fn collect_metrics(sys: &mut System) -> Metrics {
    sys.refresh_cpu_all();
    sys.refresh_memory();

    let total_cpu_usage = sys.global_cpu_usage();
    let per_core_usage: Vec<f32> = sys.cpus().iter().map(|c| c.usage()).collect();

    Metrics {
        total_cpu_usage,
        per_core_usage,
        total_memory: sys.total_memory(),
        used_memory: sys.used_memory(),
        total_swap: sys.total_swap(),
        used_swap: sys.used_swap(),
    }
}

pub fn new_system() -> System {
    System::new_with_specifics(
        RefreshKind::everything()
            .with_cpu(CpuRefreshKind::everything())
            .with_memory(MemoryRefreshKind::everything()),
    ).expect("Failed to create System")
}