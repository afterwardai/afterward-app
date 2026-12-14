//! Local AI models and caches: Ollama, LM Studio, Hugging Face (including MLX repos), llama.cpp, ComfyUI, Whisper,
//! Jan and GPT4All, plus folders you add. Port of Cleanup/LocalModels.swift. Models are removed with the Trash, except
//! Ollama's, which go through `ollama rm` so layers other models share are kept.
use super::trust::{model_tier, Tier};
use super::*;
use crate::base::parallel::par_map;
use serde_json::json;
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::io::{Read, Seek, SeekFrom};

pub const SOURCES: [(&str, &str); 8] = [
    ("ollama", "Ollama"),
    ("lmstudio", "LM Studio"),
    ("huggingface", "Hugging Face"),
    ("llamacpp", "llama.cpp"),
    ("comfyui", "ComfyUI"),
    ("whisper", "Whisper"),
    ("apps", "Jan and GPT4All"),
    ("folders", "Your folders"),
];
const WEIGHT_EXTS: [&str; 7] = ["gguf", "safetensors", "ckpt", "pt", "pth", "bin", "mlx"];
const MIN_FILE: u64 = 20_000_000;
const MIN_DUP: u64 = 50_000_000;

#[derive(Serialize, Clone, Debug)]
pub struct Model {
    pub id: String,
    pub path: String,
    pub shown_path: String,
    pub name: String,
    pub source: String,
    pub source_label: String,
    pub bytes: u64,
    /// Bytes on this disk. Zero for a model that already lives on another drive behind a link.
    pub local_bytes: u64,
    pub format: String,
    pub modified: Option<String>,
    pub last_used: Option<String>,
    pub days_unused: Option<i64>,
    pub ollama_tag: Option<String>,
    pub linked_to: Option<String>,
    pub is_dir: bool,
    pub big: bool,
    pub can_move: bool,
    pub tier: Tier,
    pub duplicate: bool,
    pub dup_group: Option<usize>,
    pub duplicate_of: Vec<String>,
    pub advice: Option<String>,
}

struct Found {
    m: Model,
    fp: Option<(PathBuf, u64)>,
}

pub struct Roots {
    pub ollama: PathBuf,
    pub ollama_bin: Option<PathBuf>,
    pub lmstudio: Vec<PathBuf>,
    pub hf_hub: PathBuf,
    pub llamacpp: Vec<PathBuf>,
    pub comfy: Vec<PathBuf>,
    pub whisper: Vec<PathBuf>,
    pub apps: Vec<PathBuf>,
    pub extra: Vec<PathBuf>,
}

impl Roots {
    pub fn real(extra: Vec<PathBuf>) -> Roots {
        let h = home();
        let env = |k: &str| std::env::var_os(k).filter(|v| !v.is_empty()).map(PathBuf::from);
        let mac = cfg!(target_os = "macos");
        let mut llamacpp = vec![h.join(".cache/llama.cpp")];
        let mut apps = vec![h.join("jan/models"), h.join(".cache/gpt4all")];
        if mac {
            llamacpp.push(h.join("Library/Caches/llama.cpp"));
            apps.push(h.join("Library/Application Support/Jan/data/models"));
            apps.push(h.join("Library/Application Support/nomic.ai/GPT4All"));
        }
        Roots {
            ollama: env("OLLAMA_MODELS").unwrap_or_else(|| h.join(".ollama/models")),
            ollama_bin: find_binary(
                "ollama",
                &[
                    PathBuf::from("/opt/homebrew/bin/ollama"),
                    PathBuf::from("/usr/local/bin/ollama"),
                    PathBuf::from("/Applications/Ollama.app/Contents/Resources/ollama"),
                ],
            ),
            lmstudio: vec![h.join(".lmstudio/models"), h.join(".cache/lm-studio/models")],
            hf_hub: env("HF_HUB_CACHE")
                .or_else(|| env("HF_HOME").map(|x| x.join("hub")))
                .unwrap_or_else(|| h.join(".cache/huggingface/hub")),
            llamacpp,
            comfy: vec![h.join("ComfyUI/models"), h.join("Documents/ComfyUI/models"), h.join("Applications/ComfyUI/models")],
            whisper: vec![h.join(".cache/whisper")],
            apps,
            extra,
        }
    }
}

fn label(source: &str) -> String {
    SOURCES.iter().find(|s| s.0 == source).map(|s| s.1).unwrap_or(source).to_string()
}

fn newest(a: Option<SystemTime>, b: Option<SystemTime>) -> Option<SystemTime> {
    match (a, b) {
        (Some(x), Some(y)) => Some(x.max(y)),
        (x, y) => x.or(y),
    }
}

