//! Read-only scans of the library module on this machine: `cargo run -p afterward-core --example library -- <method> [json args]`.
//! Methods: apps_scan, files_large, folders, dups_scan, docker_scan, models_scan. Action methods run as a dry run
//! unless the args say `"confirm": true`; do not pass that against real paths.
fn main() {
    let mut a = std::env::args().skip(1);
    let method = a.next().unwrap_or_else(|| "apps_scan".into());
    let args: serde_json::Value = a.next().map(|s| serde_json::from_str(&s).expect("args must be JSON")).unwrap_or(serde_json::json!({}));
    let t = std::time::Instant::now();
    match afterward_core::dispatch("library", &method, args) {
        Ok(v) => {
            println!("{}", serde_json::to_string_pretty(&v).unwrap());
            eprintln!("{method}: {:?}", t.elapsed());
        }
        Err(e) => {
            eprintln!("error: {e}");
            std::process::exit(1);
        }
    }
}
