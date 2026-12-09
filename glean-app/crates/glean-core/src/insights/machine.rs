//! What agents cost this Mac: CPU, memory, swap, disk, network, power, and the processes behind them. Cross-platform
//! through `sysinfo`; battery details and per-process energy impact are macOS-only and absent elsewhere.
//! Port of Insights/System.swift and Core/Processes.swift.
use serde::Serialize;
use std::{
    collections::HashMap,
    sync::{Mutex, OnceLock},
    time::{Duration, Instant},
};
use sysinfo::{Disks, Networks, Pid, ProcessesToUpdate, Signal, System};

const DEV_NAMES: [&str; 18] = [
    "rust-analyzer",
    "rustc",
    "cargo",
    "node",
    "tsserver",
    "esbuild",
    "Cursor",
    "Code",
    "Docker",
    "OrbStack",
    "claude",
    "codex",
    "java",
    "gradle",
    "Xcode",
    "SourceKit",
    "lldb",
    "python",
];
const AGENT_NAMES: [&str; 9] = ["claude", "codex", "opencode", "cursor-agent", "goose", "aider", "gemini", "pi", "grok"];

#[derive(Debug, Clone, Serialize, Default)]
pub struct MachineInfo {
    pub model: String,
    pub chip: String,
    pub cores: usize,
    pub memory: u64,
    pub os: String,
    pub uptime: u64,
}

#[derive(Debug, Clone, Serialize)]
pub struct Battery {
    pub level: f64,
    pub charging: bool,
    pub on_ac: bool,
    pub minutes_remaining: Option<u32>,
    pub cycles: Option<u32>,
    pub health_percent: Option<u32>,
    pub temperature_c: Option<f64>,
}