#[allow(clippy::too_many_arguments)] // one argument per field read from the file
fn base(
    path: &Path,
    name: String,
    source: &str,
    bytes: u64,
    format: &str,
    modified: Option<SystemTime>,
    last_used: Option<SystemTime>,
    now: SystemTime,
) -> Model {
    Model {
        id: path.to_string_lossy().into_owned(),
        path: path.to_string_lossy().into_owned(),
        shown_path: shown(path),
        name,
        source: source.into(),
        source_label: label(source),
        bytes,
        local_bytes: bytes,
        format: format.into(),
        modified: iso(modified),
        last_used: iso(newest(last_used, modified)),
        days_unused: days_since(newest(last_used, modified), now),
        ollama_tag: None,
        linked_to: None,
        is_dir: false,
        big: bytes >= 10_000_000_000,
        can_move: true,
        tier: model_tier(source),
        duplicate: false,
        dup_group: None,
        duplicate_of: vec![],
        advice: None,
    }
}

fn ollama(root: &Path, now: SystemTime) -> Vec<Found> {
    let manifests = root.join("manifests");
    let mut out = vec![];
    for e in walkdir::WalkDir::new(&manifests).follow_links(false).into_iter().filter_map(Result::ok).filter(|e| e.file_type().is_file()) {
        let rel: Vec<String> = e
            .path()
            .strip_prefix(&manifests)
            .map(|r| r.components().map(|c| c.as_os_str().to_string_lossy().into_owned()).collect())
            .unwrap_or_default();
        if rel.len() < 4 {
            continue;
        } // registry / namespace / name / tag
        let Ok(text) = fs::read_to_string(e.path()) else { continue };
        let Ok(j) = serde_json::from_str::<Value>(&text) else { continue };
        let size_of = |v: &Value| v.get("size").and_then(Value::as_u64).unwrap_or(0);
        let layers = j.get("layers").and_then(Value::as_array).cloned().unwrap_or_default();
        let bytes = j.get("config").map(size_of).unwrap_or(0) + layers.iter().map(size_of).sum::<u64>();
        let n = rel.len();
        let (tag, name, ns) = (&rel[n - 1], &rel[n - 2], &rel[n - 3]);
        let lab = format!("{}:{}", if ns == "library" { name.clone() } else { format!("{ns}/{name}") }, tag);
        let blob = layers
            .iter()
            .find(|l| l.get("mediaType").and_then(Value::as_str).map(|t| t.ends_with("image.model")).unwrap_or(false))
            .and_then(|l| l.get("digest").and_then(Value::as_str))
            .map(|d| root.join("blobs").join(d.replace(':', "-")));
        let meta = fs::metadata(e.path()).ok();
        let used = blob.as_ref().and_then(|b| fs::metadata(b).ok()).and_then(|m| m.accessed().ok());
        let mut m = base(e.path(), lab.clone(), "ollama", bytes, "GGUF", meta.and_then(|m| m.modified().ok()), used, now);
        m.ollama_tag = Some(lab);
        m.can_move = false;
        let fp = blob.and_then(|b| fs::metadata(&b).ok().map(|bm| (b, bm.len())));
        out.push(Found { m, fp });
    }
    out
}

fn huggingface(hub: &Path, now: SystemTime) -> Vec<Found> {
    let Ok(rd) = fs::read_dir(hub) else { return vec![] };
    let mut out = vec![];
    for e in rd.flatten() {
        let dir = e.file_name().to_string_lossy().into_owned();
        let Some(rest) = dir.strip_prefix("models--") else { continue };
        let p = e.path();
        let name = rest.replace("--", "/");
        let format = if name.to_lowercase().contains("mlx") { "MLX" } else { "Hub snapshot" };
        let meta = fs::symlink_metadata(&p).ok();
        if meta.as_ref().map(|m| m.file_type().is_symlink()).unwrap_or(false) {
            let dest = fs::read_link(&p).unwrap_or_default();
            let b = du(&dest);
            let mut m = base(&p, name, "huggingface", b, format, None, None, now);
            m.linked_to = Some(dest.to_string_lossy().into_owned());
            m.local_bytes = 0;
            m.can_move = false;
            m.is_dir = true;
            out.push(Found { m, fp: None });
            continue;
        }
        let blobs = p.join("blobs");
        let bytes = du(&blobs);
        let used =
            fs::read_dir(&blobs).ok().and_then(|r| r.flatten().filter_map(|b| b.metadata().ok().and_then(|m| m.accessed().ok())).max());
        let mut m = base(&p, name, "huggingface", bytes, format, meta.and_then(|m| m.modified().ok()), used, now);
        m.is_dir = true;
        out.push(Found { m, fp: None });
    }
    out
}

