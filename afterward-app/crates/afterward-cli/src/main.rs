use std::io::Write;

fn main() {
    let argv: Vec<String> = std::env::args().skip(1).collect();
    match aw::run(&argv, &aw::Core, chrono::Utc::now()) {
        Ok(text) => {
            // A closed pipe (`aw sessions | head`) is not an error worth a message.
            let _ = std::io::stdout().write_all(text.as_bytes());
        }
        Err(e) => {
            eprintln!("aw: {}", e.message());
            std::process::exit(e.code());
        }
    }
}
