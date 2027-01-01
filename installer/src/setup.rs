use argotherm_core::install::{remove_files, safe_join, APP_KEY, KNOWN_FILES, UNINSTALLER, UNINSTALL_KEY};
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
        // Pas de /T sur Argotherm : la mise à jour automatique est lancée par lui.
        let tree: &[&str] = if image == "Argotherm.exe" { &["/F", "/IM"] } else { &["/F", "/T", "/IM"] };
        succeeds("taskkill.exe", &[tree, &[image]].concat());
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
    let (app, _) = RegKey::predef(HKEY_LOCAL_MACHINE).create_subkey(APP_KEY)?;
    app.set_value("LastInstallDir", &dir.as_os_str())?;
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
        // Le téléchargement en cours d'exécution reste en place.
        let old: Vec<&str> = KNOWN_FILES.iter().copied().filter(|f| *f != argotherm_core::update::SETUP_FILE).collect();
        for f in remove_files(dir, &old) {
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

/// Ce que le registre sait d'une installation précédente.
struct Previous {
    dir: Option<String>,
    /// Version installée et encore présente sur le disque.
    version: Option<String>,
}

fn previous() -> Previous {
    let hklm = RegKey::predef(HKEY_LOCAL_MACHINE);
    let read = |key: &str, name: &str| hklm.open_subkey(key).and_then(|k| k.get_value::<String, _>(name)).ok().filter(|v| !v.is_empty());
    let installed = read(UNINSTALL_KEY, "InstallLocation");
    let version = installed
        .as_ref()
        .filter(|d| Path::new(d).join("Argotherm.exe").is_file())
        .map(|_| read(UNINSTALL_KEY, "DisplayVersion").unwrap_or_else(|| "?".into()));
    Previous { dir: installed.or_else(|| read(APP_KEY, "LastInstallDir")), version }
}

const ACCENT: egui::Color32 = egui::Color32::from_rgb(59, 130, 246);
const CARD: egui::Color32 = egui::Color32::from_rgb(34, 34, 40);

struct App {
    dir: String,
    desktop: bool,
    menu: bool,
    previous: Previous,
    logo: Option<egui::TextureHandle>,
    lines: Vec<String>,
    job: Option<(Receiver<String>, std::thread::JoinHandle<Result<(), String>>)>,
    done: bool,
    /// Lancé par Argotherm : installe sans question puis relance.
    auto: bool,
    error: Option<String>,
}

fn title(text: impl Into<String>, size: f32) -> egui::RichText {
    egui::RichText::new(text).font(egui::FontId::new(size, egui::FontFamily::Name("bold".into())))
}

fn card(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui)) {
    egui::Frame::new().fill(CARD).corner_radius(10.0).inner_margin(14.0).show(ui, |ui| {
        ui.set_width(ui.available_width());
        add(ui);
    });
    ui.add_space(10.0);
}

fn primary(ui: &mut egui::Ui, text: &str) -> bool {
    let button = egui::Button::new(title(text, 16.0).color(egui::Color32::WHITE)).fill(ACCENT).corner_radius(8.0);
    ui.add_sized([ui.available_width(), 42.0], button).clicked()
}

fn setup_style(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    let windows = std::env::var_os("WINDIR").map(PathBuf::from).unwrap_or_default().join("Fonts");
    let mut bold = fonts.families.get(&egui::FontFamily::Proportional).cloned().unwrap_or_default();
    for (file, is_bold) in [("segoeui.ttf", false), ("segoeuib.ttf", true)] {
        if let Ok(data) = std::fs::read(windows.join(file)) {
            fonts.font_data.insert(file.into(), std::sync::Arc::new(egui::FontData::from_owned(data)));
            if is_bold {
                bold.insert(0, file.into());
            } else {
                fonts.families.entry(egui::FontFamily::Proportional).or_default().insert(0, file.into());
            }
        }
    }
    fonts.families.insert(egui::FontFamily::Name("bold".into()), bold);
    ctx.set_fonts(fonts);
    // Forcé : sinon le thème clair de Windows rend le texte illisible sur les cartes.
    ctx.set_theme(egui::Theme::Dark);
    let mut visuals = egui::Visuals::dark();
    visuals.panel_fill = egui::Color32::from_rgb(22, 22, 26);
    visuals.override_text_color = Some(egui::Color32::WHITE);
    visuals.selection.bg_fill = ACCENT;
    ctx.set_visuals(visuals);
    ctx.all_styles_mut(|s| {
        s.spacing.item_spacing = egui::vec2(8.0, 8.0);
        s.spacing.button_padding = egui::vec2(14.0, 6.0);
        s.spacing.icon_width = 18.0;
    });
    ctx.send_viewport_cmd(egui::ViewportCommand::SetTheme(egui::SystemTheme::Dark));
}

impl App {
    fn start_install(&mut self) {
        self.lines.clear();
        self.error = None;
        let (tx, rx) = channel();
        let (dir, desktop, menu) = (PathBuf::from(self.dir.trim()), self.desktop, self.menu);
        self.job = Some((rx, std::thread::spawn(move || install(&dir, desktop, menu, &tx))));
    }