fn is_hf_style_dir(dir: &Path) -> bool {
    dir.join("config.json").is_file()
        && fs::read_dir(dir)
            .map(|r| r.flatten().any(|e| matches!(e.path().extension().and_then(|x| x.to_str()), Some("safetensors") | Some("npz"))))
            .unwrap_or(false)
}

fn files(root: &Path, source: &str, now: SystemTime) -> Vec<Found> {
    let mut out = vec![];
    let mut it = walkdir::WalkDir::new(root).min_depth(1).follow_links(false).into_iter();
    while let Some(next) = it.next() {
        let Ok(e) = next else { continue };
        let name = e.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') {
            if e.file_type().is_dir() {
                it.skip_current_dir();
            }
            continue;
        }
        let p = e.path();
        if e.file_type().is_dir() {
            // A folder with config.json and safetensors is one model (MLX and Transformers layouts), not many shards.
            if is_hf_style_dir(p) {
                it.skip_current_dir();
                let rel = p.strip_prefix(root).map(|r| r.to_string_lossy().into_owned()).unwrap_or(name);
                let mt = fs::metadata(p).ok();
                let format = if rel.to_lowercase().contains("mlx") { "MLX" } else { "safetensors" };
                let mut m = base(p, rel, source, du(p), format, mt.and_then(|m| m.modified().ok()), None, now);
                m.is_dir = true;
                out.push(Found { m, fp: None });
            }
            continue;
        }
        let ext = p.extension().and_then(|x| x.to_str()).unwrap_or("").to_lowercase();
        if !WEIGHT_EXTS.contains(&ext.as_str()) {
            continue;
        }
        let format = if ext == "gguf" { "GGUF".to_string() } else { ext.clone() };
        if e.file_type().is_symlink() {
            let dest = fs::read_link(p).unwrap_or_default();
            let size = fs::metadata(&dest).map(|m| m.len()).unwrap_or(0);
            let mt = fs::symlink_metadata(p).ok().and_then(|m| m.modified().ok());
            let mut m = base(p, name, source, size, &format, mt, None, now);
            m.linked_to = Some(dest.to_string_lossy().into_owned());
            m.local_bytes = 0;
            m.can_move = false;
            out.push(Found { m, fp: None });
        } else if e.file_type().is_file() {
            let Ok(md) = e.metadata() else { continue };
            let alloc = du(p);
            if alloc < MIN_FILE {
                continue;
            }
            let fp = Some((p.to_path_buf(), md.len()));
            out.push(Found { m: base(p, name, source, alloc, &format, md.modified().ok(), md.accessed().ok(), now), fp });
        }
    }
    out
}

/// Same size and the same first and last megabyte: treated as the same file, whatever it is called.
fn fingerprint(path: &Path) -> Option<String> {
    let mut f = fs::File::open(path).ok()?;
    let len = f.metadata().ok()?.len();
    let mut h = Sha256::new();
    let mut buf = vec![0u8; 1 << 20];
    let n = f.read(&mut buf).ok()?;
    h.update(&buf[..n]);
    if len > 2 << 20 {
        f.seek(SeekFrom::Start(len - (1 << 20))).ok()?;
        let n = f.read(&mut buf).ok()?;
        h.update(&buf[..n]);
    }
    Some(hex::encode(h.finalize()))
}

pub struct Scan {
    pub items: Vec<Model>,
    pub duplicate_reclaim: u64,
}

