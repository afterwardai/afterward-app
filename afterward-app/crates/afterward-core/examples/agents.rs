//! Read-only sanity run of the agents and settings modules against this machine.
//! Usage: cargo run -p afterward-core --example agents -- <module.method> [json args]
//! Writes only under AFTERWARD_DATA_DIR (set it to a scratch folder), never to any agent's own files.
fn main() {
    let mut a = std::env::args().skip(1);
    let target = a.next().unwrap_or_else(|| "agents.tools".into());
    let args: serde_json::Value = a.next().map(|s| serde_json::from_str(&s).expect("args must be JSON")).unwrap_or(serde_json::Value::Null);
    let (m, f) = target.split_once('.').expect("module.method");
    match afterward_core::dispatch(m, f, args) {
        Ok(v) => println!("{}", serde_json::to_string_pretty(&v).unwrap()),
        Err(e) => {
            eprintln!("error: {e}");
            std::process::exit(1)
        }
    }
}
