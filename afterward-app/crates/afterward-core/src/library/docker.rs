//! Docker and OrbStack: images, stopped containers, volumes and build cache, listed one by one through the docker CLI.
//! Port of Cleanup/Docker.swift. Nothing here deletes files: removal runs `docker rm`, `docker rmi`, `docker volume rm`
//! or `docker builder prune`, and without `confirm` the reply only shows the exact commands and the sizes.
use super::trust::{docker_tier, Tier};
use super::*;

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Usage {
    pub kind: String,
    pub total: String,
    pub active: String,
    pub size: String,
    pub reclaimable: String,
}

#[derive(Serialize, Clone, Debug)]
pub struct Item {
    /// Unique across kinds, e.g. "images:nginx:latest". Pass these back to `docker_remove`.
    pub key: String,
    /// "images", "containers", "volumes" or "builder"
    pub kind: String,
    pub name: String,
    pub detail: String,
    pub bytes: u64,
    pub dangerous: bool,
    pub tier: Tier,
    pub command: String,
}

#[derive(Serialize, Clone, Debug)]
pub struct CacheRecord {
    pub id: String,
    pub description: String,
    pub kind: String,
    pub bytes: u64,
    pub in_use: bool,
    pub age: String,
}

#[derive(Serialize, Default, Debug)]
pub struct Report {
    pub installed: bool,
    pub running: bool,
    pub binary: Option<String>,
    pub runtime: Option<String>,
    pub error: Option<String>,
    pub usage: Vec<Usage>,
    pub items: Vec<Item>,
    pub cache: Vec<CacheRecord>,
    pub reclaimable_bytes: u64,
}

pub fn binary() -> Option<PathBuf> {
    let h = home();
    find_binary(
        "docker",
        &[
            PathBuf::from("/usr/local/bin/docker"),
            PathBuf::from("/opt/homebrew/bin/docker"),
            h.join(".orbstack/bin/docker"),
            PathBuf::from("/Applications/Docker.app/Contents/Resources/bin/docker"),
            PathBuf::from("/usr/bin/docker"),
        ],
    )
}

/// Docker prints sizes as text ("12.3GB (45%)", "0B (virtual 1.2GB)"). Take the first token.
pub fn parse_bytes(s: &str) -> u64 {
    let t = s.split_whitespace().next().unwrap_or("");
    for (u, m) in [("TB", 1e12), ("GB", 1e9), ("MB", 1e6), ("kB", 1e3), ("KB", 1e3), ("B", 1.0)] {
        if let Some(n) = t.strip_suffix(u) {
            return (n.parse::<f64>().unwrap_or(0.0) * m) as u64;
        }
    }
    0
}

fn lines(out: &str) -> Vec<Value> {
    out.lines().filter_map(|l| serde_json::from_str::<Value>(l.trim()).ok()).collect()
}
fn s(v: &Value, k: &str) -> String {
    v.get(k).and_then(Value::as_str).unwrap_or("").to_string()
}
fn count(v: &Value, k: &str) -> i64 {
    v.get(k).and_then(|x| x.as_i64().or_else(|| x.as_str().and_then(|t| t.trim().parse().ok()))).unwrap_or(0)
}

pub fn parse_usage(out: &str) -> Vec<Usage> {
    lines(out)
        .iter()
        .map(|o| Usage {
            kind: s(o, "Type"),
            total: s(o, "TotalCount"),
            active: s(o, "Active"),
            size: s(o, "Size"),
            reclaimable: s(o, "Reclaimable"),
        })
        .collect()
}