pub fn scan_roots(r: &Roots, now: SystemTime) -> Scan {
    let mut all: Vec<Found> = vec![];
    all.extend(ollama(&r.ollama, now));
    for d in &r.lmstudio {
        all.extend(files(d, "lmstudio", now));
    }
    all.extend(huggingface(&r.hf_hub, now));
    for d in &r.llamacpp {
        all.extend(files(d, "llamacpp", now));
    }
    for d in &r.comfy {
        all.extend(files(d, "comfyui", now));
    }
    for d in &r.whisper {
        all.extend(files(d, "whisper", now));
    }
    for d in &r.apps {
        all.extend(files(d, "apps", now));
    }
    for d in &r.extra {
        all.extend(files(d, "folders", now));
    }
    let mut seen = HashSet::new();
    all.retain(|f| seen.insert(f.m.id.clone()));

    // Duplicates across every store, including the model file inside an Ollama blob.
    let cand: Vec<usize> =
        (0..all.len()).filter(|&i| all[i].m.linked_to.is_none() && all[i].fp.as_ref().map(|f| f.1 >= MIN_DUP).unwrap_or(false)).collect();
    let mut by_size: HashMap<u64, Vec<usize>> = HashMap::new();
    for &i in &cand {
        by_size.entry(all[i].fp.as_ref().unwrap().1).or_default().push(i);
    }
    let multi: Vec<usize> = by_size.values().filter(|v| v.len() > 1).flatten().copied().collect();
    let prints = par_map(&multi, 4, |&i| fingerprint(&all[i].fp.as_ref().unwrap().0));
    let mut by_print: HashMap<(u64, String), Vec<usize>> = HashMap::new();
    for (&i, p) in multi.iter().zip(prints) {
        if let Some(p) = p {
            by_print.entry((all[i].fp.as_ref().unwrap().1, p)).or_default().push(i);
        }
    }
    let mut groups: Vec<((u64, String), Vec<usize>)> = by_print.into_iter().filter(|(_, v)| v.len() > 1).collect();
    groups.sort_by(|a, b| b.0 .0.cmp(&a.0 .0).then(a.0 .1.cmp(&b.0 .1)));
    let mut reclaim = 0;
    for (gi, ((size, _), idx)) in groups.iter().enumerate() {
        reclaim += size * (idx.len() as u64 - 1);
        for &i in idx {
            let others: Vec<String> = idx.iter().filter(|&&j| j != i).map(|&j| all[j].m.path.clone()).collect();
            all[i].m.duplicate = true;
            all[i].m.dup_group = Some(gi);
            all[i].m.duplicate_of = others;
        }
    }
    let mut items: Vec<Model> = all.into_iter().map(|f| f.m).collect();
    for m in &mut items {
        m.advice = advice(m);
    }
    items.sort_by(|a, b| b.bytes.cmp(&a.bytes).then(a.path.cmp(&b.path)));
    Scan { items, duplicate_reclaim: reclaim }
}

/// The "move off this disk" suggestion: big, and not used for a while.
fn advice(m: &Model) -> Option<String> {
    let idle = m.days_unused?;
    if m.linked_to.is_some() {
        return None;
    }
    if m.ollama_tag.is_some() {
        return (m.bytes >= 5_000_000_000 && idle >= 90)
            .then(|| format!("Not used in {idle} days. Remove it with ollama rm and pull it again if you need it."));
    }
    let limit = if m.local_bytes >= 10_000_000_000 { 30 } else { 60 };
    (m.local_bytes >= 5_000_000_000 && idle >= limit)
        .then(|| format!("Not used in {idle} days. Move it to an external drive and a link stays here."))
}

#[derive(Serialize)]
pub struct Drive {
    pub name: String,
    pub path: String,
    pub free: u64,
    pub total: u64,
    pub removable: bool,
}

pub fn drives() -> Vec<Drive> {
    let disks = sysinfo::Disks::new_with_refreshed_list();
    let mut v: Vec<Drive> = disks
        .list()
        .iter()
        .filter(|d| !d.is_read_only())
        .filter(|d| {
            let mp = d.mount_point().to_string_lossy().into_owned();
            ["/Volumes/", "/media/", "/mnt/", "/run/media/"].iter().any(|p| mp.starts_with(p)) || d.is_removable()
        })
        .map(|d| Drive {
            name: d.name().to_string_lossy().into_owned(),
            path: d.mount_point().to_string_lossy().into_owned(),
            free: d.available_space(),
            total: d.total_space(),
            removable: d.is_removable(),
        })
        .collect();
    v.dedup_by(|a, b| a.path == b.path);
    v
}

fn free_space(path: &Path) -> Option<u64> {
    let disks = sysinfo::Disks::new_with_refreshed_list();
    disks
        .list()
        .iter()
        .filter(|d| path.starts_with(d.mount_point()))
        .max_by_key(|d| d.mount_point().as_os_str().len())
        .map(|d| d.available_space())
}

fn extra_from(args: &Value) -> Vec<PathBuf> {
    arg_strings(args, "extra").into_iter().map(PathBuf::from).collect()
}

/// `{ extra?: [folders to also scan] }`
pub fn scan(args: &Value) -> Result<Value, String> {
    let roots = Roots::real(extra_from(args));
    let missing: Vec<String> = roots.extra.iter().filter(|p| !p.is_dir()).map(|p| p.to_string_lossy().into_owned()).collect();
    let s = scan_roots(&roots, SystemTime::now());
    let sources: Vec<Value> = SOURCES
        .iter()
        .map(|(id, lab)| {
            let mine: Vec<&Model> = s.items.iter().filter(|m| m.source == *id).collect();
            json!({ "id": id, "label": lab, "count": mine.len(), "bytes": mine.iter().map(|m| m.local_bytes).sum::<u64>() })
        })
        .collect();
    let total: u64 = s.items.iter().map(|m| m.local_bytes).sum();
    crate::json(
        json!({ "items": s.items, "sources": sources, "total_bytes": total, "duplicate_reclaim": s.duplicate_reclaim, "drives": drives(),
        "ollama": { "installed": roots.ollama_bin.is_some(), "binary": roots.ollama_bin }, "missing_folders": missing }),
    )
}

