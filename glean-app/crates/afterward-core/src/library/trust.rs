//! Cleanup asks one question of everything it finds: what happens if I lose this? The answer is a tier, and the tier
//! decides what is preselected. Port of the `Tier` half of Cleanup/Trust.swift. The workspace planner, basket and
//! restore log in that file belong to the workspaces module, not here.
use serde::Serialize;
use std::path::Path;

#[derive(Serialize, Clone, Copy, PartialEq, Eq, Debug)]
#[serde(rename_all = "camelCase")]
pub enum Tier {
    Rebuildable,
    OnRemote,
    OnlyHere,
}

impl Tier {
    pub fn title(self) -> &'static str {
        match self {
            Tier::Rebuildable => "Rebuildable",
            Tier::OnRemote => "On a remote",
            Tier::OnlyHere => "Only here",
        }
    }
    pub fn meaning(self) -> &'static str {
        match self {
            Tier::Rebuildable => "it downloads or rebuilds when needed",
            Tier::OnRemote => "a copy is somewhere else",
            Tier::OnlyHere => "nowhere else has it",
        }
    }
    pub fn is_safe(self) -> bool {
        self != Tier::OnlyHere
    }
}

#[derive(Serialize)]
pub struct TierInfo {
    pub id: Tier,
    pub title: &'static str,
    pub meaning: &'static str,
    pub safe: bool,
}

pub fn tiers() -> Vec<TierInfo> {
    [Tier::Rebuildable, Tier::OnRemote, Tier::OnlyHere]
        .into_iter()
        .map(|t| TierInfo { id: t, title: t.title(), meaning: t.meaning(), safe: t.is_safe() })
        .collect()
}

/// Installers can be fetched again; everything else is only here unless iCloud holds a copy.
pub fn file_tier(path: &Path, home: &Path, in_cloud: bool) -> Tier {
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_lowercase();
    if in_cloud {
        Tier::OnRemote
    } else if (ext == "dmg" || ext == "pkg") && path.starts_with(home.join("Downloads")) {
        Tier::Rebuildable
    } else {
        Tier::OnlyHere
    }
}

pub fn file_regret(t: Tier, in_cloud: bool) -> &'static str {
    if in_cloud {
        "In iCloud"
    } else if t == Tier::Rebuildable {
        "Download again"
    } else {
        "Only here"
    }
}

/// Folders that can hold the person's own data, as opposed to things the app rebuilds.
pub fn leftover_holds_data(kind: &str) -> bool {
    ["Application Support", "Containers", "Group Containers"].contains(&kind)
}

pub fn leftover_tier(kind: &str) -> Tier {
    if leftover_holds_data(kind) {
        Tier::OnlyHere
    } else {
        Tier::Rebuildable
    }
}

/// Models that a package manager downloads again are rebuildable; anything else may be someone's own training run.
pub fn model_tier(source: &str) -> Tier {
    if matches!(source, "ollama" | "huggingface") {
        Tier::Rebuildable
    } else {
        Tier::OnlyHere
    }
}

pub fn docker_tier(kind: &str) -> Tier {
    if matches!(kind, "images" | "builder") {
        Tier::Rebuildable
    } else {
        Tier::OnlyHere
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn tiers_follow_the_swift_rules() {
        let home = Path::new("/h");
        assert_eq!(file_tier(Path::new("/h/Downloads/Xcode.dmg"), home, false), Tier::Rebuildable);
        assert_eq!(file_tier(Path::new("/h/Movies/a.dmg"), home, false), Tier::OnlyHere);
        assert_eq!(file_tier(Path::new("/h/Movies/a.mov"), home, true), Tier::OnRemote);
        assert_eq!(leftover_tier("Application Support"), Tier::OnlyHere);
        assert_eq!(leftover_tier("Caches"), Tier::Rebuildable);
        assert!(!Tier::OnlyHere.is_safe());
        assert_eq!(docker_tier("volumes"), Tier::OnlyHere);
    }
}
