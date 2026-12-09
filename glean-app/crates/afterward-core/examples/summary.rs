fn main() {
    println!("{}", serde_json::to_string_pretty(&afterward_core::today::summary(7)).unwrap());
}
