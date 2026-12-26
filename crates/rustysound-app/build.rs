fn main() {
    println!("cargo:rerun-if-changed=assets");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        winresource::WindowsResource::new()
            .set_icon("assets/icon.ico") // Resource 1, loaded by rustysound-ui.
            .set_manifest_file("assets/app.manifest")
            .compile()
            .expect("compiling the Windows resources");
    }
}
