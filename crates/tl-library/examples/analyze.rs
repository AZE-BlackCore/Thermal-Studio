fn main() {
    for path in std::env::args().skip(1) {
        match tl_library::analyze(std::path::Path::new(&path)) {
            Ok(analysis) => {
                if let Ok(text) = serde_json::to_string_pretty(&analysis) {
                    println!("{text}");
                }
            }
            Err(error) => eprintln!("{path}: {error}"),
        }
    }
}