fn tag_ok(t: &str) -> bool {
    !t.is_empty() && !t.starts_with('-') && !t.contains(char::is_whitespace)
}

/// `{ ids: [path], confirm, extra? }`. Only models the scan finds right now can be removed.
pub fn remove(args: &Value) -> Result<Value, String> {
    let roots = Roots::real(extra_from(args));
    let items = scan_roots(&roots, SystemTime::now()).items;
    let bin = roots.ollama_bin.clone();
    let exec = |tag: &str| match &bin {
        None => (false, "Ollama is not installed here.".to_string()),
        Some(b) => {
            let r = run(&b.to_string_lossy(), &["rm", tag], Duration::from_secs(60));
            (r.ok, format!("{}{}", r.err, r.out))
        }
    };
    crate::json(remove_with(args, &items, bin.is_some(), &Guard::real(), &exec))
}

pub fn remove_with(
    args: &Value,
    items: &[Model],
    ollama_installed: bool,
    g: &Guard,
    exec_ollama: &dyn Fn(&str) -> (bool, String),
) -> Outcome {
    let mut out = Outcome::new(arg_bool(args, "confirm"));
    for id in arg_strings(args, "ids") {
        let Some(m) = items.iter().find(|m| m.id == id) else {
            out.skip(id, "Not a model Afterward found.");
            continue;
        };
        match &m.ollama_tag {
            Some(tag) => {
                if !ollama_installed {
                    out.skip(id, format!("Ollama is not installed here, so {tag} cannot be removed cleanly. Use ollama rm {tag}."));
                    continue;
                }
                if !tag_ok(tag) {
                    out.skip(id, "The model name is not safe to pass to ollama.");
                    continue;
                }
                out.items.push(Planned {
                    name: tag.clone(),
                    path: id,
                    kind: "Ollama model".into(),
                    bytes: m.bytes,
                    command: Some(format!("ollama rm {tag}")),
                });
            }
            None => out.items.push(Planned {
                name: m.name.clone(),
                path: id,
                kind: "Model".into(),
                bytes: m.local_bytes.max(if m.linked_to.is_some() { 0 } else { m.bytes }),
                command: None,
            }),
        }
    }
    out.settle(g);
    out.execute(g, arg_bool(args, "permanent"));
    if out.confirm {
        for p in out.items.clone().iter().filter(|p| p.command.is_some()) {
            let tag = items.iter().find(|m| m.id == p.path).and_then(|m| m.ollama_tag.clone()).unwrap_or_default();
            afterward_task::progress((out.moved.len() + out.failed.len()) as u32, out.items.len() as u32, &p.name);
            let (ok, msg) = exec_ollama(&tag);
            afterward_task::step(&p.path, ok);
            if ok {
                out.moved.push(p.path.clone());
                out.freed += p.bytes;
            } else {
                out.failed.push(Skip {
                    path: p.path.clone(),
                    reason: format!(
                        "Ollama would not remove {tag}. Quit Ollama and try again. {}",
                        msg.trim().chars().take(120).collect::<String>()
                    ),
                });
            }
        }
    }
    out
}

#[derive(Serialize, Default, Debug)]
pub struct MovePlan {
    pub confirm: bool,
    pub ok: bool,
    pub from: String,
    pub to: String,
    pub bytes: u64,
    pub dest_free: Option<u64>,
    pub problems: Vec<String>,
    pub done: bool,
    pub error: Option<String>,
    pub original_in_trash: bool,
}

fn copy_tree(src: &Path, dst: &Path) -> std::io::Result<()> {
    let m = fs::symlink_metadata(src)?;
    if m.file_type().is_symlink() {
        let target = fs::read_link(src)?;
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(target, dst)?;
        }
        #[cfg(not(unix))]
        {
            let _ = target;
            return Err(std::io::Error::new(std::io::ErrorKind::Other, "links are not supported here"));
        }
    } else if m.is_dir() {
        fs::create_dir_all(dst)?;
        for e in fs::read_dir(src)? {
            let e = e?;
            copy_tree(&e.path(), &dst.join(e.file_name()))?;
        }
    } else {
        fs::copy(src, dst)?;
    }
    Ok(())
}

