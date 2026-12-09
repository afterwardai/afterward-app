//! What this machine is holding right now. Cross-platform through `sysinfo`.
use serde::Serialize;
use sysinfo::{Disks, ProcessesToUpdate, System};

#[derive(Debug, Clone, Serialize, Default)]
pub struct Snapshot {
    pub memory_total: u64,
    pub memory_used: u64,
    pub disk_total: u64,
    pub disk_free: u64,
    pub agents_running: usize,
    pub agents_rss: u64,
}

const AGENT_PROCESSES: [&str; 8] = ["claude", "codex", "opencode", "cursor-agent", "goose", "aider", "gemini", "pi"];

pub fn snapshot() -> Snapshot {
    let mut sys = System::new();
    sys.refresh_memory();
    sys.refresh_processes(ProcessesToUpdate::All, true);
    let disks = Disks::new_with_refreshed_list();
    // On macOS the user's data lives on a separate volume from the sealed system one.
    let disk = disks
        .list()
        .iter()
        .find(|d| d.mount_point().to_str() == Some("/System/Volumes/Data"))
        .or_else(|| disks.list().iter().find(|d| d.mount_point().to_str() == Some("/")))
        .or_else(|| disks.list().first());
    let (mut n, mut rss) = (0, 0);
    for p in sys.processes().values() {
        let name = p.name().to_string_lossy().to_lowercase();
        if AGENT_PROCESSES.iter().any(|a| name == *a) {
            n += 1;
            rss += p.memory()
        }
    }
    Snapshot {
        memory_total: sys.total_memory(),
        memory_used: sys.used_memory(),
        disk_total: disk.map_or(0, |d| d.total_space()),
        disk_free: disk.map_or(0, |d| d.available_space()),
        agents_running: n,
        agents_rss: rss,
    }
}