/// Everything a prune of each kind would remove. `ps` is `docker ps -a -s --format {{json .}}`; `df` is the single JSON
/// object from `docker system df -v --format {{json .}}` (images and volumes know how many containers use them).
pub fn removable(ps: &str, df: &Value) -> (Vec<Item>, Vec<CacheRecord>) {
    let mut out = vec![];
    for c in lines(ps) {
        let status = s(&c, "Status");
        if !status.starts_with("Up") {
            let id = s(&c, "ID");
            out.push(Item {
                key: format!("containers:{id}"),
                kind: "containers".into(),
                name: {
                    let n = s(&c, "Names");
                    if n.is_empty() {
                        "container".into()
                    } else {
                        n
                    }
                },
                detail: format!("{} · {}", s(&c, "Image"), status),
                bytes: parse_bytes(&s(&c, "Size")),
                dangerous: false,
                tier: docker_tier("containers"),
                command: format!("docker rm {id}"),
            });
        }
    }
    for i in df.get("Images").and_then(Value::as_array).cloned().unwrap_or_default() {
        if count(&i, "Containers") != 0 {
            continue;
        }
        let (repo, tag, id) = (s(&i, "Repository"), s(&i, "Tag"), s(&i, "ID"));
        let tagged = !repo.is_empty() && repo != "<none>" && !tag.is_empty() && tag != "<none>";
        let reference = if tagged { format!("{repo}:{tag}") } else { id.clone() };
        let short = id.trim_start_matches("sha256:").chars().take(8).collect::<String>();
        let unique = s(&i, "UniqueSize");
        let detail = [s(&i, "CreatedSince"), if unique.is_empty() { String::new() } else { format!("{unique} not shared") }]
            .into_iter()
            .filter(|x| !x.is_empty())
            .collect::<Vec<_>>()
            .join(" · ");
        out.push(Item {
            key: format!("images:{reference}"),
            kind: "images".into(),
            name: if tagged { reference.clone() } else { format!("Untagged image {short}") },
            detail,
            bytes: parse_bytes(&if unique.is_empty() { s(&i, "Size") } else { unique.clone() }),
            dangerous: false,
            tier: docker_tier("images"),
            command: format!("docker rmi {reference}"),
        });
    }
    for v in df.get("Volumes").and_then(Value::as_array).cloned().unwrap_or_default() {
        if count(&v, "Links") != 0 {
            continue;
        }
        let name = s(&v, "Name");
        if name.is_empty() {
            continue;
        }
        out.push(Item {
            key: format!("volumes:{name}"),
            kind: "volumes".into(),
            detail: {
                let d = s(&v, "Driver");
                if d.is_empty() {
                    "local".into()
                } else {
                    d
                }
            },
            bytes: parse_bytes(&s(&v, "Size")),
            dangerous: true,
            tier: docker_tier("volumes"),
            command: format!("docker volume rm {name}"),
            name,
        });
    }
    let cache: Vec<CacheRecord> = df
        .get("BuildCache")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|b| CacheRecord {
            id: s(b, "ID"),
            description: s(b, "Description"),
            kind: s(b, "CacheType"),
            bytes: parse_bytes(&s(b, "Size")),
            in_use: b.get("InUse").map(|x| x.as_bool().unwrap_or_else(|| x.as_str() == Some("true"))).unwrap_or(false),
            age: s(b, "CreatedSince"),
        })
        .collect();
    (out, cache)
}

const T: Duration = Duration::from_secs(60);

fn runtime_of(bin: &str) -> Option<String> {
    let ctx = run(bin, &["context", "show"], Duration::from_secs(5));
    let c = ctx.out.trim().to_lowercase();
    if bin.contains(".orbstack") || c.contains("orbstack") {
        Some("OrbStack".into())
    } else if c.contains("desktop") || bin.contains("Docker.app") {
        Some("Docker Desktop".into())
    } else if ctx.ok && !c.is_empty() {
        Some(format!("Docker ({c})"))
    } else {
        None
    }
}

pub fn scan() -> Report {
    let Some(bin) = binary() else {
        return Report {
            error: Some("Docker is not installed. Install Docker Desktop or OrbStack to use this page.".into()),
            ..Default::default()
        };
    };
    let b = bin.to_string_lossy().into_owned();
    let mut rep = Report { installed: true, binary: Some(b.clone()), ..Default::default() };
    let usage = run(&b, &["system", "df", "--format", "{{json .}}"], T);
    if !usage.ok {
        rep.error = Some(if usage.timed_out {
            "Docker did not answer. Restart Docker Desktop or OrbStack, then refresh.".into()
        } else {
            "Docker is not running. Start Docker Desktop or OrbStack, then refresh.".into()
        });
        return rep;
    }
    rep.running = true;
    rep.runtime = runtime_of(&b);
    rep.usage = parse_usage(&usage.out);
    let ps = run(&b, &["ps", "-a", "-s", "--format", "{{json .}}"], T);
    let dfv = run(&b, &["system", "df", "-v", "--format", "{{json .}}"], T);
    let df: Value = serde_json::from_str(dfv.out.trim()).unwrap_or(Value::Null);
    let (mut items, cache) = removable(if ps.ok { &ps.out } else { "" }, &df);
    let cache_bytes = rep.usage.iter().find(|u| u.kind == "Build Cache").map(|u| parse_bytes(&u.reclaimable)).unwrap_or(0);
    if cache_bytes > 0 {
        items.push(Item {
            key: "builder:cache".into(),
            kind: "builder".into(),
            name: "Build cache".into(),
            detail: "Everything Docker saved from past builds".into(),
            bytes: cache_bytes,
            dangerous: false,
            tier: docker_tier("builder"),
            command: "docker builder prune -af".into(),
        });
    }
    rep.reclaimable_bytes = items.iter().map(|i| i.bytes).sum();
    rep.items = items;
    rep.cache = cache;
    rep
}

