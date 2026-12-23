use std::collections::HashMap;
use sysinfo::{System, CpuRefreshKind, MemoryRefreshKind, ProcessRefreshKind, ProcessesToUpdate, RefreshKind, Pid};

#[derive(Debug, Clone, Default)]
pub struct ProcessInfo {
    pub pid: u32,
    pub name: String,
    pub cpu_usage: f32,
    pub memory_mib: f32,
}

#[derive(Debug, Clone, Default)]
pub struct GpuInfo {
    pub name: String,
    pub gpu_utilization: f32,
    pub vram_used_mib: f32,
    pub vram_total_mib: f32,
    pub temperature_c: f32,
}

#[derive(Debug, Clone, Default)]
pub struct PortInfo {
    pub port: u16,
    pub protocol: Protocol,
    pub local_address: String,
    pub pid: u32,
    pub process_name: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Protocol {
    #[default]
    Udp,
    Tcp,
}

impl std::fmt::Display for Protocol {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Protocol::Tcp => write!(f, "TCP"),
            Protocol::Udp => write!(f, "UDP"),
        }
    }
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
    pub gpu: Option<GpuInfo>,
    pub ports: Vec<PortInfo>,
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

    #[allow(dead_code)]
    pub fn gpu_vram_usage_percent(&self) -> f32 {
        self.gpu.as_ref().map_or(0.0, |g| {
            if g.vram_total_mib == 0.0 {
                0.0
            } else {
                (g.vram_used_mib / g.vram_total_mib) * 100.0
            }
        })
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

pub fn collect_metrics(sys: &mut System, nvml: &mut Option<nvml_wrapper::Nvml>) -> Metrics {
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

    // Collect GPU metrics if NVML is available
    let gpu = collect_gpu_metrics(nvml);

    // Collect listening ports
    let ports = collect_ports(sys);

    Metrics {
        total_cpu_usage,
        per_core_usage,
        total_memory: sys.total_memory(),
        used_memory: sys.used_memory(),
        total_swap: sys.total_swap(),
        used_swap: sys.used_swap(),
        processes,
        gpu,
        ports,
    }
}

fn collect_gpu_metrics(nvml: &mut Option<nvml_wrapper::Nvml>) -> Option<GpuInfo> {
    let nvml = nvml.as_mut()?;

    // Get the first GPU device
    let device = nvml.device_by_index(0).ok()?;

    let name = device.name().ok()?;
    let utilization = device.utilization_rates().ok()?;
    let memory_info = device.memory_info().ok()?;
    let temperature = device.temperature(nvml_wrapper::enum_wrappers::device::TemperatureSensor::Gpu).ok()?;

    Some(GpuInfo {
        name,
        gpu_utilization: utilization.gpu as f32,
        vram_used_mib: memory_info.used as f32 / (1024.0 * 1024.0),
        vram_total_mib: memory_info.total as f32 / (1024.0 * 1024.0),
        temperature_c: temperature as f32,
    })
}

fn collect_ports(sys: &System) -> Vec<PortInfo> {
    let mut ports = Vec::new();

    // Build PID -> process name map from sysinfo
    let pid_to_name: HashMap<u32, String> = sys
        .processes()
        .values()
        .map(|p| (p.pid().as_u32(), p.name().to_string_lossy().to_string()))
        .collect();

    // Get all sockets (TCP and UDP)
    if let Ok(sockets) = netstat2::get_sockets_info(
        netstat2::AddressFamilyFlags::IPV4 | netstat2::AddressFamilyFlags::IPV6,
        netstat2::ProtocolFlags::TCP | netstat2::ProtocolFlags::UDP,
    ) {
        for socket in sockets {
            match socket.protocol_socket_info {
                netstat2::ProtocolSocketInfo::Tcp(ref tcp_info) => {
                    // Only include listening TCP sockets
                    if tcp_info.state == netstat2::TcpState::Listen {
                        let port = socket.local_port();
                        let local_addr = format!("{}:{}", socket.local_addr(), port);
                        let pid = socket.associated_pids.first().copied().unwrap_or(0);
                        let process_name = pid_to_name.get(&pid).cloned().unwrap_or_else(|| "Unknown".to_string());

                        ports.push(PortInfo {
                            port,
                            protocol: Protocol::Tcp,
                            local_address: local_addr,
                            pid,
                            process_name,
                        });
                    }
                }
                netstat2::ProtocolSocketInfo::Udp(_) => {
                    // UDP sockets are always "listening" in a sense
                    let port = socket.local_port();
                    let local_addr = format!("{}:{}", socket.local_addr(), port);
                    let pid = socket.associated_pids.first().copied().unwrap_or(0);
                    let process_name = pid_to_name.get(&pid).cloned().unwrap_or_else(|| "Unknown".to_string());

                    ports.push(PortInfo {
                        port,
                        protocol: Protocol::Udp,
                        local_address: local_addr,
                        pid,
                        process_name,
                    });
                }
            }
        }
    }

    // Sort by port ascending by default
    ports.sort_by_key(|a| a.port);

    ports
}

pub fn new_system() -> System {
    System::new_with_specifics(
        RefreshKind::everything()
            .with_cpu(CpuRefreshKind::everything())
            .with_memory(MemoryRefreshKind::everything())
            .with_processes(ProcessRefreshKind::everything()),
    ).expect("Failed to create System")
}

pub fn init_nvml() -> Option<nvml_wrapper::Nvml> {
    nvml_wrapper::Nvml::init().ok()
}

#[cfg(test)]
mod tests {
    use super::{ProcessInfo, PortInfo, Protocol, collect_ports, Metrics, GpuInfo};
    use sysinfo::System;

    fn sample_processes() -> Vec<ProcessInfo> {
        vec![
            ProcessInfo { pid: 100, name: "chrome".to_string(), cpu_usage: 15.5, memory_mib: 512.0 },
            ProcessInfo { pid: 50, name: "firefox".to_string(), cpu_usage: 25.0, memory_mib: 1024.0 },
            ProcessInfo { pid: 200, name: "code".to_string(), cpu_usage: 5.0, memory_mib: 256.0 },
            ProcessInfo { pid: 10, name: "systemd".to_string(), cpu_usage: 0.5, memory_mib: 64.0 },
        ]
    }

    fn sample_ports() -> Vec<PortInfo> {
        vec![
            PortInfo { port: 8080, protocol: Protocol::Tcp, local_address: "0.0.0.0:8080".to_string(), pid: 1234, process_name: "nginx".to_string() },
            PortInfo { port: 3000, protocol: Protocol::Tcp, local_address: "127.0.0.1:3000".to_string(), pid: 5678, process_name: "node".to_string() },
            PortInfo { port: 53, protocol: Protocol::Udp, local_address: "0.0.0.0:53".to_string(), pid: 999, process_name: "dnsmasq".to_string() },
            PortInfo { port: 443, protocol: Protocol::Tcp, local_address: "[::]:443".to_string(), pid: 4321, process_name: "nginx".to_string() },
        ]
    }

    #[test]
    fn test_sort_by_cpu_desc() {
        let mut procs = sample_processes();
        procs.sort_by(|a, b| b.cpu_usage.partial_cmp(&a.cpu_usage).unwrap());
        assert_eq!(procs[0].pid, 50);
        assert_eq!(procs[1].pid, 100);
        assert_eq!(procs[2].pid, 200);
        assert_eq!(procs[3].pid, 10);
    }

    #[test]
    fn test_sort_by_cpu_asc() {
        let mut procs = sample_processes();
        procs.sort_by(|a, b| a.cpu_usage.partial_cmp(&b.cpu_usage).unwrap());
        assert_eq!(procs[0].pid, 10);
        assert_eq!(procs[1].pid, 200);
        assert_eq!(procs[2].pid, 100);
        assert_eq!(procs[3].pid, 50);
    }

    #[test]
    fn test_sort_by_memory_desc() {
        let mut procs = sample_processes();
        procs.sort_by(|a, b| b.memory_mib.partial_cmp(&a.memory_mib).unwrap());
        assert_eq!(procs[0].pid, 50);
        assert_eq!(procs[1].pid, 100);
        assert_eq!(procs[2].pid, 200);
        assert_eq!(procs[3].pid, 10);
    }

    #[test]
    fn test_sort_by_memory_asc() {
        let mut procs = sample_processes();
        procs.sort_by(|a, b| a.memory_mib.partial_cmp(&b.memory_mib).unwrap());
        assert_eq!(procs[0].pid, 10);
        assert_eq!(procs[1].pid, 200);
        assert_eq!(procs[2].pid, 100);
        assert_eq!(procs[3].pid, 50);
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

    // Port filtering and sorting tests
    #[test]
    fn test_port_sort_by_port_asc() {
        let mut ports = sample_ports();
        ports.sort_by(|a, b| a.port.cmp(&b.port));
        assert_eq!(ports[0].port, 53);
        assert_eq!(ports[1].port, 443);
        assert_eq!(ports[2].port, 3000);
        assert_eq!(ports[3].port, 8080);
    }

    #[test]
    fn test_port_sort_by_port_desc() {
        let mut ports = sample_ports();
        ports.sort_by(|a, b| b.port.cmp(&a.port));
        assert_eq!(ports[0].port, 8080);
        assert_eq!(ports[1].port, 3000);
        assert_eq!(ports[2].port, 443);
        assert_eq!(ports[3].port, 53);
    }

    #[test]
    fn test_port_sort_by_protocol() {
        let mut ports = sample_ports();
        ports.sort_by(|a, b| {
            let proto_cmp = a.protocol as u8;
            let proto_cmp_b = b.protocol as u8;
            proto_cmp.cmp(&proto_cmp_b).then(a.port.cmp(&b.port))
        });
        // UDP (53) should come before TCP (443, 3000, 8080)
        assert_eq!(ports[0].protocol, Protocol::Udp);
        assert_eq!(ports[0].port, 53);
        assert_eq!(ports[1].protocol, Protocol::Tcp);
    }

    #[test]
    fn test_port_filter_by_port_number() {
        let ports = sample_ports();
        let query = "8080";
        let filtered: Vec<_> = ports.iter()
            .filter(|p| p.port.to_string().contains(query))
            .collect();
        assert_eq!(filtered.len(), 1);
        assert_eq!(filtered[0].port, 8080);
    }

    #[test]
    fn test_port_filter_by_process_name() {
        let ports = sample_ports();
        let query = "nginx";
        let filtered: Vec<_> = ports.iter()
            .filter(|p| p.process_name.to_lowercase().contains(&query.to_lowercase()))
            .collect();
        assert_eq!(filtered.len(), 2);
    }

    #[test]
    fn test_port_filter_by_protocol() {
        let ports = sample_ports();
        let query = "UDP";
        let filtered: Vec<_> = ports.iter()
            .filter(|p| p.protocol.to_string().to_lowercase().contains(&query.to_lowercase()))
            .collect();
        assert_eq!(filtered.len(), 1);
        assert_eq!(filtered[0].protocol, Protocol::Udp);
    }

    #[test]
    fn test_port_filter_by_pid() {
        let ports = sample_ports();
        let query = "1234";
        let filtered: Vec<_> = ports.iter()
            .filter(|p| p.pid.to_string().contains(query))
            .collect();
        assert_eq!(filtered.len(), 1);
        assert_eq!(filtered[0].pid, 1234);
    }

    #[test]
    fn test_port_filter_empty_shows_all() {
        let ports = sample_ports();
        let query = "";
        let filtered: Vec<_> = ports.iter()
            .filter(|p| {
                p.port.to_string().contains(query)
                    || p.protocol.to_string().to_lowercase().contains(&query.to_lowercase())
                    || p.process_name.to_lowercase().contains(&query.to_lowercase())
                    || p.pid.to_string().contains(query)
            })
            .collect();
        assert_eq!(filtered.len(), 4);
    }

    // GPU tests - test None handling
    #[test]
    fn test_gpu_none_vram_usage() {
        let metrics = Metrics {
            gpu: None,
            ..Default::default()
        };
        assert_eq!(metrics.gpu_vram_usage_percent(), 0.0);
    }

    #[test]
    fn test_gpu_some_vram_usage() {
        let metrics = Metrics {
            gpu: Some(GpuInfo {
                vram_used_mib: 2048.0,
                vram_total_mib: 8192.0,
                ..Default::default()
            }),
            ..Default::default()
        };
        assert!((metrics.gpu_vram_usage_percent() - 25.0).abs() < 0.01);
    }

    #[test]
    fn test_gpu_zero_total_vram() {
        let metrics = Metrics {
            gpu: Some(GpuInfo {
                vram_used_mib: 100.0,
                vram_total_mib: 0.0,
                ..Default::default()
            }),
            ..Default::default()
        };
        assert_eq!(metrics.gpu_vram_usage_percent(), 0.0);
    }
}