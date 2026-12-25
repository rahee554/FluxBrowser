fn main() {
    // Exe icon (Windows resource). Skipped silently if the resource compiler is unavailable.
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut r = winresource::WindowsResource::new();
        // Absolute: the resource compiler does not look for it from this folder.
        let root = std::env::var("CARGO_MANIFEST_DIR").unwrap_or_default();
        r.set_icon(&format!("{root}/../../assets/brand/app-icon.ico").replace('\\', "/"));
        // The name Task Manager and the file properties show.
        r.set("ProductName", "Flux Browser")
            .set("FileDescription", "Flux Browser");
        if let Err(e) = r.compile() {
            println!("cargo:warning=exe icon not embedded: {e}");
        }
    }
    println!("cargo:rerun-if-changed=../../assets/brand/app-icon.ico");
}