fn safe_arg(a: &str) -> bool {
    !a.is_empty() && !a.starts_with('-') && !a.contains(char::is_whitespace)
}

/// Arguments for the docker CLI behind one item. Never goes through a shell.
pub fn args_for(i: &Item) -> Option<Vec<String>> {
    let id = i.key.split_once(':').map(|x| x.1)?;
    if i.kind != "builder" && !safe_arg(id) {
        return None;
    }
    Some(match i.kind.as_str() {
        "images" => vec!["rmi".into(), id.into()],
        "containers" => vec!["rm".into(), id.into()],
        "volumes" => vec!["volume".into(), "rm".into(), id.into()],
        "builder" => vec!["builder".into(), "prune".into(), "-af".into()],
        _ => return None,
    })
}

/// `{ keys: ["images:nginx:latest", ..], confirm }`. Keys are checked against what Docker lists right now, so only items
/// that are still unused can be removed; docker itself also refuses anything in use.
pub fn remove(args: &Value) -> Result<Value, String> {
    let rep = scan();
    if !rep.running {
        return Err(rep.error.unwrap_or_else(|| "Docker is not running.".into()));
    }
    let bin = rep.binary.clone().unwrap_or_default();
    let exec = |a: &[String]| {
        let r: Vec<&str> = a.iter().map(String::as_str).collect();
        let r = run(&bin, &r, Duration::from_secs(300));
        (r.ok, if r.ok { r.out } else { format!("{}{}", r.err, r.out) })
    };
    crate::json(remove_with(args, &rep.items, &exec))
}