/// `{ id: path, dest: folder, confirm, permanent?, extra? }`: copy the model to `dest`, check the copy, delete the original
/// (or move it to the Trash unless `permanent`), then leave a link at the old path so every tool still finds it. Without `confirm` it only reports the plan.
pub fn move_to(args: &Value) -> Result<Value, String> {
    let roots = Roots::real(extra_from(args));
    let items = scan_roots(&roots, SystemTime::now()).items;
    let id = arg_str(args, "id").ok_or("id is required")?;
    let dest = arg_str(args, "dest").ok_or("dest is required")?;
    let m = items.iter().find(|m| m.id == id).ok_or("Not a model Afterward found.")?;
    let (confirm, permanent) = (arg_bool(args, "confirm"), arg_bool(args, "permanent"));
    crate::json(move_with(m, Path::new(dest), confirm, permanent, &Guard::real(), free_space(Path::new(dest))))
}

pub fn move_with(m: &Model, dest_dir: &Path, confirm: bool, permanent: bool, g: &Guard, dest_free: Option<u64>) -> MovePlan {
    let src = Path::new(&m.path);
    let to = dest_dir.join(src.file_name().unwrap_or_default());
    let mut p = MovePlan {
        confirm,
        from: m.path.clone(),
        to: to.to_string_lossy().into_owned(),
        bytes: m.local_bytes,
        dest_free,
        ..Default::default()
    };
    if !m.can_move {
        p.problems.push(if m.ollama_tag.is_some() {
            "Ollama manages its own store. Remove it with ollama rm, or set OLLAMA_MODELS to a folder on the drive.".into()
        } else {
            "This model already lives on another drive.".into()
        });
    }
    if !dest_dir.is_dir() {
        p.problems.push("Pick a folder that exists and is connected.".into());
    }
    if to.exists() || fs::symlink_metadata(&to).is_ok() {
        p.problems.push(format!("{} already has an item with that name.", shown(dest_dir)));
    }
    if dest_dir.starts_with(src) {
        p.problems.push("The destination is inside the model itself.".into());
    }
    if (g.protected)(src) {
        p.problems.push("Afterward never moves this path.".into());
    }
    if let Some(free) = dest_free {
        if free < m.local_bytes + m.local_bytes / 20 {
            p.problems.push("The drive does not have enough free space.".into());
        }
    }
    if cfg!(not(unix)) {
        p.problems.push("Leaving a link behind is not supported on this system.".into());
    }
    p.ok = p.problems.is_empty();
    if !confirm || !p.ok {
        return p;
    }
    let (a, b) = (src.to_path_buf(), to.clone());
    if let Err(e) = copy_tree(&a, &b) {
        p.error = Some(format!("Copy failed, nothing was removed: {e}"));
        p.ok = false;
        return p;
    }
    if tree_len(&a) != tree_len(&b) {
        p.error = Some("The copy is not the same size as the original, so the original was kept.".into());
        p.ok = false;
        return p;
    }
    if let Err(e) = g.remover(permanent)(&a) {
        p.error = Some(format!("The copy is on the drive, but the original could not be removed: {e}"));
        p.ok = false;
        return p;
    }
    p.original_in_trash = !permanent;
    #[cfg(unix)]
    if let Err(e) = std::os::unix::fs::symlink(&b, &a) {
        p.error = Some(format!("Copied, and the original is removed, but the link could not be made: {e}"));
        p.ok = false;
        return p;
    }
    p.done = true;
    p
}

#[cfg(test)]
mod tests {
    use super::testutil::*;
    use super::*;

    fn manifest(layers: &[(&str, &str, u64)]) -> String {
        let l: Vec<Value> = layers.iter().map(|(t, d, s)| json!({ "mediaType": t, "digest": d, "size": s })).collect();
        json!({ "config": { "size": 400 }, "layers": l }).to_string()
    }
    fn roots(t: &Path) -> Roots {
        Roots {
            ollama: t.join(".ollama/models"),
            ollama_bin: None,
            lmstudio: vec![t.join(".lmstudio/models")],
            hf_hub: t.join(".cache/huggingface/hub"),
            llamacpp: vec![],
            comfy: vec![],
            whisper: vec![],
            apps: vec![],
            extra: vec![t.join("Archive")],
        }
    }

