use argotherm_core::install::{remove_files, safe_join, KNOWN_FILES, UNINSTALLER, UNINSTALL_KEY};
use eframe::egui;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::time::Duration;
use winreg::enums::HKEY_LOCAL_MACHINE;
use winreg::RegKey;

include!(concat!(env!("OUT_DIR"), "/payload.rs"));

const TASK: &str = "Argotherm";

fn run_hidden(command: &mut Command) -> std::io::Result<Output> {
    command.creation_flags(0x0800_0000).output()
}

fn succeeds(program: &str, args: &[&str]) -> bool {
    run_hidden(Command::new(program).args(args)).is_ok_and(|o| o.status.success())
}

fn running(image: &str) -> bool {
    let filter = format!("IMAGENAME eq {image}");
    run_hidden(Command::new("tasklist.exe").args(["/NH", "/FI", &filter]))
        .is_ok_and(|o| String::from_utf8_lossy(&o.stdout).contains(image))
}

/// Ferme Argotherm et ses processus auxiliaires. Vrai si l'application tournait.
fn close_running() -> Result<bool, String> {
    let was_running = running("Argotherm.exe");
    if was_running {
        succeeds("taskkill.exe", &["/IM", "Argotherm.exe"]);
        std::thread::sleep(Duration::from_secs(2));
    }
    for image in ["Argotherm.exe", "ArgothermSensors.exe", "PresentMon-2.5.1-x64.exe"] {
        succeeds("taskkill.exe", &["/F", "/T", "/IM", image]);
    }
    std::thread::sleep(Duration::from_millis(800));
    if running("Argotherm.exe") {
        return Err("Argotherm n'a pas pu être fermé.".into());
    }
    Ok(was_running)
}

fn create_task(exe: &Path) -> bool {
    let target = format!("\"{}\"", exe.display());
    succeeds("schtasks.exe", &["/Create", "/TN", TASK, "/TR", &target, "/SC", "ONLOGON", "/RL", "HIGHEST", "/F"])
}

/// Les chemins passent par l'environnement : aucune interpolation dans le script.
fn shortcut(folder: &str, dir: &Path) -> bool {
    let script = "$s=(New-Object -ComObject WScript.Shell).CreateShortcut((Join-Path ([Environment]::GetFolderPath($env:AT_FOLDER)) 'Argotherm.lnk'));$s.TargetPath=Join-Path $env:AT_DIR 'Argotherm.exe';$s.WorkingDirectory=$env:AT_DIR;$s.Save()";
    run_hidden(Command::new("powershell.exe").args(["-NoProfile", "-NonInteractive", "-Command", script]).env("AT_FOLDER", folder).env("AT_DIR", dir))
        .is_ok_and(|o| o.status.success())
}

fn register(dir: &Path, files: &[String]) -> std::io::Result<()> {
    let (key, _) = RegKey::predef(HKEY_LOCAL_MACHINE).create_subkey(UNINSTALL_KEY)?;
    let uninstaller = dir.join(UNINSTALLER);
    key.set_value("DisplayName", &"Argotherm")?;
    key.set_value("DisplayVersion", &argotherm_core::VERSION)?;
    key.set_value("Publisher", &"Argotherm")?;
    key.set_value("InstallLocation", &dir.as_os_str())?;
    key.set_value("DisplayIcon", &format!("\"{}\"", dir.join("Argotherm.exe").display()))?;
    key.set_value("UninstallString", &format!("\"{}\"", uninstaller.display()))?;
    key.set_value("QuietUninstallString", &format!("\"{}\" /quiet", uninstaller.display()))?;
    key.set_value("InstalledFiles", &files.to_vec())?;
    key.set_value("NoModify", &1u32)?;
    key.set_value("NoRepair", &1u32)?;
    let size: usize = PAYLOAD.iter().map(|p| p.1.len()).sum();
    key.set_value("EstimatedSize", &((size / 1024) as u32))
}

fn write_retry(path: &Path, data: &[u8]) -> std::io::Result<()> {
    let mut attempt = 0;
    loop {
        match std::fs::write(path, data) {
            Err(_) if attempt < 10 => {
                attempt += 1;
                std::thread::sleep(Duration::from_millis(300));
            }
            result => return result,
        }
    }
}

fn copy_files(dir: &Path, log: &Sender<String>) -> Result<Vec<String>, String> {
    let mut installed = Vec::new();
    for (name, data) in PAYLOAD {
        let path = safe_join(dir, name).ok_or_else(|| format!("Chemin refusé : {name}"))?;
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        write_retry(&path, data).map_err(|e| format!("{name} : {e}"))?;
        let _ = log.send(format!("  {name}"));
        installed.push(name.to_string());
    }
    Ok(installed)
}

