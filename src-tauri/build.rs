fn main() {
    println!("cargo:rerun-if-changed=../backend");
    println!("cargo:rerun-if-changed=../LICENSE");
    tauri_build::build()
}
