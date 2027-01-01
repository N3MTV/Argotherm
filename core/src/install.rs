//! Règles de fichiers partagées par l'installateur et le désinstallateur.
use std::path::{Component, Path, PathBuf};

pub const UNINSTALLER: &str = "Désinstaller Argotherm.exe";
/// Conservée après désinstallation, pour reproposer le même dossier.
pub const APP_KEY: &str = r"SOFTWARE\Argotherm";
pub const UNINSTALL_KEY: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\Argotherm";

/// Fichiers Argotherm connus (versions Rust et C#). Rien d'autre n'est jamais supprimé.
pub const KNOWN_FILES: &[&str] = &[
    "Argotherm.exe",
    "ArgothermSensors.exe",
    "LibreHardwareMonitor.dll",
    "SiUSBXp.dll",
    "compatibility_rules.json",
    "Argotherm.version",
    "PresentMon-2.5.1-x64.exe",
    "PresentMon/PresentMon-2.5.1-x64.exe",
    UNINSTALLER,
    crate::update::SETUP_FILE,
    "DÃ©sinstaller Argotherm.exe",
    "Desinstaller Argotherm.exe",
    "Icons/Argotherm.ico",
    "Icons/CM.ico",
    "Icons/CPU.ico",
    "Icons/consommation.ico",
    "Icons/FPS.ico",
    "Icons/GPU.ico",
    "Icons/HDD.ico",
    "Icons/NVMe.ico",
    "Icons/RAM.ico",
    "Icons/REFR.ico",
    "Icons/SSD.ico",
];

/// Joint un chemin relatif sans jamais sortir du dossier (pas de "..", de racine ni de lecteur).
pub fn safe_join(base: &Path, relative: &str) -> Option<PathBuf> {
    let relative = relative.replace('\\', "/");
    if relative.is_empty() || relative.contains(':') {
        return None;
    }
    let path = Path::new(&relative);
    path.components()
        .all(|c| matches!(c, Component::Normal(_)))
        .then(|| base.join(path))
}

/// Supprime les fichiers listés puis les sous-dossiers devenus vides. Renvoie les échecs.
pub fn remove_files<S: AsRef<str>>(dir: &Path, files: &[S]) -> Vec<String> {
    let mut failed = Vec::new();
    for rel in files {
        let Some(path) = safe_join(dir, rel.as_ref()) else { continue };
        if path.is_file() && std::fs::remove_file(&path).is_err() {
            failed.push(rel.as_ref().to_string());
        }
    }
    for sub in ["Icons", "PresentMon", "update"] {
        // remove_dir échoue si le dossier contient encore des fichiers : c'est voulu.
        let _ = std::fs::remove_dir(dir.join(sub));
    }
    failed
}
