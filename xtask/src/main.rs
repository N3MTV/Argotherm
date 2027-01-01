//! Remplace « Argotherm BUILD.bat », « NETTOYER ARGOTHERM.bat » et CREER_DISTRIBUTION_ARGOTHERM.ps1.
//! La version vient de [workspace.package] dans Cargo.toml : plus rien à synchroniser.
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Command;

type Res = Result<(), Box<dyn std::error::Error>>;

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).parent().expect("racine").to_path_buf()
}

fn run(command: &mut Command) -> Res {
    let status = command.current_dir(root()).status()?;
    if !status.success() {
        return Err(format!("échec de {:?} ({status})", command.get_program()).into());
    }
    Ok(())
}

fn cargo(args: &[&str], payload: Option<&Path>) -> Res {
    let mut c = Command::new(std::env::var("CARGO").unwrap_or_else(|_| "cargo".into()));
    c.args(args);
    if let Some(p) = payload {
        c.env("ARGOTHERM_PAYLOAD", p);
    }
    run(&mut c)
}

/// Dossier des binaires release (tient compte de CARGO_BUILD_TARGET).
fn release() -> PathBuf {
    let mut dir = root().join("target");
    if let Ok(t) = std::env::var("CARGO_BUILD_TARGET") {
        dir.push(t);
    }
    dir.join("release")
}

fn copy(from: impl AsRef<Path>, to: PathBuf) -> Res {
    if let Some(p) = to.parent() {
        std::fs::create_dir_all(p)?;
    }
    std::fs::copy(from.as_ref(), &to).map_err(|e| format!("{} : {e}", from.as_ref().display()))?;
    Ok(())
}

fn remove(name: &str) -> Res {
    let p = root().join(name);
    if p.exists() {
        std::fs::remove_dir_all(p)?;
    }
    Ok(())
}

/// Compile le pont et l'application, puis assemble le dossier BUILD.
fn build() -> Res {
    remove("BUILD")?;
    let out = root().join("BUILD");
    run(Command::new("dotnet").args(["publish", "bridge/ArgothermSensors.csproj", "-c", "Release", "-r", "win-x64", "--self-contained", "true", "-p:PublishSingleFile=true", "-p:IncludeNativeLibrariesForSelfExtract=true", "-o"]).arg(&out))?;
    cargo(&["build", "--release", "-p", "argotherm"], None)?;
    copy(release().join("Argotherm.exe"), out.join("Argotherm.exe"))?;
    let assets = root().join("assets");
    copy(assets.join("compatibility_rules.json"), out.join("compatibility_rules.json"))?;
    copy(assets.join("vendor/SiUSBXp.dll"), out.join("SiUSBXp.dll"))?;
    copy(assets.join("vendor/PresentMon-2.5.1-x64.exe"), out.join("PresentMon/PresentMon-2.5.1-x64.exe"))?;
    std::fs::write(out.join("Argotherm.version"), env!("CARGO_PKG_VERSION"))?;
    println!("Build terminé : {}", out.display());
    Ok(())
}

fn dist() -> Res {
    build()?;
    cargo(&["build", "--release", "-p", "argotherm-uninstaller"], None)?;
    let build_dir = root().join("BUILD");
    copy(release().join("argotherm-uninstaller.exe"), build_dir.join("Désinstaller Argotherm.exe"))?;
    cargo(&["build", "--release", "-p", "argotherm-installer"], Some(&build_dir))?;
    remove("Distribution")?;
    let target = root().join(concat!("Distribution/Installer.Argotherm.", env!("CARGO_PKG_VERSION"), ".exe"));
    copy(release().join("argotherm-installer.exe"), target.clone())?;
    println!("Distribution créée : {}", target.display());
    Ok(())
}

fn launch(debug: bool) -> Res {
    let exe = root().join("BUILD/Argotherm.exe");
    if !exe.is_file() {
        build()?;
    }
    let script = if debug {
        "Start-Process -FilePath $env:AT_EXE -ArgumentList '--debug' -Verb RunAs"
    } else {
        "Start-Process -FilePath $env:AT_EXE -Verb RunAs"
    };
    run(Command::new("powershell").args(["-NoProfile", "-Command", script]).env("AT_EXE", exe))
}

fn task(name: &str) -> Res {
    match name {
        "run" => launch(false),
        "debug" => launch(true),
        "build" => build(),
        "dist" => dist(),
        "clean" => {
            remove("BUILD")?;
            remove("Distribution")?;
            cargo(&["clean"], None)
        }
        _ => Err("usage : cargo run -p xtask -- run | build | debug | dist | clean".into()),
    }
}

fn main() {
    let mut choice = std::env::args().nth(1);
    if choice.is_none() {
        print!("ARGOTHERM BUILD\n 1. Lancer\n 2. Build\n 3. Debug\n 4. Distribution\n 5. Quitter\nChoix : ");
        let _ = std::io::stdout().flush();
        let mut line = String::new();
        let _ = std::io::stdin().read_line(&mut line);
        choice = match line.trim() {
            "1" => Some("run".into()),
            "2" => Some("build".into()),
            "3" => Some("debug".into()),
            "4" => Some("dist".into()),
            _ => return,
        };
    }
    if let Err(e) = task(&choice.unwrap_or_default()) {
        eprintln!("ERREUR : {e}");
        std::process::exit(1);
    }
}
