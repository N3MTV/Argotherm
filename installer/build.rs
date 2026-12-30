//! Embarque les fichiers de ARGOTHERM_PAYLOAD (préparé par xtask).
use std::path::{Path, PathBuf};

fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).expect("payload illisible").flatten() {
        let p = entry.path();
        if p.is_dir() { walk(&p, out) } else { out.push(p) }
    }
}

fn main() {
    println!("cargo:rerun-if-env-changed=ARGOTHERM_PAYLOAD");
    let mut code = String::from("pub const PAYLOAD: &[(&str, &[u8])] = &[\n");
    if let Ok(root) = std::env::var("ARGOTHERM_PAYLOAD") {
        println!("cargo:rerun-if-changed={root}");
        let root = std::fs::canonicalize(root).expect("dossier payload");
        let mut files = Vec::new();
        walk(&root, &mut files);
        files.sort();
        for f in files {
            let rel = f.strip_prefix(&root).expect("préfixe").to_string_lossy().replace('\\', "/");
            code += &format!("    ({rel:?}, include_bytes!({:?})),\n", f.display().to_string());
        }
    }
    code += "];\n";
    let out = PathBuf::from(std::env::var("OUT_DIR").expect("OUT_DIR"));
    std::fs::write(out.join("payload.rs"), code).expect("payload.rs");

    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("../assets/Argotherm.ico").set_manifest_file("../assets/app.manifest");
        res.compile().expect("ressources Windows");
    }
}