    fn form(&mut self, ui: &mut egui::Ui) {
        if let Some(version) = &self.previous.version {
            card(ui, |ui| {
                ui.label(title(format!("Version {version} déjà installée"), 14.0));
                ui.label(self.previous.dir.as_deref().unwrap_or_default());
            });
        }
        card(ui, |ui| {
            ui.label(title("Dossier d'installation", 14.0));
            ui.horizontal(|ui| {
                let width = ui.available_width() - 110.0;
                ui.add(egui::TextEdit::singleline(&mut self.dir).desired_width(width).margin(egui::vec2(8.0, 6.0)));
                if ui.button("Parcourir...").clicked() {
                    if let Some(mut p) = rfd::FileDialog::new().pick_folder() {
                        if !p.file_name().is_some_and(|n| n.eq_ignore_ascii_case("Argotherm")) {
                            p.push("Argotherm");
                        }
                        self.dir = p.display().to_string();
                    }
                }
            });
        });
        card(ui, |ui| {
            ui.checkbox(&mut self.desktop, "Raccourci sur le bureau");
            ui.checkbox(&mut self.menu, "Raccourci dans le menu Démarrer");
        });
        let action = if self.previous.version.is_some() { "Mettre à jour" } else { "Installer" };
        if primary(ui, action) {
            self.start_install();
        }
        if self.previous.version.is_some() {
            ui.vertical_centered(|ui| {
                if ui.button("Désinstaller Argotherm").clicked() {
                    let uninstaller = Path::new(self.previous.dir.as_deref().unwrap_or_default()).join(UNINSTALLER);
                    // Le désinstalleur demande lui-même la confirmation.
                    match Command::new(&uninstaller).spawn() {
                        Ok(_) => ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close),
                        Err(e) => self.error = Some(format!("Désinstalleur introuvable : {e}")),
                    }
                }
            });
        }
    }

    fn progress(&mut self, ui: &mut egui::Ui) {
        // Les fichiers copiés sont journalisés avec deux espaces devant leur nom.
        let copied = self.lines.iter().filter(|l| l.starts_with("  ")).count();
        let ratio = if self.done { 1.0 } else { (copied as f32 / PAYLOAD.len().max(1) as f32).min(0.95) };
        card(ui, |ui| {
            let step = self.lines.iter().rev().find(|l| !l.starts_with("  ")).cloned().unwrap_or_else(|| "Préparation...".into());
            ui.label(title(step, 14.0));
            ui.add(egui::ProgressBar::new(ratio).fill(ACCENT).desired_height(8.0));
        });
        if self.done {
            if primary(ui, "Lancer Argotherm") {
                let exe = Path::new(self.dir.trim()).join("Argotherm.exe");
                let _ = Command::new(&exe).current_dir(self.dir.trim()).spawn();
                ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
            }
            ui.vertical_centered(|ui| {
                if ui.button("Fermer").clicked() {
                    ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
                }
            });
        }
    }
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
                    Ok(Ok(())) => {
                        self.done = true;
                        if self.auto {
                            if !running("Argotherm.exe") {
                                let dir = Path::new(self.dir.trim());
                                let _ = Command::new(dir.join("Argotherm.exe")).current_dir(dir).spawn();
                            }
                            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                        }
                    }
                    Ok(Err(e)) => self.error = Some(e),
                    Err(_) => self.error = Some("Arrêt inattendu".into()),
                }
                ctx.request_repaint();
            }
        }
        egui::CentralPanel::default().frame(egui::Frame::central_panel(&ctx.style()).inner_margin(20.0)).show(ctx, |ui| {
            ui.horizontal(|ui| {
                if let Some(logo) = &self.logo {
                    ui.add(egui::Image::new((logo.id(), egui::vec2(48.0, 48.0))));
                }
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    ui.label(title("Argotherm", 24.0));
                    ui.label(format!("Installation de la version {}", argotherm_core::VERSION));
                });
            });
            ui.add_space(8.0);
            if let Some(error) = &self.error {
                card(ui, |ui| {
                    ui.colored_label(egui::Color32::from_rgb(248, 113, 113), error);
                });
            }
            if self.job.is_some() || self.done {
                self.progress(ui);
            } else {
                self.form(ui);
            }
            if !self.lines.is_empty() {
                ui.collapsing("Détails", |ui| {
                    egui::ScrollArea::vertical().stick_to_bottom(true).show(ui, |ui| {
                        for line in &self.lines {
                            ui.monospace(line);
                        }
                    });
                });
            }
        });
    }
}

pub fn run() {
    let program_files = std::env::var("ProgramFiles").unwrap_or_else(|_| r"C:\Program Files".into());
    let previous = previous();
    let dir = previous.dir.clone().unwrap_or_else(|| format!(r"{program_files}\Argotherm"));
    let icon = image::load_from_memory(include_bytes!("../../assets/Argotherm.ico")).ok().map(|i| i.into_rgba8());
    let mut viewport = egui::ViewportBuilder::default().with_inner_size([520.0, 500.0]).with_resizable(false);
    if let Some(i) = &icon {
        viewport = viewport.with_icon(egui::IconData { rgba: i.as_raw().clone(), width: i.width(), height: i.height() });
    }
    let options = eframe::NativeOptions { viewport, centered: true, ..Default::default() };
    let _ = eframe::run_native(
        "Installer Argotherm",
        options,
        Box::new(move |cc| {
            setup_style(&cc.egui_ctx);
            let logo = icon.map(|i| {
                let i = image::imageops::resize(&i, 96, 96, image::imageops::FilterType::Lanczos3);
                let image = egui::ColorImage::from_rgba_unmultiplied([96, 96], i.as_raw());
                cc.egui_ctx.load_texture("logo", image, egui::TextureOptions::LINEAR)
            });
            // Les raccourcis existants restent tels quels lors d'une mise à jour automatique.
            let auto = previous.version.is_some() && std::env::args().any(|a| a == "/update");
            let mut app = App { dir, desktop: !auto, menu: !auto, previous, logo, lines: Vec::new(), job: None, done: false, auto, error: None };
            if auto {
                app.start_install();
            }
            Ok(Box::new(app))
        }),
    );
}