#[derive(Debug, Clone, Serialize, Default)]
pub struct Snapshot {
    pub cpu_total: f64,
    pub cores: Vec<f64>,
    pub load: [f64; 3],
    pub mem_total: u64,
    pub mem_used: u64,
    pub mem_available: u64,
    pub swap_used: u64,
    pub swap_total: u64,
    /// 1 normal, 2 warning, 4 critical (macOS only; 1 elsewhere).
    pub pressure: u8,
    pub disk_total: u64,
    pub disk_used: u64,
    pub net_down: f64,
    pub net_up: f64,
    pub battery: Option<Battery>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Group {
    pub name: String,
    pub pids: Vec<u32>,
    pub rss: u64,
    pub cpu: f64,
    pub dev: bool,
    pub agent: bool,
}

#[derive(Debug, Clone, Serialize, Default)]
pub struct Tip {
    pub text: String,
    pub action: Option<String>,
    pub goto: Option<(String, String)>,
}
#[derive(Debug, Clone, Serialize, Default)]
pub struct Health {
    pub score: i32,
    pub reason: String,
    pub tips: Vec<Tip>,
}

/// "/Applications/Cursor.app/Contents/..." -> "Cursor"; plain binaries -> basename.
pub fn group_name(cmd: &str) -> String {
    if let Some(i) = cmd.find(".app/") {
        let head = &cmd[..i];
        return head.rsplit('/').next().unwrap_or("app").replace(" Helper", "");
    }
    let first = cmd.split(' ').next().unwrap_or(cmd);
    first.rsplit('/').next().unwrap_or(first).to_string()
}

pub fn evaluate(s: &Snapshot, top_cpu: Option<&str>, top_mem: Option<&str>) -> Health {
    let mut penalties: Vec<(i32, &str)> = Vec::new();
    let mut tips: Vec<Tip> = Vec::new();
    if s.cpu_total >= 0.9 {
        penalties.push((25, "CPU saturated"));
        tips.push(Tip {
            text: format!("The CPU is maxed out{}", top_cpu.map_or(".".into(), |t| format!(". {t} is using the most."))),
            ..Default::default()
        });
    } else if s.cpu_total >= 0.75 {
        penalties.push((12, "CPU busy"));
    }
    if s.pressure >= 4 {
        penalties.push((25, "Memory pressure critical"));
    } else if s.pressure >= 2 {
        penalties.push((12, "Memory pressure"));
    } else if s.mem_total > 0 && (s.mem_available as f64 / s.mem_total as f64) < 0.1 {
        penalties.push((10, "Low free memory"));
    }
    if s.swap_used > 8_000_000_000 {
        penalties.push((20, "Swap heavy"));
    } else if s.swap_used > 4_000_000_000 {
        penalties.push((10, "Swap in use"));
    }
    if s.swap_used > 4_000_000_000 || s.pressure >= 2 {
        tips.push(Tip {
            text: format!(
                "Memory is overcommitted. {}Quit apps you aren't using.",
                top_mem.map_or(String::new(), |t| format!("{t} holds the most. "))
            ),
            ..Default::default()
        });
    }
    if s.disk_total > 0 {
        let free = s.disk_total.saturating_sub(s.disk_used) as f64 / s.disk_total as f64;
        let go = || Some(("cleanup".to_string(), "overview".to_string()));
        if free < 0.08 {
            penalties.push((25, "Disk almost full"));
            tips.push(Tip { text: "Free space is under 8%.".into(), action: Some("Find what to clean".into()), goto: go() });
        } else if free < 0.15 {
            penalties.push((12, "Low disk space"));
            tips.push(Tip { text: "Free space is under 15%.".into(), action: Some("Find what to clean".into()), goto: go() });
        }
    }
    if let Some(b) = &s.battery {
        if !b.on_ac && b.level < 0.15 {
            penalties.push((10, "Battery low"));
            tips.push(Tip { text: "Battery is under 15% and unplugged.".into(), ..Default::default() });
        }
        if b.health_percent.is_some_and(|h| h < 80) {
            penalties.push((4, "Battery worn"));
        }
    }
    Health {
        score: (100 - penalties.iter().map(|p| p.0).sum::<i32>()).max(0),
        reason: penalties
            .iter()
            .fold(None::<&(i32, &str)>, |best, p| if best.is_none_or(|b| p.0 > b.0) { Some(p) } else { best })
            .map_or("Healthy", |p| p.1)
            .to_string(),
        tips: tips.into_iter().take(3).collect(),
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// Sampling

struct Sampler {
    sys: System,
    nets: Networks,
    last: Option<Instant>,
}
fn sampler() -> &'static Mutex<Sampler> {
    static S: OnceLock<Mutex<Sampler>> = OnceLock::new();
    S.get_or_init(|| Mutex::new(Sampler { sys: System::new(), nets: Networks::new_with_refreshed_list(), last: None }))
}

#[derive(Debug, Clone, Serialize)]
pub struct Sample {
    pub machine: MachineInfo,
    pub snapshot: Snapshot,
    pub health: Health,
    pub groups: Vec<Group>,
    pub agents: AgentCost,
    pub energy_supported: bool,
}

#[derive(Debug, Clone, Serialize, Default)]
pub struct AgentCost {
    pub running: usize,
    pub rss: u64,
    pub cpu: f64,
    pub mem_share: f64,
    pub by_agent: Vec<Group>,
}

/// CPU and network are rates between two samples. The first call primes the counters and waits one sampling interval.
pub fn sample() -> Sample {
    let mut g = sampler().lock().unwrap();
    let (machine, snapshot, groups) = {
        let s = &mut *g;
        let primed = s.last.is_some();
        s.sys.refresh_cpu_usage();
        s.sys.refresh_processes(ProcessesToUpdate::All, true);
        s.nets.refresh(true);
        if !primed {
            std::thread::sleep(sysinfo::MINIMUM_CPU_UPDATE_INTERVAL.max(Duration::from_millis(250)));
            s.sys.refresh_cpu_usage();
            s.sys.refresh_processes(ProcessesToUpdate::All, true);
            s.nets.refresh(true);
        }
        let dt = if primed { s.last.map_or(1.0, |t| t.elapsed().as_secs_f64().max(0.2)) } else { 0.25 };
        s.last = Some(Instant::now());
        s.sys.refresh_memory();

        let mut snap = Snapshot { pressure: 1, ..Default::default() };
        snap.cores = s.sys.cpus().iter().map(|c| (c.cpu_usage() as f64 / 100.0).clamp(0.0, 1.0)).collect();
        snap.cpu_total = (s.sys.global_cpu_usage() as f64 / 100.0).clamp(0.0, 1.0);
        let l = System::load_average();
        snap.load = [l.one, l.five, l.fifteen];
        snap.mem_total = s.sys.total_memory();
        snap.mem_used = s.sys.used_memory();
        snap.mem_available = s.sys.available_memory();
        // sysinfo reports no available memory on some macOS versions.
        if snap.mem_available == 0 {
            snap.mem_available = snap.mem_total.saturating_sub(snap.mem_used);
        }
        snap.swap_total = s.sys.total_swap();
        snap.swap_used = s.sys.used_swap();
        snap.pressure = pressure();
        let disks = Disks::new_with_refreshed_list();
        let disk = disks
            .list()
            .iter()
            .find(|d| d.mount_point().to_str() == Some("/System/Volumes/Data"))
            .or_else(|| disks.list().iter().find(|d| d.mount_point().to_str() == Some("/")))
            .or_else(|| disks.list().first());
        if let Some(d) = disk {
            snap.disk_total = d.total_space();
            snap.disk_used = d.total_space().saturating_sub(d.available_space());
        }
        // Physical interfaces only: tunnels would double-count VPN traffic.
        let (mut down, mut up) = (0u64, 0u64);
        for (name, n) in s.nets.iter() {
            if cfg!(target_os = "macos") && !name.starts_with("en") {
                continue;
            }
            if name.starts_with("lo") {
                continue;
            }
            down += n.received();
            up += n.transmitted();
        }
        snap.net_down = down as f64 / dt;
        snap.net_up = up as f64 / dt;
        snap.battery = battery();

        let ps = ps_cpu();
        let mut map: HashMap<String, Group> = HashMap::new();
        for (pid, p) in s.sys.processes() {
            let exe = p.exe().map(|e| e.to_string_lossy().to_string()).unwrap_or_default();
            let pname = p.name().to_string_lossy().to_string();
            let name = group_name(if exe.is_empty() { &pname } else { &exe });
            let lower = name.to_lowercase();
            let e = map.entry(name.clone()).or_insert_with(|| Group {
                dev: DEV_NAMES.iter().any(|d| lower.contains(&d.to_lowercase())),
                agent: AGENT_NAMES.contains(&lower.as_str()),
                name,
                pids: vec![],
                rss: 0,
                cpu: 0.0,
            });
            e.pids.push(pid.as_u32());
            e.rss += p.memory();
            e.cpu += ps.as_ref().and_then(|m| m.get(&pid.as_u32()).copied()).unwrap_or_else(|| p.cpu_usage() as f64);
        }
        let mut groups: Vec<Group> = map.into_values().collect();
        groups.sort_by(|a, b| b.rss.cmp(&a.rss).then(a.name.cmp(&b.name)));
        (info(&s.sys), snap, groups)
    };
    drop(g);
    let top_cpu = groups
        .iter()
        .max_by(|a, b| a.cpu.partial_cmp(&b.cpu).unwrap_or(std::cmp::Ordering::Equal))
        .map(|g| format!("{} ({}%)", g.name, g.cpu.round()));
    let top_mem = groups.first().map(|g| format!("{} ({})", g.name, gb(g.rss)));
    let health = evaluate(&snapshot, top_cpu.as_deref(), top_mem.as_deref());
    let by_agent: Vec<Group> = groups.iter().filter(|g| g.agent).cloned().collect();
    let agents = AgentCost {
        running: by_agent.iter().map(|g| g.pids.len()).sum(),
        rss: by_agent.iter().map(|g| g.rss).sum(),
        cpu: by_agent.iter().map(|g| g.cpu).sum(),
        mem_share: if snapshot.mem_total > 0 {
            by_agent.iter().map(|g| g.rss).sum::<u64>() as f64 / snapshot.mem_total as f64
        } else {
            0.0
        },
        by_agent,
    };
    Sample { machine, snapshot, health, groups: groups.into_iter().take(25).collect(), agents, energy_supported: cfg!(target_os = "macos") }
}

/// Per-process CPU. sysinfo's per-process figure is unreliable on Apple Silicon, so ask `ps` there.
#[cfg(target_os = "macos")]
fn ps_cpu() -> Option<HashMap<u32, f64>> {
    let t = run("/bin/ps", &["-Ao", "pid=,pcpu="])?;
    Some(
        t.lines()
            .filter_map(|l| {
                let mut w = l.split_whitespace();
                Some((w.next()?.parse().ok()?, w.next()?.parse().ok()?))
            })
            .collect(),
    )
}
#[cfg(not(target_os = "macos"))]
fn ps_cpu() -> Option<HashMap<u32, f64>> {
    None
}

fn gb(b: u64) -> String {
    format!("{:.1} GB", b as f64 / 1_073_741_824.0)
}

fn info(sys: &System) -> MachineInfo {
    MachineInfo {
        model: model(),
        chip: sys.cpus().first().map(|c| c.brand().trim().to_string()).unwrap_or_default(),
        cores: sys.cpus().len(),
        memory: sys.total_memory(),
        os: match (System::name(), System::os_version()) {
            (Some(n), Some(v)) => format!("{} {v}", if n == "Darwin" { "macOS" } else { &n }),
            (Some(n), None) => n,
            _ => String::new(),
        },
        uptime: System::uptime(),
    }
}

fn run(cmd: &str, args: &[&str]) -> Option<String> {
    let o = std::process::Command::new(cmd).args(args).output().ok()?;
    o.status.success().then(|| String::from_utf8_lossy(&o.stdout).to_string())
}

#[cfg(target_os = "macos")]
fn model() -> String {
    run("/usr/sbin/ioreg", &["-rd1", "-c", "IOPlatformExpertDevice"])
        .and_then(|t| t.lines().find(|l| l.contains("\"product-name\"")).and_then(|l| l.split('"').nth(3).map(String::from)))
        .or_else(|| run("/usr/sbin/sysctl", &["-n", "hw.model"]).map(|s| s.trim().to_string()))
        .unwrap_or_else(|| "Mac".into())
}
#[cfg(not(target_os = "macos"))]
fn model() -> String {
    System::host_name().unwrap_or_else(|| "Computer".into())
}

#[cfg(target_os = "macos")]
fn pressure() -> u8 {
    run("/usr/sbin/sysctl", &["-n", "kern.memorystatus_vm_pressure_level"]).and_then(|s| s.trim().parse().ok()).unwrap_or(1)
}
#[cfg(not(target_os = "macos"))]
fn pressure() -> u8 {
    1
}

/// Parse `pmset -g batt` and, for cycles, health and temperature, `ioreg -rn AppleSmartBattery`.
pub fn parse_pmset(text: &str) -> Option<Battery> {
    let line = text.lines().find(|l| l.contains("InternalBattery"))?;
    let pct = line.split('\t').nth(1).unwrap_or(line);
    let level = pct.split('%').next()?.trim().rsplit(|c: char| !c.is_ascii_digit()).next()?.parse::<f64>().ok()? / 100.0;
    let charging = line.contains("; charging");
    let on_ac = text.contains("'AC Power'");
    let minutes_remaining = line.split(';').find_map(|p| {
        let p = p.trim();
        let (h, m) = p.split_whitespace().next()?.split_once(':')?;
        Some(h.parse::<u32>().ok()? * 60 + m.parse::<u32>().ok()?).filter(|m| *m > 0)
    });
    Some(Battery { level, charging, on_ac, minutes_remaining, cycles: None, health_percent: None, temperature_c: None })
}

pub fn parse_ioreg_battery(text: &str, b: &mut Battery) {
    let num = |k: &str| {
        text.lines().find_map(|l| {
            let l = l.trim();
            l.strip_prefix(&format!("\"{k}\" = ")).and_then(|v| v.trim().parse::<f64>().ok())
        })
    };
    b.cycles = num("CycleCount").map(|v| v as u32);
    if let (Some(design), Some(raw)) = (num("DesignCapacity"), num("AppleRawMaxCapacity")) {
        if design > 0.0 && raw > 0.0 {
            b.health_percent = Some((raw / design * 100.0).round() as u32);
        }
    }
    b.temperature_c = num("Temperature").map(|t| t / 100.0);
}

#[cfg(target_os = "macos")]
fn battery() -> Option<Battery> {
    let mut b = parse_pmset(&run("/usr/bin/pmset", &["-g", "batt"])?)?;
    if let Some(t) = run("/usr/sbin/ioreg", &["-rn", "AppleSmartBattery"]) {
        parse_ioreg_battery(&t, &mut b);
    }
    Some(b)
}
#[cfg(not(target_os = "macos"))]
fn battery() -> Option<Battery> {
    None
}

// ---------------------------------------------------------------------------------------------------------------------
// Energy impact (macOS `top`), measured on demand because it takes a couple of seconds

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct EnergyRow {
    pub name: String,
    pub power: f64,
    pub cpu: f64,
    pub agent: bool,
    pub dev: bool,
}

/// Parse the last sample of `top -l 2 -stats pid,command,cpu,mem,power`. The command may contain spaces, so read from the right.
pub fn parse_top(text: &str) -> Vec<EnergyRow> {
    let start = text.rfind("\nPID").map(|i| i + 1).unwrap_or(0);
    let mut by: HashMap<String, EnergyRow> = HashMap::new();
    for line in text[start..].lines().skip(1) {
        let t: Vec<&str> = line.split_whitespace().collect();
        if t.len() < 5 || t[0].parse::<u32>().is_err() {
            continue;
        }
        let n = t.len();
        let (Ok(power), Ok(cpu)) = (t[n - 1].parse::<f64>(), t[n - 3].parse::<f64>()) else { continue };
        let name = t[1..n - 3].join(" ").split(" Helper").next().unwrap_or("").to_string();
        let lower = name.to_lowercase();
        let e = by.entry(name.clone()).or_insert(EnergyRow {
            agent: AGENT_NAMES.contains(&lower.as_str()),
            dev: DEV_NAMES.iter().any(|d| lower.contains(&d.to_lowercase())),
            name,
            power: 0.0,
            cpu: 0.0,
        });
        e.power += power;
        e.cpu += cpu;
    }
    let mut v: Vec<EnergyRow> = by.into_values().collect();
    v.sort_by(|a, b| b.power.partial_cmp(&a.power).unwrap_or(std::cmp::Ordering::Equal).then(a.name.cmp(&b.name)));
    v
}

#[cfg(target_os = "macos")]
pub fn energy() -> Option<Vec<EnergyRow>> {
    run("/usr/bin/top", &["-l", "2", "-n", "40", "-o", "power", "-stats", "pid,command,cpu,mem,power"])
        .map(|t| parse_top(&t).into_iter().take(15).collect())
}
#[cfg(not(target_os = "macos"))]
pub fn energy() -> Option<Vec<EnergyRow>> {
    None
}

// ---------------------------------------------------------------------------------------------------------------------
// Quit

#[derive(Debug, Serialize, PartialEq)]
pub struct QuitResult {
    pub name: String,
    pub processes: usize,
    pub quit: usize,
    pub dry_run: bool,
}

/// Ask every process of an app to quit (SIGTERM). Defaults to a dry run; pass `confirm` to act.
pub fn quit_pids(name: &str, pids: &[u32], confirm: bool) -> QuitResult {
    if !confirm {
        return QuitResult { name: name.into(), processes: pids.len(), quit: 0, dry_run: true };
    }
    let mut sys = System::new();
    let ids: Vec<Pid> = pids.iter().map(|p| Pid::from_u32(*p)).collect();
    sys.refresh_processes(ProcessesToUpdate::Some(&ids), true);
    let quit = ids.iter().filter(|id| sys.process(**id).and_then(|p| p.kill_with(Signal::Term)).unwrap_or(false)).count();
    QuitResult { name: name.into(), processes: pids.len(), quit, dry_run: false }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn group_names() {
        assert_eq!(group_name("/Applications/Cursor.app/Contents/MacOS/Cursor"), "Cursor");
        assert_eq!(group_name("/Applications/Slack.app/Contents/Frameworks/Slack Helper.app/Contents/MacOS/Slack Helper"), "Slack");
        assert_eq!(group_name("/usr/local/bin/claude --resume"), "claude");
        assert_eq!(group_name("rust-analyzer"), "rust-analyzer");
    }

    fn snap() -> Snapshot {
        Snapshot { mem_total: 100, mem_available: 50, disk_total: 100, disk_used: 40, pressure: 1, ..Default::default() }
    }

    #[test]
    fn health_scores_and_tips() {
        assert_eq!((evaluate(&snap(), None, None).score, evaluate(&snap(), None, None).reason.as_str()), (100, "Healthy"));
        let mut s = snap();
        s.cpu_total = 0.95;
        s.swap_used = 9_000_000_000;
        s.disk_used = 95;
        let h = evaluate(&s, Some("node (80%)"), Some("Chrome (3.0 GB)"));
        assert_eq!(h.score, 100 - 25 - 20 - 25);
        assert_eq!(h.reason, "CPU saturated");
        assert_eq!(h.tips.len(), 3);
        assert!(h.tips[0].text.contains("node (80%)"));
        assert_eq!(h.tips[2].goto.as_ref().unwrap().0, "cleanup");
        s.pressure = 4;
        s.cpu_total = 0.95;
        s.swap_used = 9_000_000_000;
        s.disk_used = 99;
        assert_eq!(evaluate(&s, None, None).score, 5); // 100 - 25 - 25 - 20 - 25
    }

    #[test]
    fn parses_pmset_and_ioreg() {
        let p = "Now drawing from 'Battery Power'\n -InternalBattery-0 (id=1)\t78%; discharging; 6:52 remaining present: true\n";
        let b = parse_pmset(p).unwrap();
        assert_eq!((b.level, b.charging, b.on_ac, b.minutes_remaining), (0.78, false, false, Some(412)));
        let ac = "Now drawing from 'AC Power'\n -InternalBattery-0 (id=1)\t80%; AC attached; not charging present: true\n";
        let b2 = parse_pmset(ac).unwrap();
        assert!(b2.on_ac && !b2.charging && b2.minutes_remaining.is_none());
        let mut b = b;
        parse_ioreg_battery(
            "    \"Temperature\" = 3085\n    \"DesignCapacity\" = 8579\n    \"CycleCount\" = 280\n    \"AppleRawMaxCapacity\" = 7441\n",
            &mut b,
        );
        assert_eq!((b.cycles, b.health_percent, b.temperature_c), (Some(280), Some(87), Some(30.85)));
        assert!(parse_pmset("Now drawing from 'AC Power'\n").is_none());
    }

    #[test]
    fn parses_top_energy_from_the_last_sample() {
        let t = "Processes: 1\n\nPID    COMMAND          %CPU MEM    POWER\n1      launchd          99.0 23M    99.0\n\nPROCESSES\nPID    COMMAND          %CPU MEM    POWER\n23848  OrbStack Helper  23.8 4477M+ 23.8 \n29940  Claude           21.4 557M-  21.4 \n14457  claude           3.8  336M+  3.8  \n14458  claude           1.0  1M  1.0\n";
        let rows = parse_top(t);
        assert_eq!(rows[0].name, "OrbStack");
        let c = rows.iter().find(|r| r.name == "claude").unwrap();
        assert!((c.power - 4.8).abs() < 1e-9 && c.agent);
        assert!(!rows.iter().any(|r| r.name == "launchd"));
    }

    #[test]
    fn quit_defaults_to_a_dry_run_and_terminates_only_with_confirm() {
        let mut child = std::process::Command::new("sleep").arg("30").spawn().unwrap();
        let pid = child.id();
        let dry = quit_pids("sleep", &[pid], false);
        assert_eq!(dry, QuitResult { name: "sleep".into(), processes: 1, quit: 0, dry_run: true });
        assert!(child.try_wait().unwrap().is_none());
        let r = quit_pids("sleep", &[pid], true);
        assert_eq!(r.quit, 1);
        let status = child.wait().unwrap();
        assert!(!status.success());
    }

    #[test]
    fn sample_reads_this_machine() {
        let s = sample();
        assert!(s.snapshot.mem_total > 0 && !s.groups.is_empty());
        assert!(s.snapshot.cpu_total >= 0.0 && s.snapshot.cpu_total <= 1.0);
    }
}