    /// Ollama store with two tags, an LM Studio copy of the same weights, a Hugging Face MLX repo and an unrelated file.
    fn fixture(t: &Path) -> Roots {
        let big = vec![5u8; 60_000_000];
        let o = t.join(".ollama/models");
        write(
            &o.join("manifests/registry.ollama.ai/library/llama3/8b"),
            manifest(&[
                ("application/vnd.ollama.image.model", "sha256:abc", 60_000_000),
                ("application/vnd.ollama.image.params", "sha256:par", 100),
            ])
            .as_bytes(),
        );
        write(
            &o.join("manifests/registry.ollama.ai/someone/tuned/latest"),
            manifest(&[("application/vnd.ollama.image.model", "sha256:abc", 60_000_000)]).as_bytes(),
        );
        write(&o.join("blobs/sha256-abc"), &big);
        write(&t.join(".lmstudio/models/lmstudio-community/llama3-8b.gguf"), &big);
        write(&t.join(".lmstudio/models/other/different.gguf"), &vec![6u8; 60_000_000]);
        write(&t.join(".lmstudio/models/tiny.gguf"), b"too small to count");
        write(&t.join(".lmstudio/models/mlx-community/Qwen-4bit/config.json"), b"{}");
        write(&t.join(".lmstudio/models/mlx-community/Qwen-4bit/model-00001.safetensors"), &vec![1u8; 30_000]);
        write(&t.join(".lmstudio/models/mlx-community/Qwen-4bit/model-00002.safetensors"), &vec![2u8; 30_000]);
        write(&t.join(".cache/huggingface/hub/models--mlx-community--Llama-3-4bit/blobs/aa"), &vec![3u8; 100_000]);
        write(&t.join(".cache/huggingface/hub/datasets--x--y/blobs/aa"), &vec![3u8; 100_000]);
        write(&t.join("Archive/sd_xl.safetensors"), &vec![4u8; 25_000_000]);
        roots(t)
    }

    #[test]
    fn finds_models_in_every_store_with_sizes_and_formats() {
        let t = tempfile::tempdir().unwrap();
        let r = fixture(t.path());
        let s = scan_roots(&r, SystemTime::now());
        let by = |n: &str| {
            s.items
                .iter()
                .find(|m| m.name == n)
                .unwrap_or_else(|| panic!("{n} missing in {:?}", s.items.iter().map(|m| &m.name).collect::<Vec<_>>()))
        };
        let o = by("llama3:8b");
        assert_eq!(o.source, "ollama");
        assert_eq!(o.bytes, 400 + 60_000_000 + 100);
        assert_eq!(o.ollama_tag.as_deref(), Some("llama3:8b"));
        assert!(!o.can_move);
        assert_eq!(by("someone/tuned:latest").source, "ollama");
        assert_eq!(by("llama3-8b.gguf").source, "lmstudio");
        assert_eq!(by("mlx-community/Qwen-4bit").format, "MLX");
        assert!(by("mlx-community/Qwen-4bit").is_dir);
        assert_eq!(by("mlx-community/Llama-3-4bit").source, "huggingface");
        assert_eq!(by("sd_xl.safetensors").source, "folders");
        assert!(s.items.iter().all(|m| m.name != "tiny.gguf" && !m.name.starts_with("datasets")));
        assert!(s.items.windows(2).all(|w| w[0].bytes >= w[1].bytes));
    }

    #[test]
    fn detects_duplicates_across_stores_including_ollama_blobs() {
        let t = tempfile::tempdir().unwrap();
        let s = scan_roots(&fixture(t.path()), SystemTime::now());
        let dup: Vec<&str> = s.items.iter().filter(|m| m.duplicate).map(|m| m.name.as_str()).collect();
        let mut sorted = dup.clone();
        sorted.sort();
        assert_eq!(sorted, ["llama3-8b.gguf", "llama3:8b", "someone/tuned:latest"], "{dup:?}");
        assert_eq!(s.duplicate_reclaim, 2 * 60_000_000, "three copies of 60 MB: two are redundant");
        let d = s.items.iter().find(|m| m.name == "llama3-8b.gguf").unwrap();
        assert_eq!(d.duplicate_of.len(), 2);
        assert!(!s.items.iter().find(|m| m.name == "different.gguf").unwrap().duplicate, "same size, different bytes is not a duplicate");
    }

    #[test]
    fn suggests_moving_big_idle_models_off_the_disk() {
        let now = SystemTime::now();
        let mut m = base(
            Path::new("/x/m.gguf"),
            "m.gguf".into(),
            "lmstudio",
            12_000_000_000,
            "GGUF",
            Some(now - Duration::from_secs(40 * 86_400)),
            Some(now - Duration::from_secs(40 * 86_400)),
            now,
        );
        assert!(advice(&m).unwrap().contains("Move it to an external drive"));
        m.local_bytes = 6_000_000_000;
        m.bytes = 6_000_000_000;
        assert!(advice(&m).is_none(), "6 GB needs 60 idle days");
        m.linked_to = Some("/Volumes/X/m.gguf".into());
        assert!(advice(&m).is_none());
        let mut o =
            base(Path::new("/o"), "x:1".into(), "ollama", 9_000_000_000, "GGUF", Some(now - Duration::from_secs(200 * 86_400)), None, now);
        o.ollama_tag = Some("x:1".into());
        assert!(advice(&o).unwrap().contains("ollama rm"));
    }

