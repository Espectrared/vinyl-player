use std::fs;
use std::path::Path;

fn main() {
    println!("cargo:rerun-if-changed=../index.html");
    let src = Path::new("../index.html");
    let dst = Path::new("dist/index.html");
    if let Ok(content) = fs::read_to_string(src) {
        let _ = fs::create_dir_all("dist");
        let needs_write = fs::read_to_string(dst).map(|c| c != content).unwrap_or(true);
        if needs_write {
            let _ = fs::write(dst, content);
        }
    }
    tauri_build::build()
}