fn install(dir: &Path, desktop: bool, menu: bool, log: &Sender<String>) -> Result<(), String> {
    let say = |m: &str| {
        let _ = log.send(m.to_string());
    };
    if !["Argotherm.exe", "ArgothermSensors.exe", UNINSTALLER].iter().all(|f| PAYLOAD.iter().any(|p| p.0 == *f)) {
        return Err("Installateur incomplet : compilez-le avec « cargo run -p xtask -- dist ».".into());
    }
    if !dir.is_absolute() {
        return Err("Le dossier d'installation doit être un chemin complet.".into());
    }
    let had_task = succeeds("schtasks.exe", &["/Query", "/TN", TASK]);
    if had_task {
        succeeds("schtasks.exe", &["/End", "/TN", TASK]);
        if !succeeds("schtasks.exe", &["/Delete", "/TN", TASK, "/F"]) {
            return Err("Impossible de suspendre le démarrage automatique ; mise à jour annulée.".into());
        }
        say("Démarrage auto suspendu pendant la mise à jour");
    }
    let exe = dir.join("Argotherm.exe");
    let result: Result<bool, String> = (|| {
        say("Fermeture d'Argotherm...");
        let was_running = close_running()?;
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        say("Nettoyage des anciens fichiers...");
        for f in remove_files(dir, KNOWN_FILES) {
            say(&format!("  non supprimé : {f}"));
        }
        say("Extraction des fichiers...");
        let files = copy_files(dir, log)?;
        if desktop && !shortcut("CommonDesktopDirectory", dir) {
            say("Raccourci du bureau non créé");
        }
        if menu && !shortcut("CommonPrograms", dir) {
            say("Raccourci du menu Démarrer non créé");
        }
        register(dir, &files).map_err(|e| format!("Registre : {e}"))?;
        Ok(was_running)
    })();
    // La tâche est restaurée même en cas d'échec.
    if had_task && !create_task(&exe) {
        say("Démarrage auto non restauré : réactivez-le dans le menu Argotherm");
    }
    if result? {
        let _ = Command::new(&exe).current_dir(dir).spawn();
    }
    say("Argotherm a été installé avec succès.");
    Ok(())
}

struct App {
    dir: String,
    desktop: bool,
    menu: bool,
    lines: Vec<String>,
    job: Option<(Receiver<String>, std::thread::JoinHandle<Result<(), String>>)>,
    done: bool,
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        let finished = self.job.as_ref().is_some_and(|j| j.1.is_finished());
        if let Some((rx, _)) = &self.job {
            self.lines.extend(rx.try_iter());
            ctx.request_repaint_after(Duration::from_millis(100));
        }
        if finished {
            if let Some((rx, thread)) = self.job.take() {
                self.lines.extend(rx.try_iter());
                match thread.join() {
                    Ok(Ok(())) => self.done = true,
                    Ok(Err(e)) => self.lines.push(format!("ERREUR : {e}")),
                    Err(_) => self.lines.push("ERREUR : arrêt inattendu".into()),
                }
            }
        }
        egui::CentralPanel::default().show(ctx, |ui| {
            ui.heading(format!("Installer Argotherm V{}", argotherm_core::VERSION));
            ui.add_enabled_ui(self.job.is_none() && !self.done, |ui| {
                ui.horizontal(|ui| {
                    ui.text_edit_singleline(&mut self.dir);
                    if ui.button("Parcourir...").clicked() {
                        if let Some(mut p) = rfd::FileDialog::new().pick_folder() {
                            if !p.file_name().is_some_and(|n| n.eq_ignore_ascii_case("Argotherm")) {
                                p.push("Argotherm");
                            }
                            self.dir = p.display().to_string();
                        }
                    }
                });
                ui.checkbox(&mut self.desktop, "Raccourci sur le bureau");
                ui.checkbox(&mut self.menu, "Raccourci dans le menu Démarrer");
                if ui.button("Installer").clicked() {
                    self.lines.clear();
                    let (tx, rx) = channel();
                    let (dir, desktop, menu) = (PathBuf::from(self.dir.trim()), self.desktop, self.menu);
                    self.job = Some((rx, std::thread::spawn(move || install(&dir, desktop, menu, &tx))));
                }
            });
            if self.done && ui.button("Terminer").clicked() {
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
            ui.separator();
            egui::ScrollArea::vertical().stick_to_bottom(true).show(ui, |ui| {
                for line in &self.lines {
                    ui.monospace(line);
                }
            });
        });
    }
}

pub fn run() {
    let program_files = std::env::var("ProgramFiles").unwrap_or_else(|_| r"C:\Program Files".into());
    let app = App { dir: format!(r"{program_files}\Argotherm"), desktop: true, menu: true, lines: Vec::new(), job: None, done: false };
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_inner_size([520.0, 380.0]),
        ..Default::default()
    };
    let _ = eframe::run_native("Installer Argotherm", options, Box::new(|_| Ok(Box::new(app))));
}
