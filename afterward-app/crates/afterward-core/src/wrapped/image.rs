//! Writes a card the page drew to Downloads. The webview has no download handler of its own.
use base64::Engine;
use serde_json::{json, Value};
use std::io::Write;
use std::path::Path;

const MAX_BYTES: usize = 20 * 1024 * 1024;
const PNG: &[u8] = b"\x89PNG\r\n\x1a\n";

pub fn save(args: &Value) -> Result<Value, String> {
    let name = args.get("name").and_then(Value::as_str).ok_or("name is required")?;
    let data = args.get("png").and_then(Value::as_str).ok_or("png is required")?;
    let dir = dirs::download_dir().ok_or("There is no Downloads folder.")?;
    save_in(&dir, name, data)
}

fn save_in(dir: &Path, name: &str, data: &str) -> Result<Value, String> {
    if name.is_empty() || name.len() > 80 || !name.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-') {
        return Err("That is not a file name this can use.".into());
    }
    if data.len() > MAX_BYTES {
        return Err("The picture is too large.".into());
    }
    let bytes = base64::engine::general_purpose::STANDARD.decode(data).map_err(|e| e.to_string())?;
    if !bytes.starts_with(PNG) {
        return Err("That is not a PNG.".into());
    }
    // Never write over a file that is already there.
    for n in 1..100 {
        let suffix = if n == 1 { String::new() } else { format!("-{n}") };
        let path = dir.join(format!("{name}{suffix}.png"));
        match std::fs::OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(mut f) => {
                f.write_all(&bytes).map_err(|e| e.to_string())?;
                return Ok(json!({"path": path}));
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e.to_string()),
        }
    }
    Err("Downloads already holds many copies of this card.".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saves_a_png_beside_earlier_ones_and_refuses_anything_else() {
        let t = tempfile::tempdir().unwrap();
        let png = base64::engine::general_purpose::STANDARD.encode([PNG, b"x"].concat());
        let first = save_in(t.path(), "wrapped-2026-11", &png).unwrap();
        let second = save_in(t.path(), "wrapped-2026-11", &png).unwrap();
        assert_ne!(first["path"], second["path"]);
        assert!(second["path"].as_str().unwrap().ends_with("wrapped-2026-11-2.png"));
        assert!(save_in(t.path(), "../x", &png).is_err());
        assert!(save_in(t.path(), "ok", "aGVsbG8=").is_err());
    }
}
