//! Docker and OrbStack totals, read through the `docker` CLI. Port of the numbers AgentData.swift needs.
use super::util::*;
use serde::Serialize;

#[derive(Debug, Clone, Serialize, Default)]
pub struct Usage {
    pub state: String,
    pub total: Option<u64>,
    pub reclaimable: Option<u64>,
    pub build_cache: Option<u64>,
}

/// "1.2GB (45%)" or "512MB" or "0B" → bytes.
pub fn parse_bytes(s: &str) -> u64 {
    let t = s.split('(').next().unwrap_or("").trim();
    let split = t.find(|c: char| c.is_alphabetic()).unwrap_or(t.len());
    let n: f64 = t[..split].trim().parse().unwrap_or(0.0);
    let m = match t[split..].trim().to_uppercase().as_str() {
        "KB" | "K" => 1e3,
        "MB" | "M" => 1e6,
        "GB" | "G" => 1e9,
        "TB" | "T" => 1e12,
        _ => 1.0,
    };
    (n * m) as u64
}

pub fn usage() -> Usage {
    let (code, out) = run_out_timeout("docker", &["system", "df", "--format", "{{json .}}"], None, 20);
    if code == -1 {
        return Usage { state: "Not installed".into(), ..Default::default() };
    }
    if code != 0 {
        return Usage { state: "Not running".into(), ..Default::default() };
    }
    let rows: Vec<serde_json::Value> = out.lines().filter_map(|l| serde_json::from_str(l).ok()).collect();
    let g = |r: &serde_json::Value, k: &str| parse_bytes(r[k].as_str().unwrap_or(""));
    Usage {
        state: String::new(),
        total: Some(rows.iter().map(|r| g(r, "Size")).sum()),
        reclaimable: Some(rows.iter().map(|r| g(r, "Reclaimable")).sum()),
        build_cache: rows.iter().find(|r| r["Type"].as_str().unwrap_or("").to_lowercase().contains("build")).map(|r| g(r, "Reclaimable")),
    }
}

/// Docker's own cache pruning. Only called after confirmation, and only for the build cache.
pub fn prune_build_cache(keep_gb: u32) -> bool {
    run("docker", &["builder", "prune", "-f", "--keep-storage", &format!("{keep_gb}GB")], None).0 == 0
}

#[cfg(test)]
mod tests {
    #[test]
    fn parses_docker_sizes() {
        assert_eq!(super::parse_bytes("1.5GB (45%)"), 1_500_000_000);
        assert_eq!(super::parse_bytes("512MB"), 512_000_000);
        assert_eq!(super::parse_bytes("0B"), 0);
        assert_eq!(super::parse_bytes(""), 0);
    }
}
