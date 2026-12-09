//! Read-only sanity check of the disk module against this machine: `cargo run -p afterward-core --example disk -- <method> [json args]`.
//! Refuses `confirm: true` so it can never move anything.
fn main() {
    let mut a = std::env::args().skip(1);
    let method = a.next().unwrap_or_else(|| "storage".into());
    let args: serde_json::Value = a.next().map(|s| serde_json::from_str(&s).expect("args must be JSON")).unwrap_or(serde_json::Value::Null);
    if args.get("confirm").and_then(|c| c.as_bool()).unwrap_or(false) {
        eprintln!("this example only runs dry runs");
        std::process::exit(2);
    }
    let t = std::time::Instant::now();
    match afterward_core::dispatch("disk", &method, args) {
        Ok(v) => {
            println!("{}", serde_json::to_string_pretty(&v).unwrap());
            eprintln!("{method}: {:.1}s", t.elapsed().as_secs_f32());
        }
        Err(e) => {
            eprintln!("error: {e}");
            std::process::exit(1);
        }
    }
}
