fn main() {
    println!("{}", serde_json::to_string_pretty(&glean_core::today::summary(7)).unwrap());
}
