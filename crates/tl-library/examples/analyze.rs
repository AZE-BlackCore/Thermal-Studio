fn main() {
    for path in std::env::args().skip(1) {
        match tl_library::analyze(std::path::Path::new(&path)) {
            Ok(analysis) => {
                println!("{}", serde_json::to_string_pretty(&analysis).unwrap());
            }
            Err(error) => eprintln!("{path}: {error}"),
        }
    }
}