pub fn remove_with(args: &Value, items: &[Item], exec: &dyn Fn(&[String]) -> (bool, String)) -> Outcome {
    let mut out = Outcome::new(arg_bool(args, "confirm"));
    let mut chosen = vec![];
    for k in arg_strings(args, "keys") {
        match items.iter().find(|i| i.key == k) {
            None => out.skip(k, "Docker no longer lists this as unused."),
            Some(i) => match args_for(i) {
                None => out.skip(k, "The name is not safe to pass to docker."),
                Some(a) => {
                    out.items.push(Planned {
                        name: i.name.clone(),
                        path: i.key.clone(),
                        kind: i.kind.clone(),
                        bytes: i.bytes,
                        command: Some(format!("docker {}", a.join(" "))),
                    });
                    chosen.push(a);
                }
            },
        }
    }
    out.bytes = out.items.iter().map(|p| p.bytes).sum();
    if out.confirm {
        for (p, a) in out.items.clone().iter().zip(chosen) {
            afterward_task::progress((out.moved.len() + out.failed.len()) as u32, out.items.len() as u32, &p.name);
            let (ok, msg) = exec(&a);
            afterward_task::step(&p.path, ok);
            if ok {
                out.moved.push(p.path.clone());
                out.freed += p.bytes;
            } else {
                out.failed.push(Skip { path: p.path.clone(), reason: msg.trim().chars().take(160).collect() });
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::cell::RefCell;

    const PS: &str = r#"{"ID":"c1","Image":"redis:7","Names":"cache","Status":"Up 2 hours","Size":"0B (virtual 130MB)"}
{"ID":"c2","Image":"postgres:16","Names":"old-db","Status":"Exited (0) 3 weeks ago","Size":"12.5MB (virtual 420MB)"}"#;
    fn df() -> Value {
        json!({
          "Images": [
            {"Repository":"redis","Tag":"7","ID":"sha256:aaa","Containers":"1","UniqueSize":"130MB","Size":"130MB","CreatedSince":"2 months ago"},
            {"Repository":"nginx","Tag":"latest","ID":"sha256:bbbbbbbbbbbb","Containers":"0","UniqueSize":"1.2GB","Size":"1.3GB","CreatedSince":"3 weeks ago"},
            {"Repository":"<none>","Tag":"<none>","ID":"sha256:cccccccccccc","Containers":0,"UniqueSize":"300MB","Size":"300MB","CreatedSince":"1 year ago"}],
          "Volumes": [{"Name":"pgdata","Links":"0","Size":"2.5GB","Driver":"local"},{"Name":"inuse","Links":"1","Size":"1GB","Driver":"local"}],
          "BuildCache": [{"ID":"x1","CacheType":"regular","Description":"[3/5] RUN npm ci","Size":"480MB","InUse":false,"CreatedSince":"4 days ago"}]
        })
    }

    #[test]
    fn parses_docker_sizes() {
        assert_eq!(parse_bytes("12.3GB (45%)"), 12_300_000_000);
        assert_eq!(parse_bytes("0B (virtual 1.2GB)"), 0);
        assert_eq!(parse_bytes("415kB"), 415_000);
        assert_eq!(parse_bytes(""), 0);
    }

    #[test]
    fn lists_only_unused_things_one_by_one() {
        let (items, cache) = removable(PS, &df());
        let keys: Vec<&str> = items.iter().map(|i| i.key.as_str()).collect();
        assert_eq!(keys, ["containers:c2", "images:nginx:latest", "images:sha256:cccccccccccc", "volumes:pgdata"]);
        let vol = items.iter().find(|i| i.kind == "volumes").unwrap();
        assert!(vol.dangerous && vol.tier == Tier::OnlyHere && vol.bytes == 2_500_000_000);
        assert_eq!(items.iter().find(|i| i.key == "images:nginx:latest").unwrap().command, "docker rmi nginx:latest");
        assert_eq!(items.iter().find(|i| i.kind == "images" && i.name.starts_with("Untagged")).unwrap().name, "Untagged image cccccccc");
        assert_eq!(cache.len(), 1);
        assert_eq!(cache[0].bytes, 480_000_000);
    }

    #[test]
    fn usage_rows_parse() {
        let u = parse_usage("{\"Type\":\"Images\",\"TotalCount\":\"5\",\"Active\":\"2\",\"Size\":\"3GB\",\"Reclaimable\":\"1GB (33%)\"}\n");
        assert_eq!(u[0].reclaimable, "1GB (33%)");
    }

    #[test]
    fn removal_shows_exact_commands_and_runs_nothing_without_confirm() {
        let (items, _) = removable(PS, &df());
        let calls = RefCell::new(vec![]);
        let exec = |a: &[String]| {
            calls.borrow_mut().push(a.join(" "));
            (a[0] != "rmi", "no".to_string())
        };
        let dry =
            remove_with(&json!({ "keys": ["images:nginx:latest", "volumes:pgdata", "containers:c1", "images:--all"] }), &items, &exec);
        assert!(calls.borrow().is_empty());
        assert_eq!(
            dry.items.iter().map(|i| i.command.clone().unwrap()).collect::<Vec<_>>(),
            ["docker rmi nginx:latest", "docker volume rm pgdata"]
        );
        assert_eq!(dry.skipped.len(), 2, "a running container and an unknown key are refused");
        assert_eq!(dry.bytes, 1_200_000_000 + 2_500_000_000);
        let done = remove_with(&json!({ "confirm": true, "keys": ["images:nginx:latest", "volumes:pgdata"] }), &items, &exec);
        assert_eq!(calls.borrow().as_slice(), ["rmi nginx:latest", "volume rm pgdata"]);
        assert_eq!(done.moved, ["volumes:pgdata"]);
        assert_eq!(done.failed.len(), 1);
    }

    #[test]
    fn option_looking_names_are_never_passed_on() {
        let item = Item {
            key: "images:--force".into(),
            kind: "images".into(),
            name: "x".into(),
            detail: String::new(),
            bytes: 0,
            dangerous: false,
            tier: Tier::Rebuildable,
            command: String::new(),
        };
        assert!(args_for(&item).is_none());
    }
}
