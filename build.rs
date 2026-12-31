fn main() {
    println!("cargo:rerun-if-env-changed=PKG_CONFIG_PATH");
    if std::path::Path::new("/app/lib").exists() {
        println!("cargo:rustc-link-search=native=/app/lib");
    }
    println!("cargo:rustc-link-lib=mpv");
}