    #[test]
    fn removal_trashes_files_and_uses_ollama_rm_for_ollama_models() {
        let t = tempfile::tempdir().unwrap();
        let r = fixture(t.path());
        let items = scan_roots(&r, SystemTime::now()).items;
        let id = |n: &str| items.iter().find(|m| m.name == n).unwrap().id.clone();
        let trash = fake_trash(t.path().join("bin"));
        let g = Guard { protected: &never_protected, trash: &trash, erase: &crate::safety::erase_unchecked };
        let ran = std::cell::RefCell::new(vec![]);
        let exec = |tag: &str| {
            ran.borrow_mut().push(tag.to_string());
            (true, String::new())
        };
        let a = json!({ "ids": [id("llama3:8b"), id("sd_xl.safetensors"), "/etc/hosts"] });
        let dry = remove_with(&a, &items, true, &g, &exec);
        assert!(ran.borrow().is_empty() && t.path().join("Archive/sd_xl.safetensors").exists());
        assert_eq!(dry.items.len(), 2);
        assert_eq!(dry.items.iter().find(|i| i.command.is_some()).unwrap().command.as_deref(), Some("ollama rm llama3:8b"));
        assert_eq!(dry.skipped.len(), 1);
        let mut a2 = a.clone();
        a2["confirm"] = json!(true);
        let done = remove_with(&a2, &items, true, &g, &exec);
        assert_eq!(done.moved.len(), 2, "{:?}", done.failed);
        assert_eq!(ran.borrow().as_slice(), ["llama3:8b"]);
        assert!(!t.path().join("Archive/sd_xl.safetensors").exists());
        assert!(t.path().join(".ollama/models/blobs/sha256-abc").exists(), "Ollama's blobs are never deleted directly");
        let no_ollama = remove_with(&a2, &items, false, &g, &exec);
        assert!(no_ollama.skipped.iter().any(|s| s.reason.contains("ollama rm")));
    }

    #[cfg(unix)]
    #[test]
    fn moving_a_model_copies_verifies_trashes_and_leaves_a_link() {
        let t = tempfile::tempdir().unwrap();
        let r = fixture(t.path());
        let items = scan_roots(&r, SystemTime::now()).items;
        let drive = t.path().join("Volumes/Archive");
        fs::create_dir_all(&drive).unwrap();
        let trash = fake_trash(t.path().join("bin"));
        let g = Guard { protected: &never_protected, trash: &trash, erase: &crate::safety::erase_unchecked };
        let m = items.iter().find(|m| m.name == "sd_xl.safetensors").unwrap();
        let plan = move_with(m, &drive, false, false, &g, Some(u64::MAX));
        assert!(plan.ok && !plan.done && Path::new(&m.path).is_file(), "dry run changes nothing");
        let low = move_with(m, &drive, true, false, &g, Some(1000));
        assert!(!low.ok && !low.problems.is_empty() && Path::new(&m.path).is_file());
        let done = move_with(m, &drive, true, false, &g, Some(u64::MAX));
        assert!(done.done, "{:?}", done);
        assert!(drive.join("sd_xl.safetensors").is_file());
        assert!(fs::symlink_metadata(&m.path).unwrap().file_type().is_symlink());
        assert_eq!(fs::metadata(&m.path).unwrap().len(), 25_000_000, "the link resolves to the moved file");
        // Scanning again shows the model as living on a drive and costing no local space.
        let again = scan_roots(&r, SystemTime::now());
        let l = again.items.iter().find(|x| x.name == "sd_xl.safetensors").unwrap();
        assert!(l.linked_to.is_some() && l.local_bytes == 0 && !l.can_move);
        // Moving a folder model keeps its structure.
        let q = items.iter().find(|m| m.name == "mlx-community/Qwen-4bit").unwrap();
        let moved = move_with(q, &drive, true, false, &g, Some(u64::MAX));
        assert!(moved.done, "{:?}", moved);
        assert!(drive.join("Qwen-4bit/model-00002.safetensors").is_file());
        // Ollama models cannot be moved by file.
        let o = items.iter().find(|m| m.name == "llama3:8b").unwrap();
        assert!(!move_with(o, &drive, true, false, &g, None).ok);
    }
}
