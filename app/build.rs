fn main() {
    println!("cargo:rerun-if-changed=../assets");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let mut res = winresource::WindowsResource::new();
    res.set_icon("../assets/Argotherm.ico").set_manifest_file("../assets/app.manifest");
    res.compile().expect("ressources Windows");
}
