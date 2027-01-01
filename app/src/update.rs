//! Vérification et installation des mises à jour, dans un fil à part.
//! Le téléchargement passe par le curl fourni avec Windows.
use argotherm_core::update::{self, Release};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

#[derive(Clone, Default)]
pub enum Status {
    #[default]
    Idle,
    Checking,
    UpToDate,
    Available(Release),
    Downloading,
    Failed(String),
}

#[derive(Clone)]
pub struct Updater {
    pub status: Arc<Mutex<Status>>,
    dir: PathBuf,
    quit: Arc<AtomicBool>,
    repaint: Arc<dyn Fn() + Send + Sync>,
}

impl Updater {
    pub fn new(dir: PathBuf, quit: Arc<AtomicBool>, repaint: impl Fn() + Send + Sync + 'static) -> Self {
        // Reste d'une mise à jour précédente.
        let old = dir.join(update::SETUP_FILE);
        if old.is_file() && std::fs::remove_file(&old).is_ok() {
            let _ = old.parent().map(std::fs::remove_dir);
        }
        Self { status: Arc::default(), dir, quit, repaint: Arc::new(repaint) }
    }

    pub fn status(&self) -> Status {
        self.status.lock().map(|s| s.clone()).unwrap_or_default()
    }

    fn set(&self, status: Status) {
        if let Ok(mut s) = self.status.lock() {
            *s = status;
        }
        (self.repaint)();
    }

    fn start(&self, status: Status, job: impl FnOnce(Updater) + Send + 'static) {
        if matches!(self.status(), Status::Checking | Status::Downloading) {
            return;
        }
        self.set(status);
        let me = self.clone();
        std::thread::spawn(move || job(me));
    }

    /// `ask` : ouvrir une fenêtre Windows si une version plus récente existe.
    pub fn check(&self, ask: bool) {
        self.start(Status::Checking, move |me| match latest() {
            Ok(release) if update::is_newer(&release.version, argotherm_core::VERSION) => {
                crate::log::write(&format!("Nouvelle version disponible : {}", release.version));
                me.set(Status::Available(release.clone()));
                if ask && confirm(&release) {
                    me.install(release);
                }
            }
            Ok(_) => me.set(Status::UpToDate),
            Err(e) => {
                crate::log::write(&format!("Mise à jour : {e}"));
                me.set(Status::Failed(e));
            }
        });
    }

    /// Télécharge l'installateur, le vérifie, le lance puis ferme Argotherm.
    pub fn install(&self, release: Release) {
        let Some(asset) = release.installer else {
            crate::win::open(update::RELEASES_PAGE);
            return;
        };
        self.start(Status::Downloading, move |me| {
            let path = me.dir.join(update::SETUP_FILE);
            let result = (|| {
                // Dans le dossier d'installation : un programme sans droits ne peut pas le remplacer.
                let parent = path.parent().ok_or("Dossier introuvable")?;
                std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
                curl(&["--max-time", "600", "-o", &path.to_string_lossy(), &asset.url])?;
                let data = std::fs::read(&path).map_err(|e| e.to_string())?;
                if !update::verify(&data, &asset) {
                    let _ = std::fs::remove_file(&path);
                    return Err("Fichier téléchargé incomplet ou modifié".to_string());
                }
                // Un ancien installateur joint par erreur réinstallerait la même version en boucle.
                if let Some(found) = crate::win::file_version(&path) {
                    if !update::is_newer(&found, argotherm_core::VERSION) {
                        let _ = std::fs::remove_file(&path);
                        return Err(format!(
                            "L'installateur publié avec la version {} contient en réalité la {found}.\nIl faut joindre le bon fichier à la publication sur GitHub.",
                            release.version
                        ));
                    }
                }
                std::process::Command::new(&path).arg("/update").current_dir(parent).spawn().map_err(|e| e.to_string())
            })();
            match result {
                Ok(_) => {
                    me.quit.store(true, Ordering::SeqCst);
                    crate::win::show_window(crate::tray::TITLE);
                    (me.repaint)();
                }
                Err(e) => {
                    crate::log::write(&format!("Mise à jour : {e}"));
                    crate::win::alert(&format!("La mise à jour a échoué :\n{e}"));
                    me.set(Status::Failed(e));
                }
            }
        });
    }
}

fn curl(args: &[&str]) -> Result<Vec<u8>, String> {
    let system = std::env::var_os("SystemRoot").map(PathBuf::from).unwrap_or_else(|| r"C:\Windows".into());
    let output = crate::win::hidden(system.join("System32").join("curl.exe"))
        .args(["-sS", "-L", "--fail", "--proto", "=https", "--proto-redir", "=https", "-A", "Argotherm"])
        .args(args)
        .output()
        .map_err(|e| format!("curl : {e}"))?;
    if output.status.success() {
        Ok(output.stdout)
    } else {
        Err(String::from_utf8_lossy(&output.stderr).trim().to_string())
    }
}

fn latest() -> Result<Release, String> {
    let body = curl(&["--max-time", "20", "-H", "Accept: application/vnd.github+json", update::LATEST_API])?;
    update::parse_release(&String::from_utf8_lossy(&body)).ok_or_else(|| "Aucun numéro de version dans la dernière publication".to_string())
}

fn confirm(release: &Release) -> bool {
    let action = if release.installer.is_some() { "La télécharger et l'installer maintenant ?" } else { "Ouvrir la page de téléchargement ?" };
    crate::win::ask(&format!("Argotherm {} est disponible (vous avez la {}).\n\n{action}", release.version, argotherm_core::VERSION))
}
