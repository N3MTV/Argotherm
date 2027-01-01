//! Fenêtre principale : vue réduite, barre compacte, vue développée. Les réglages sont dans menu.rs.
use crate::fps_engine::Engine;
use crate::overlay::{Config, Overlay};
use crate::sensors::{self, Plan, Shared, Snapshot};
use crate::widgets::{alert_mark, alert_phase, breathing, arrow_up, bold, brackets, glyph_button, gradient, rgb, ring, sparkline, triangle, Dir, Glyph};
use argotherm_core::fps::{self, Stats};
use argotherm_core::rows::{Row, Value};
use argotherm_core::state::UiState;
use argotherm_core::theme::{look, temp_level, Gauge, Look, Palette, PALETTES};
use argotherm_core::text::{fill_ratio, split_value};
use eframe::egui::{self, Align2, Color32, FontFamily, FontId, RichText, ViewportCommand as Cmd};
use std::collections::{BTreeSet, HashMap, VecDeque};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::sync::Arc;
use std::time::Duration;

pub const FPS_COLORS: [(&str, u32); 5] = [("Blanc", 0xffffff), ("Vert", 0x22c55e), ("Jaune", 0xfacc15), ("Rouge", 0xef4444), ("Bleu", 0x3b82f6)];

/// Niveau de transparence 0..10 vers l'opacité de la fenêtre (45 % au minimum, comme l'original).
fn opacity(level: u8) -> u8 {
    255 - level.min(10) * 14
}

/// Recadre sur le dessin (toutes les icônes paraissent alors de même taille) puis réduit proprement.
fn icon_image(i: image::RgbaImage) -> egui::ColorImage {
    let (mut x0, mut y0, mut x1, mut y1) = (i.width(), i.height(), 0, 0);
    for (x, y, p) in i.enumerate_pixels() {
        if p.0[3] > 20 {
            (x0, y0, x1, y1) = (x0.min(x), y0.min(y), x1.max(x + 1), y1.max(y + 1));
        }
    }
    let crop = if x1 > x0 && y1 > y0 { image::imageops::crop_imm(&i, x0, y0, x1 - x0, y1 - y0).to_image() } else { i };
    let small = image::DynamicImage::ImageRgba8(crop).resize(80, 80, image::imageops::FilterType::Lanczos3).into_rgba8();
    egui::ColorImage::from_rgba_unmultiplied([small.width() as usize, small.height() as usize], &small)
}

macro_rules! icons {
    ($ctx:expr, $($cat:literal => $file:literal),*) => {{
        let mut map = HashMap::new();
        $(if let Ok(i) = image::load_from_memory(include_bytes!(concat!("../../assets/", $file, ".ico"))) {
            map.insert($cat, $ctx.load_texture($cat, icon_image(i.into_rgba8()), egui::TextureOptions::LINEAR));
        })*
        map
    }};
}

pub struct App {
    icons: HashMap<&'static str, egui::TextureHandle>,
    pub state: UiState,
    settings: PathBuf,
    dir: PathBuf,
    pub shared: Shared,
    plan: Sender<Plan>,
    pub open_groups: BTreeSet<String>,
    pub maxima: HashMap<String, f64>,
    history: HashMap<String, VecDeque<f64>>,
    seq: u64,
    menu: bool,
    pub tab: usize,
    pub confirm_reset: bool,
    pub autostart: bool,
    pos: Option<egui::Pos2>,
    restored: bool,
    size: egui::Vec2,
    /// Facteur de taille de la vue réduite (1 ailleurs).
    scale: f32,
    /// Images restantes avant de vérifier que la fenêtre tient à l'écran.
    settle: u8,
    pub fps: Option<Engine>,
    overlay: Option<Overlay>,
    start_hidden: bool,
    quit: Arc<AtomicBool>,
    pub updater: crate::update::Updater,
    /// Numéro de la dernière demande de diagnostic et état affiché sous le bouton.
    pub diagnose: u32,
    pub diagnostic: Option<String>,
    /// (processeur, carte graphique) en alerte.
    hot: (bool, bool),
    /// Phase de la pulsation d'alerte (0 à 1).
    pulse: f32,
    /// Découpe demandée (vue classique) et découpe en place.
    shape: Shape,
    applied_shape: Shape,
    /// Déplacement en cours : aimanter au relâchement.
    dragging: bool,
    /// Bords à retrouver après un changement de taille.
    anchor: crate::win::Edges,
    #[cfg(windows)]
    _tray: Option<tray_icon::TrayIcon>,
}

type Shape = Option<(i32, i32, i32, Vec<(i32, i32)>)>;

fn plan_of(s: &UiState, open: &BTreeSet<String>, menu: bool, diagnose: u32) -> Plan {
    let fps_on = s.show_fps || s.show_fps_compact;
    Plan {
        interval: Duration::from_millis(s.refresh_ms),
        diagnose,
        expanded: s.expanded && !menu,
        anti_lag: s.anti_lag,
        background: (s.alerts && s.alert_sound) || (fps_on && s.fps_detached && s.overlay_temps),
        alerts: s.alerts.then(|| (f64::from(s.alert_cpu), f64::from(s.alert_gpu))),
        alert_sound: s.alert_sound,
        pinned: s.pinned,
        motherboard: s.motherboard,
        cooling: s.cooling,
        memory: s.memory,
        storage: s.storage,
        storage_visible: open.iter().any(|g| g.starts_with("STORAGE:")),
        disabled_storage: s.disabled_storage.iter().map(|n| n.to_lowercase()).collect(),
    }
}

fn read_position(path: &std::path::Path) -> Option<egui::Pos2> {
    let text = std::fs::read_to_string(path).ok()?;
    let get = |key: &str| text.lines().find_map(|l| l.trim().strip_prefix(key)?.replace(',', ".").parse::<f32>().ok());
    Some(egui::pos2(get("X=")?, get("Y=")?))
}

pub fn run(dir: PathBuf, settings: PathBuf, demo: Option<PathBuf>, start_hidden: bool) -> eframe::Result {
    let text = |name: &str| std::fs::read_to_string(settings.join(name)).unwrap_or_default();
    let state = UiState::parse(&text("etat_interface.txt"));
    let open_groups: BTreeSet<String> = text("groupes_repliables_v7_1.txt").trim_start_matches('\u{feff}').lines().map(|l| l.trim().to_string()).filter(|l| !l.is_empty()).collect();
    let pos = read_position(&settings.join("position_fenetre.txt"));

    let icon = image::load_from_memory(include_bytes!("../../assets/Argotherm.ico")).ok().map(|i| {
        let i = i.into_rgba8();
        egui::IconData { width: i.width(), height: i.height(), rgba: i.into_raw() }
    });
    let mut viewport = egui::ViewportBuilder::default()
        .with_title(crate::tray::TITLE)
        .with_decorations(false)
        .with_resizable(false)
        .with_taskbar(false)
        .with_transparent(true)
        .with_inner_size([188.0, 40.0])
        .with_position(pos.unwrap_or(egui::pos2(40.0, 40.0)));
    if let Some(icon) = icon {
        viewport = viewport.with_icon(icon);
    }
    let options = eframe::NativeOptions { viewport, ..Default::default() };

    let demo_mode = demo.is_some();
    eframe::run_native(
        crate::tray::TITLE,
        options,
        Box::new(move |cc| {
            let ctx = cc.egui_ctx.clone();
            crate::widgets::install_fonts(&ctx);
            let shared: Shared = Arc::new(std::sync::Mutex::new(Snapshot::default()));
            let repaint = ctx.clone();
            let plan = sensors::spawn(dir.clone(), demo, plan_of(&state, &open_groups, false, 0), shared.clone(), move || repaint.request_repaint());
            let quit = Arc::new(AtomicBool::new(false));
            let again = ctx.clone();
            let updater = crate::update::Updater::new(dir.clone(), quit.clone(), move || again.request_repaint());
            // Pas de réseau en mode démonstration.
            if state.check_updates && !demo_mode {
                updater.check(true);
            }
            let _tray = crate::tray::create(quit.clone(), move || ctx.request_repaint());
            let icons = icons!(cc.egui_ctx, "CPU" => "CPU", "GPU" => "GPU", "CM" => "CM", "REFR" => "REFR", "RAM" => "RAM", "NVME" => "NVMe", "SSD" => "SSD", "HDD" => "HDD");
            Ok(Box::new(App {
                icons,
                state,
                settings,
                dir,
                shared,
                plan,
                open_groups,
                maxima: HashMap::new(),
                history: HashMap::new(),
                seq: 0,
                menu: false,
                tab: 0,
                confirm_reset: false,
                autostart: crate::autostart::enabled(),
                pos,
                restored: false,
                size: egui::Vec2::ZERO,
                settle: 2,
                scale: 1.0,
                fps: None,
                overlay: None,
                start_hidden,
                quit,
                updater,
                diagnose: 0,
                diagnostic: None,
                hot: (false, false),
                pulse: 0.0,
                shape: None,
                applied_shape: None,
                dragging: false,
                anchor: Default::default(),
                #[cfg(windows)]
                _tray,
            }))
        }),
    )
}

impl App {
    fn persist(&self) {
        let _ = std::fs::create_dir_all(&self.settings);
        let write = |name: &str, text: String| {
            if let Err(e) = std::fs::write(self.settings.join(name), text) {
                crate::log::write(&format!("Sauvegarde {name} impossible : {e}"));
            }
        };
        write("etat_interface.txt", self.state.serialize());
        write("groupes_repliables_v7_1.txt", self.open_groups.iter().map(|g| format!("{g}\r\n")).collect());
        if let Some(p) = self.pos {
            write("position_fenetre.txt", format!("X={:.0}\r\nY={:.0}\r\n", p.x, p.y));
        }
    }

    pub fn send_plan(&self) {
        let _ = self.plan.send(plan_of(&self.state, &self.open_groups, self.menu, self.diagnose));
    }

    /// Enregistre et transmet le nouveau plan de lecture.
    pub fn changed(&self) {
        self.send_plan();
        self.persist();
    }

    pub fn palette(&self) -> &'static Palette {
        &PALETTES[self.state.skin.min(PALETTES.len() - 1)]
    }

    pub fn look(&self) -> Look {
        look(self.state.skin)
    }

    pub fn apply_pin(&self, ctx: &egui::Context) {
        let level = if self.state.pinned { egui::WindowLevel::AlwaysOnTop } else { egui::WindowLevel::Normal };
        ctx.send_viewport_cmd(Cmd::WindowLevel(level));
    }

    pub fn set_menu(&mut self, on: bool) {
        self.menu = on;
        self.confirm_reset = false;
        self.send_plan();
    }

    fn set_expanded(&mut self, on: bool) {
        self.state.expanded = on;
        self.changed();
    }

    /// Couleur du texte : blanc, sauf sur le thème clair (pas de gris, peu lisible sur certains écrans).
    fn ink(&self) -> Color32 {
        if self.look().light { rgb(self.palette().text) } else { Color32::WHITE }
    }

    fn is_hot(&self, key: &str) -> bool {
        (key == "CPU" && self.hot.0) || (key == "GPU" && self.hot.1)
    }

    /// Couleur d'une température en alerte : claire sur le halo, animée en mode respiration.
    fn hot_ink(&self, key: &str, normal: Color32) -> Color32 {
        if !self.is_hot(key) {
            return normal;
        }
        match (self.state.alert_style, self.look().light) {
            (0, false) => Color32::WHITE,
            (0, true) => Color32::from_rgb(0x6b, 0x00, 0x14),
            (4, _) => breathing(rgb(self.palette().temp[5]), self.pulse),
            _ => normal,
        }
    }

    /// Effet d'alerte de la ligne `key` si elle chauffe (vide sinon).
    fn hot_shapes(&self, key: &str, value: egui::Rect, dot: egui::Pos2) -> Vec<egui::Shape> {
        let hot = match key {
            "CPU" => self.hot.0,
            "GPU" => self.hot.1,
            _ => false,
        };
        if hot { alert_mark(self.state.alert_style, value, dot, rgb(self.palette().temp[5]), self.pulse) } else { Vec::new() }
    }

    fn value_color(&self, r: &Row) -> Color32 {
        let p = self.palette();
        match r.value {
            Value::Temp(t) => rgb(p.temp[temp_level(t, r.cat)]),
            Value::Rpm(_) if r.main => rgb(p.text_fan),
            _ if r.cat == "RAM" && r.main => rgb(p.text_ram),
            _ => self.ink(),
        }
    }

    fn visible<'a>(&self, rows: &'a [Row]) -> Vec<&'a Row> {
        let mut out: Vec<&Row> = rows.iter()
            .filter(|r| self.state.shows(r.group.split(':').next().unwrap_or_default()))
            .filter(|r| r.main || self.open_groups.contains(&r.group))
            .filter(|r| self.state.show_hidden || r.main || !(r.hidden_by_default || r.unavailable()))
            .filter(|r| self.state.show_hidden || r.value != Value::Rpm(Some(0.0)) || r.group == "GPU" || r.key.contains("CORSAIR"))
            .collect();
        // Tri stable : l'ordre à l'intérieur d'une catégorie est conservé.
        out.sort_by_key(|r| self.state.rank(&r.group));
        out
    }

    fn fps_style(&self) -> (u32, f32) {
        let color = FPS_COLORS.iter().find(|c| c.0 == self.state.fps_color).map_or(0xffffff, |c| c.1);
        // Sur un thème clair, le blanc serait illisible.
        let color = if color == 0xffffff && self.look().light { self.palette().text } else { color };
        (color, [13.0, 16.0, 20.0][usize::from(self.state.fps_size.min(2))])
    }

    fn fps_label(&self, ui: &mut egui::Ui, stats: Stats) {
        let (color, size) = self.fps_style();
        ui.label(bold(fps::label(self.state.fps_label_mode, stats.fps), size * self.scale).color(rgb(color)));
    }

    fn temps(&self, ui: &mut egui::Ui, rows: &[Row]) {
        let p = self.palette();
        let mut keys = ["CPU", "GPU"];
        keys.sort_by_key(|k| self.state.rank(k));
        for (i, key) in keys.into_iter().enumerate() {
            let value = rows.iter().find(|r| r.key == key).and_then(Row::temperature);
            let s = self.scale;
            ui.spacing_mut().item_spacing.x = 5.0 * s;
            if i > 0 {
                let (rect, _) = ui.allocate_exact_size(egui::vec2(2.0, 16.0 * s), egui::Sense::hover());
                ui.painter().rect_filled(rect, 1.0, self.ink().gamma_multiply(0.4));
            }
            ui.label(bold(key, 17.0 * s).color(self.ink()));
            let text = value.map_or_else(|| "—".into(), |v| format!("{v:.0}°C"));
            let under = ui.painter().add(egui::Shape::Noop);
            let shown = ui.label(bold(text, 17.0 * s).color(self.hot_ink(key, rgb(p.temp[temp_level(value, key)])))).rect;
            let dot = egui::pos2(shown.left() - 2.5 * s, shown.top() + 4.0 * s);
            ui.painter().set(under, egui::Shape::Vec(self.hot_shapes(key, shown, dot)));
            ui.add_space(5.0 * s);
        }
    }

    fn icon_button(&self, ui: &mut egui::Ui, glyph: Glyph, tip: &str, on: bool) -> bool {
        let size = if self.state.expanded || self.menu { egui::vec2(30.0, 26.0) } else { egui::vec2(22.0, 20.0) * self.scale };
        glyph_button(ui, glyph, size, self.ink(), on, tip)
    }

    pub fn close_button(&mut self, ui: &mut egui::Ui) {
        if self.icon_button(ui, Glyph::Close, "Fermer", false) {
            if self.state.minimize_to_tray && cfg!(windows) {
                self.persist();
                ui.ctx().send_viewport_cmd(Cmd::Visible(false));
            } else {
                ui.ctx().send_viewport_cmd(Cmd::Close);
            }
        }
    }

    fn pin_button(&mut self, ui: &mut egui::Ui) {
        if self.icon_button(ui, Glyph::Pin, "Toujours devant", self.state.pinned) {
            self.state.pinned = !self.state.pinned;
            self.apply_pin(ui.ctx());
            self.changed();
        }
    }

    /// Barre compacte : tout sur une ligne, la fenêtre prend exactement sa largeur.
    fn compact_bar(&mut self, ui: &mut egui::Ui, rows: &[Row], stats: Stats) -> egui::Vec2 {
        ui.horizontal(|ui| {
            ui.set_min_height(26.0 * self.scale);
            self.temps(ui, rows);
            if self.state.show_fps_compact && !self.state.fps_detached {
                self.fps_label(ui, stats);
                ui.add_space(6.0);
            }
            ui.spacing_mut().item_spacing.x = 0.0;
            if self.icon_button(ui, Glyph::Triangle(Dir::Down), "Développer", false) {
                self.set_expanded(true);
            }
            self.pin_button(ui);
            if self.icon_button(ui, Glyph::Menu, "Réglages", false) {
                self.set_menu(true);
            }
            self.close_button(ui);
        })
        .response
        .rect
        .size()
    }

    /// Vue réduite « classique », aux mesures de la version d'origine : bandeau ARGOTHERM,
    /// CPU | GPU de part et d'autre d'un séparateur, flèche à cheval sur le bord du bas.
    fn classic(&mut self, ui: &mut egui::Ui, rows: &[Row], stats: Stats) -> egui::Vec2 {
        let (p, style, k) = (self.palette(), self.look(), self.scale);
        let fps = self.state.show_fps_compact && !self.state.fps_detached;
        let width = (188.0 * k).round();
        let body = ((if fps { 70.0 } else { 50.0 }) * k).round();
        let total = body + (7.0 * k).round();
        let origin = ui.max_rect().min;
        let at = |x: f32, y: f32| origin + egui::vec2(x * k, y * k);
        let card = egui::Rect::from_min_size(origin, egui::vec2(width, body));
        let radius = (10.0 * k).round();

        let painter = ui.painter().clone();
        painter.rect_filled(card, radius, rgb(p.background));
        if let Some(bottom) = style.gradient {
            painter.add(gradient(card, radius, rgb(p.background), rgb(bottom)));
        }
        let header = egui::Rect::from_min_size(at(2.0, 2.0), egui::vec2(width - 4.0 * k, 22.0 * k));
        let round = radius.min(12.0) as u8;
        painter.rect_filled(header, egui::CornerRadius { nw: round, ne: round, sw: 0, se: 0 }, rgb(p.card));
        // Bordure gris clair attachée à l'interface ; les designs gardent leur contour propre.
        let grey = if style.light { 0x94a3b8 } else { 0x6c6d70 };
        let border = rgb(style.card_border.unwrap_or(grey));
        painter.rect_stroke(card, radius, (1.5 * k, border), egui::StrokeKind::Inside);

        painter.text(at(13.0, 13.0), egui::Align2::LEFT_CENTER, "ARGOTHERM", self.font(12.0 * k, true), self.ink());
        let button = |x: f32| egui::Rect::from_min_size(at(x, 3.0), egui::vec2(24.0, 20.0) * k);
        ui.spacing_mut().item_spacing = egui::Vec2::ZERO;
        ui.put(button(98.0), |ui: &mut egui::Ui| {
            self.pin_button(ui);
            ui.response()
        });
        ui.put(button(128.0), |ui: &mut egui::Ui| {
            if self.icon_button(ui, Glyph::Menu, "Réglages", false) {
                self.set_menu(true);
            }
            ui.response()
        });
        ui.put(button(158.0), |ui: &mut egui::Ui| {
            self.close_button(ui);
            ui.response()
        });

        let mut keys = ["CPU", "GPU"];
        keys.sort_by_key(|key| self.state.rank(key));
        for (key, center) in keys.into_iter().zip([47.0, 141.0]) {
            let value = rows.iter().find(|r| r.key == key).and_then(Row::temperature);
            let text = value.map_or_else(|| "—".into(), |v| format!("{v:.0}°C"));
            let label = painter.layout_no_wrap(key.into(), self.font(15.0 * k, true), self.ink());
            let color = self.hot_ink(key, rgb(p.temp[temp_level(value, key)]));
            let number = painter.layout_no_wrap(text, self.font(15.0 * k, true), color);
            let gap = 8.0 * k;
            let left = at(center, 36.0) - egui::vec2((label.size().x + gap + number.size().x) / 2.0, label.size().y / 2.0);
            let second = left + egui::vec2(label.size().x + gap, 0.0);
            let value_rect = egui::Rect::from_min_size(second, number.size());
            let dot = egui::pos2(second.x - gap / 2.0, second.y + number.size().y / 2.0);
            painter.extend(self.hot_shapes(key, value_rect, dot));
            painter.galley(left, label, self.ink());
            painter.galley(second, number, color);
        }
        let separator = if style.light { Color32::from_rgb(0x94, 0xa3, 0xb8) } else { Color32::from_rgb(0x6c, 0x6d, 0x70) };
        painter.line_segment([at(94.0, 29.0), at(94.0, 43.0)], egui::Stroke::new(2.0 * k, separator));
        if fps {
            let (color, size) = self.fps_style();
            painter.text(at(94.0, 57.0), egui::Align2::CENTER_CENTER, fps::label(self.state.fps_label_mode, stats.fps), self.font(size * k, true), rgb(color));
        }

        // La flèche dépasse sous la fenêtre : une région Windows découpe le reste.
        let (cx, half) = (origin.x + width / 2.0, 8.0 * k);
        let y = origin.y + body;
        let outer = [egui::pos2(cx - half - 2.0, y - 4.0), egui::pos2(cx + half + 2.0, y - 4.0), egui::pos2(cx + half + 2.0, y - 2.0), egui::pos2(cx, total + origin.y), egui::pos2(cx - half - 2.0, y - 2.0)];
        painter.add(egui::Shape::convex_polygon(outer.to_vec(), rgb(p.background), egui::Stroke::NONE));
        let hit = egui::Rect::from_min_max(egui::pos2(cx - 20.0 * k, y - 10.0 * k), egui::pos2(cx + 20.0 * k, total + origin.y));
        let arrow = ui.interact(hit, ui.id().with("expand"), egui::Sense::click());
        let color = if arrow.hovered() { Color32::from_rgb(0x3b, 0x82, 0xf6) } else { self.ink() };
        let tip = vec![egui::pos2(cx - half, y - 3.0), egui::pos2(cx + half, y - 3.0), egui::pos2(cx, total + origin.y - 2.0)];
        painter.add(egui::Shape::convex_polygon(tip, color, egui::Stroke::NONE));
        if arrow.clicked() {
            self.set_expanded(true);
        }

        let px = ui.ctx().pixels_per_point();
        let to_px = |v: f32| (v * px).round() as i32;
        self.shape = Some((to_px(width), to_px(body), to_px(radius), outer.iter().map(|q| (to_px(q.x - origin.x), to_px(q.y - origin.y))).collect()));
        egui::vec2(width, total)
    }

    fn expanded(&mut self, ui: &mut egui::Ui, snapshot: &Snapshot, stats: Stats, max_height: f32) {
        let p = self.palette();
        ui.horizontal(|ui| {
            ui.set_min_height(26.0);
            ui.add_space(9.0);
            ui.label(bold("ARGOTHERM", 16.0));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                // Boutons rapprochés du bord droit.
                ui.add_space(-6.0);
                self.close_button(ui);
                if self.icon_button(ui, Glyph::Menu, "Réglages", false) {
                    self.set_menu(true);
                }
                self.pin_button(ui);
            });
        });
        ui.add_space(2.0);
        let mut toggled = None;
        let mut reset_peaks: Vec<String> = Vec::new();
        egui::ScrollArea::vertical().max_height(max_height).min_scrolled_height(max_height).auto_shrink([false, true]).show(ui, |ui| {
            if let Some(status) = &snapshot.status {
                ui.label(RichText::new(status).color(rgb(p.temp[4])));
            }
            if self.state.show_fps && !self.state.fps_detached {
                crate::widgets::card(ui, rgb(p.card), "", |ui| {
                    ui.horizontal(|ui| {
                        self.fps_label(ui, stats);
                        let n = |v: Option<f64>| v.map_or_else(|| "—".to_string(), |v| format!("{v:.0}"));
                        if self.state.fps_lows {
                            ui.label(RichText::new(format!("1% {}   0,1% {}", n(stats.low1), n(stats.low01))).color(self.ink()));
                        }
                    });
                    if let Some(engine) = &self.fps {
                        ui.label(RichText::new(engine.status()).size(11.0).color(self.ink()));
                    }
                });
            }
            // Un groupe = une carte : la ligne principale puis son détail.
            let rows = self.visible(&snapshot.rows);
            for group in rows.chunk_by(|a, b| a.group == b.group) {
                let children = snapshot.rows.iter().any(|r| !r.main && r.group == group[0].group);
                let mut header = None;
                let style = self.look();
                let card = egui::Frame::new()
                    .fill(rgb(p.card))
                    .stroke(style.card_border.map_or(egui::Stroke::NONE, |c| egui::Stroke::new(1.0_f32, rgb(c))))
                    .corner_radius(f32::from(style.card_radius))
                    .inner_margin(egui::Margin { left: 10, right: 12, top: 6, bottom: 6 })
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.spacing_mut().item_spacing.y = 2.0;
                        for row in group {
                            if row.main {
                                header = Some(self.main_row(ui, row, children));
                            } else {
                                self.detail_row(ui, row);
                            }
                        }
                    })
                    .response;
                // Repère coloré à gauche : l'état se lit d'un coup d'œil.
                let strip = egui::Rect::from_min_size(card.rect.left_top() + egui::vec2(0.0, 8.0), egui::vec2(3.0, card.rect.height() - 16.0));
                let color = group.iter().find(|r| r.main).map_or(rgb(p.bar), |r| self.value_color(r));
                if style.strip {
                    ui.painter().rect_filled(strip, 1.5, color);
                }
                if style.brackets {
                    brackets(ui.painter(), card.rect, rgb(style.accent));
                }
                // Clic sur l'en-tête : détail. Clic droit sur la carte : actions.
                let card = card.interact(egui::Sense::click());
                let over_header = header.is_some_and(|h: egui::Response| card.hover_pos().is_some_and(|p| p.y <= h.rect.bottom()));
                if children && over_header {
                    if card.clicked() {
                        toggled = Some(group[0].group.clone());
                    }
                    ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                }
                card.context_menu(|ui| {
                    if ui.button("Remettre ses pics à zéro").clicked() {
                        reset_peaks.extend(snapshot.rows.iter().filter(|r| r.group == group[0].group).map(|r| r.key.clone()));
                        ui.close();
                    }
                    if ui.button("Copier ces valeurs").clicked() {
                        let lines: Vec<String> = group.iter().map(|r| format!("{} : {}", r.name.replace('\n', " "), r.text())).collect();
                        ui.ctx().copy_text(format!("{}\r\n{}", group[0].hardware, lines.join("\r\n")));
                        ui.close();
                    }
                });
            }
        });
        for key in reset_peaks {
            self.maxima.remove(&key);
        }
        if let Some(group) = toggled {
            if !self.open_groups.remove(&group) {
                self.open_groups.insert(group);
            }
            self.changed();
        }
        ui.add_space(4.0);
        ui.vertical_centered(|ui| {
            if glyph_button(ui, Glyph::Triangle(Dir::Up), egui::vec2(60.0, 24.0), self.ink(), false, "Réduire") {
                self.set_expanded(false);
            }
        });
    }

    fn font(&self, size: f32, strong: bool) -> FontId {
        let family = match (self.palette().mono, strong) {
            (true, _) => FontFamily::Monospace,
            (false, true) => FontFamily::Name("bold".into()),
            (false, false) => FontFamily::Proportional,
        };
        FontId::new(size, family)
    }

    /// Écrit un texte calé à droite sur `right` et renvoie le bord gauche obtenu.
    fn put(&self, ui: &egui::Ui, right: egui::Pos2, text: &str, size: f32, strong: bool, color: Color32) -> f32 {
        ui.painter().text(right, Align2::RIGHT_BOTTOM, text, self.font(size, strong), color).left()
    }

    fn peak(&self, row: &Row) -> Option<f64> {
        self.maxima.get(&row.key).copied().filter(|_| self.state.show_max && row.temperature().is_some())
    }

    /// En-tête d'une carte : flèche, grande icône, matériel, puis valeur et pic en colonne.
    fn main_row(&self, ui: &mut egui::Ui, row: &Row, children: bool) -> egui::Response {
        let ink = self.ink();
        let response = ui
            .horizontal(|ui| {
                ui.set_min_height(42.0);
                ui.spacing_mut().item_spacing.x = 0.0;
                let (chevron, _) = ui.allocate_exact_size(egui::vec2(12.0, 42.0), egui::Sense::hover());
                if children {
                    let dir = if self.open_groups.contains(&row.group) { Dir::Down } else { Dir::Right };
                    triangle(ui.painter(), chevron.center(), 12.0, dir, ink);
                }
                ui.add_space(14.0);
                let (slot, _) = ui.allocate_exact_size(egui::vec2(44.0, 42.0), egui::Sense::hover());
                let style = self.look();
                let p = self.palette();
                let ringed = style.gauge == Gauge::Ring;
                if ringed {
                    ring(ui.painter(), slot.center(), 21.0, self.level(row).unwrap_or(0.0), self.value_color(row), rgb(p.bar));
                }
                if let Some(icon) = self.icons.get(row.cat) {
                    let size = icon.size_vec2();
                    let (w, h) = if ringed { (27.0, 25.0) } else { (40.0, 36.0) };
                    let size = size * (w / size.x).min(h / size.y);
                    egui::Image::new((icon.id(), size)).paint_at(ui, egui::Rect::from_center_size(slot.center(), size));
                }
                ui.add_space(24.0);
                let room = (ui.available_width() - 96.0).max(60.0);
                ui.vertical(|ui| {
                    ui.set_width(room);
                    ui.spacing_mut().item_spacing.y = 0.0;
                    ui.add_space(3.0);
                    let line = |text: RichText| egui::Label::new(text).selectable(false).truncate();
                    ui.add(line(RichText::new(&row.name).size(13.5).color(ink)));
                    if !row.hardware.is_empty() {
                        ui.add(line(RichText::new(&row.hardware).size(11.0).color(ink)));
                    }
                });
                let (rect, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 42.0), egui::Sense::hover());
                let value = row.text();
                let (number, unit, sub) = split_value(&value);
                let peak = self.peak(row);
                let two_lines = peak.is_some() || !sub.is_empty();
                let top = if two_lines { rect.top() + 22.0 } else { rect.top() + 32.0 };
                // Colonne d'unité fixe : la valeur et son pic s'alignent l'un sous l'autre.
                let column = rect.right() - if unit == "°C" { 18.0 } else { 0.0 };
                let mut x = column;
                if unit == "°C" {
                    // En mode respiration, « °C » s'anime avec le chiffre.
                    let unit_ink = if self.state.alert_style == 4 { self.hot_ink(&row.key, ink) } else { ink };
                    self.put(ui, egui::pos2(rect.right(), top - 1.0), unit, 11.0, false, unit_ink);
                } else if !unit.is_empty() {
                    x = self.put(ui, egui::pos2(rect.right(), top - 1.0), unit, 11.0, false, ink) - 4.0;
                }
                let size = if number.len() > 9 { 14.0 } else { 15.0 };
                let width = ui.painter().layout_no_wrap(number.to_string(), self.font(size, true), ink).size().x;
                let value_rect = egui::Rect::from_min_max(egui::pos2(x - width, top - size * 1.2), egui::pos2(x, top));
                ui.painter().extend(self.hot_shapes(&row.key, value_rect, egui::pos2(value_rect.left() - 9.0, value_rect.center().y)));
                if self.look().glow {
                    let halo = self.value_color(row).gamma_multiply(0.16);
                    for (dx, dy) in [(-1.6, 0.0), (1.6, 0.0), (0.0, -1.6), (0.0, 1.6), (-1.1, -1.1), (1.1, 1.1), (-1.1, 1.1), (1.1, -1.1)] {
                        self.put(ui, egui::pos2(x + dx, top + dy), number, size, true, halo);
                    }
                }
                self.put(ui, egui::pos2(x, top), number, size, true, self.hot_ink(&row.key, self.value_color(row)));
                let bottom = rect.bottom() + 1.0;
                if let Some(max) = peak {
                    self.put(ui, egui::pos2(rect.right(), bottom - 1.0), "°C", 11.0, false, ink);
                    let left = self.put(ui, egui::pos2(column, bottom), &format!("{max:.0}"), 15.0, true, ink);
                    arrow_up(ui.painter(), egui::pos2(left - 8.0, bottom - 9.0), 11.0, ink);
                } else if !sub.is_empty() {
                    self.put(ui, egui::pos2(rect.right(), bottom), sub, 15.0, true, ink);
                }
            })
            .response;
        self.header_gauge(ui, row);
        if let Some(h) = self.history.get(&row.key).filter(|h| self.state.history && h.len() > 1) {
            sparkline(ui, h.iter().copied(), h.len(), self.value_color(row));
        }
        response
    }

    /// Remplissage d'une jauge : température de 30 à 100 °C, ou part de mémoire utilisée.
    fn level(&self, row: &Row) -> Option<f32> {
        match row.temperature() {
            Some(t) => Some(((t - 30.0) / 70.0).clamp(0.03, 1.0) as f32),
            // Mémoire : « 15,1 Go (48%) » ; sinon « utilisé / total ».
            None => {
                let text = row.text();
                let percent = split_value(&text).2.strip_suffix('%').and_then(|v| v.parse::<f32>().ok());
                percent.map(|v| (v / 100.0).clamp(0.0, 1.0)).or_else(|| fill_ratio(&text))
            }
        }
    }

    /// Jauge sous l'en-tête des designs « trait » et « segments ».
    fn header_gauge(&self, ui: &mut egui::Ui, row: &Row) {
        let style = self.look();
        if !matches!(style.gauge, Gauge::Line | Gauge::Segments) {
            return;
        }
        let Some(ratio) = self.level(row) else { return };
        let (rect, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 4.0), egui::Sense::hover());
        let (color, track) = (self.value_color(row), rgb(self.palette().bar));
        if style.gauge == Gauge::Line {
            ui.painter().rect_filled(rect, 2.0, track);
            ui.painter().rect_filled(egui::Rect::from_min_size(rect.min, egui::vec2(rect.width() * ratio, rect.height())), 2.0, color);
        } else {
            let step = rect.width() / 32.0;
            for i in 0..32 {
                let part = egui::Rect::from_min_size(rect.min + egui::vec2(step * i as f32, 0.0), egui::vec2(step - 2.0, rect.height()));
                ui.painter().rect_filled(part, 0.0, if (i as f32) < ratio * 32.0 { color } else { track });
            }
        }
    }

    /// Ligne de détail, alignée sous le nom du matériel.
    fn detail_row(&self, ui: &mut egui::Ui, row: &Row) {
        let p = self.palette();
        let ink = self.ink();
        let value = row.text();
        // Jauge sous l'espace disque et la mémoire vidéo.
        let fill = fill_ratio(&value);
        let height = if fill.is_some() { 27.0 } else { 22.0 };
        let (rect, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), height), egui::Sense::hover());
        let indent = rect.left() + 94.0;
        ui.painter().hline(indent..=rect.right(), rect.top(), (1.0_f32, rgb(p.border)));
        let (number, unit, sub) = split_value(&value);
        let bottom = rect.bottom() - if fill.is_some() { 7.0 } else { 2.0 };
        if let Some(ratio) = fill {
            let bar = egui::Rect::from_min_max(egui::pos2(indent, rect.bottom() - 5.0), egui::pos2(rect.right(), rect.bottom() - 2.0));
            ui.painter().rect_filled(bar, 1.5, rgb(p.bar));
            let color = if ratio >= 0.9 { rgb(p.temp[5]) } else if ratio >= 0.8 { rgb(p.temp[4]) } else { rgb(p.temp[1]) };
            ui.painter().rect_filled(egui::Rect::from_min_size(bar.min, egui::vec2(bar.width() * ratio, bar.height())), 1.5, color);
        }
        let mut x = rect.right();
        if !unit.is_empty() {
            self.put(ui, egui::pos2(x, bottom - 0.5), unit, 11.5, false, ink);
            x -= 40.0;
        }
        let number = if sub.is_empty() { number.to_string() } else { format!("{number} ({sub})") };
        let left = self.put(ui, egui::pos2(x, bottom), &number, 13.5, true, self.health_color(row).unwrap_or_else(|| self.value_color(row)));
        if let Some(max) = self.peak(row) {
            let left = self.put(ui, egui::pos2(left - 12.0, bottom), &format!("{max:.0}°"), 13.5, true, ink);
            arrow_up(ui.painter(), egui::pos2(left - 6.0, bottom - 8.0), 9.0, ink);
        }
        ui.painter().text(egui::pos2(indent, bottom), Align2::LEFT_BOTTOM, row.name.replace('\n', " "), self.font(12.5, false), ink);
    }

    fn health_color(&self, row: &Row) -> Option<Color32> {
        if !row.key.ends_with(":health") {
            return None;
        }
        match row.text().as_str() {
            "Attention" => return Some(rgb(self.palette().temp[4])),
            "Critique" => return Some(rgb(self.palette().temp[5])),
            _ => {}
        }
        let health: f64 = row.text().split_whitespace().next()?.parse().ok()?;
        let level = match health {
            h if h < 50.0 => 5,
            h if h < 80.0 => 4,
            _ => return None,
        };
        Some(rgb(self.palette().temp[level]))
    }

    pub fn ask_diagnostic(&mut self) {
        self.diagnose += 1;
        self.diagnostic = Some("Lecture de tous les capteurs...".into());
        self.send_plan();
    }

    /// Le rapport est prêt : presse-papiers et fichier.
    fn finish_diagnostic(&mut self, ctx: &egui::Context, snapshot: &Snapshot) {
        let Some((id, sensors)) = &snapshot.report else { return };
        if *id != self.diagnose || !self.diagnostic.as_deref().is_some_and(|d| d.ends_with("...")) {
            return;
        }
        let system = crate::win::system();
        let rows: Vec<String> = snapshot.rows.iter().map(|r| format!("{} | {} | {} : {}", r.label, r.hardware, r.name, r.text())).collect();
        let journal = crate::log::dir().and_then(|d| std::fs::read_to_string(d.join("Argotherm.session.log")).ok()).unwrap_or_default();
        let lines: Vec<&str> = journal.lines().collect();
        let text = format!(
            "=== Diagnostic Argotherm {} ===\r\nCPU : {}\r\nCarte mère : {}\r\nRAM : {:.1} Go\r\nÉtat capteurs : {}\r\nÉtat FPS : {}\r\n\r\n--- Réglages ---\r\n{}\r\n--- Valeurs affichées ---\r\n{}\r\n\r\n--- Capteurs bruts ---\r\n{sensors}\r\n--- Journal ---\r\n{}\r\n",
            argotherm_core::VERSION,
            system.cpu_name.unwrap_or_default(),
            system.board_name.unwrap_or_default(),
            system.ram_total as f64 / 1_073_741_824.0,
            snapshot.status.as_deref().unwrap_or("OK"),
            self.fps.as_ref().map_or_else(|| "désactivés".to_string(), Engine::status),
            self.state.serialize(),
            rows.join("\r\n"),
            lines[lines.len().saturating_sub(80)..].join("\r\n"),
        );
        let saved = crate::log::dir().is_some_and(|d| std::fs::write(d.join("diagnostic.txt"), &text).is_ok());
        ctx.copy_text(text);
        self.diagnostic = Some(if saved { "Copié. Colle-le avec Ctrl+V (aussi dans diagnostic.txt).".into() } else { "Copié. Colle-le avec Ctrl+V.".into() });
    }

    fn record(&mut self, snapshot: &Snapshot) {
        if snapshot.seq == self.seq {
            return;
        }
        self.seq = snapshot.seq;
        for r in &snapshot.rows {
            let Some(t) = r.temperature() else { continue };
            let max = self.maxima.entry(r.key.clone()).or_insert(t);
            *max = max.max(t);
            if r.key == "CPU" || r.key == "GPU" {
                let h = self.history.entry(r.key.clone()).or_default();
                h.push_back(t);
                while h.len() > 120 {
                    h.pop_front();
                }
            }
        }
    }

    fn overlay_config(&self) -> Config {
        let p = self.palette();
        let (color, size) = self.fps_style();
        Config {
            color,
            font: size * 1.25,
            label_mode: self.state.fps_label_mode,
            temps: self.state.overlay_temps,
            background: p.background,
            border: p.border,
            text: p.text,
            transparency: self.state.fps_transparency,
            locked: self.state.overlay_locked,
            hotkey: self.state.hotkey,
            position: self.state.fps_pos.unwrap_or((40.0, 120.0)),
        }
    }

    /// Crée, met à jour ou détruit le moteur FPS et l'overlay selon les réglages.
    fn sync_fps(&mut self) {
        let wanted = self.state.show_fps || self.state.show_fps_compact;
        if wanted && self.fps.is_none() {
            self.fps = Some(Engine::start(self.dir.clone()));
        } else if !wanted {
            self.overlay = None;
            self.fps = None;
        }
        self.save_overlay_position();
        match (&self.fps, self.state.fps_detached) {
            (Some(engine), true) => {
                let config = self.overlay_config();
                match &self.overlay {
                    Some(o) => {
                        if let Ok(mut c) = o.config.lock() {
                            *c = config;
                        }
                    }
                    None => self.overlay = Some(Overlay::start(config, engine.tracker.clone(), self.shared.clone())),
                }
            }
            _ => self.overlay = None,
        }
    }

    fn save_overlay_position(&mut self) {
        let moved = self.overlay.as_ref().and_then(|o| o.moved.lock().ok()?.take());
        if moved.is_some() {
            self.state.fps_pos = moved;
            self.persist();
        }
    }
}

impl eframe::App for App {
    fn clear_color(&self, _: &egui::Visuals) -> [f32; 4] {
        [0.0; 4]
    }

    fn on_exit(&mut self, _: Option<&eframe::glow::Context>) {
        self.save_overlay_position();
        self.overlay = None;
        self.fps = None;
        self.persist();
    }

    fn update(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        if !self.restored {
            self.restored = true;
            if self.state.pinned {
                self.apply_pin(ctx);
            }
            if self.start_hidden && cfg!(windows) {
                ctx.send_viewport_cmd(Cmd::Visible(false));
            }
        }
        if self.quit.load(Ordering::SeqCst) {
            ctx.send_viewport_cmd(Cmd::Close);
        }
        if let Some(r) = ctx.input(|i| i.viewport().outer_rect) {
            self.pos = Some(r.min);
        }
        if self.menu && ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.set_menu(false);
        }

        self.sync_fps();
        let stats = self.fps.as_ref().map(Engine::stats).unwrap_or_default();
        let fps_in_window = self.fps.is_some() && !self.state.fps_detached;
        if fps_in_window || (self.menu && self.fps.is_some()) {
            ctx.request_repaint_after(Duration::from_millis(500));
        }

        let shared = self.shared.clone();
        // Copie courte : le verrou n'est pas gardé pendant le dessin.
        let snapshot = match shared.lock() {
            Ok(s) => Snapshot { rows: s.rows.clone(), drives: s.drives.clone(), status: s.status.clone(), seq: s.seq, alert: s.alert, report: s.report.clone() },
            Err(_) => return,
        };
        self.record(&snapshot);
        self.finish_diagnostic(ctx, &snapshot);

        let p = self.palette();
        let style = self.look();
        let mut visuals = if style.light { egui::Visuals::light() } else { egui::Visuals::dark() };
        visuals.override_text_color = Some(self.ink());
        visuals.selection.bg_fill = rgb(style.accent).gamma_multiply(0.45);
        visuals.selection.stroke.color = rgb(p.text);
        visuals.widgets.inactive.bg_fill = rgb(p.bar);
        visuals.widgets.inactive.weak_bg_fill = rgb(p.bar);
        visuals.widgets.hovered.weak_bg_fill = rgb(p.hover);
        for w in [&mut visuals.widgets.inactive, &mut visuals.widgets.hovered, &mut visuals.widgets.active] {
            w.corner_radius = egui::CornerRadius::same(6);
        }
        ctx.set_visuals(visuals);
        // Texte non sélectionnable : sinon il intercepte le déplacement et le double-clic.
        ctx.all_styles_mut(|s| s.interaction.selectable_labels = false);

        let reduced = !self.menu && !self.state.expanded;
        let classic = reduced && !self.state.compact_bar;
        let percent = if classic { self.state.classic_scale } else { self.state.bar_scale };
        self.scale = if reduced { f32::from(percent) / 100.0 } else { 1.0 };
        self.shape = None;
        let margin = if reduced { egui::Margin::symmetric((8.0 * self.scale) as i8, (3.0 * self.scale) as i8) } else { egui::Margin { left: 8, right: 8, top: 4, bottom: 8 } };
        // Pulsation de 1,4 s tant que l'alerte est active et que la fenêtre est visible.
        self.hot = snapshot.alert;
        let alerting = self.hot.0 || self.hot.1;
        self.pulse = if alerting { alert_phase(self.state.alert_style, ctx.input(|i| i.time)) } else { 0.0 };
        if alerting && !crate::win::window_hidden(crate::tray::TITLE) {
            // La respiration demande plus d'images pour rester fluide.
            ctx.request_repaint_after(Duration::from_millis(if self.state.alert_style == 4 { 33 } else { 50 }));
        }
        let border = rgb(p.border);
        // La vue classique dessine elle-même son fond et son contour.
        let margin = if classic { egui::Margin::ZERO } else { margin };
        let frame = egui::Frame::new()
            .fill(if style.gradient.is_some() { Color32::TRANSPARENT } else { rgb(p.background) })
            .stroke((1.0_f32, border))
            .corner_radius(f32::from(style.window_radius))
            .inner_margin(margin);
        let frame = if classic { egui::Frame::new().fill(rgb(p.background)) } else { frame };
        let tall = 260.0 + 55.0 * f32::from(self.state.size_level - 1);
        let mut size = self.size;
        egui::CentralPanel::default().frame(frame).show(ctx, |ui| {
            if let Some(bottom) = style.gradient.filter(|_| !classic) {
                let radius = f32::from(style.window_radius);
                ui.painter().with_clip_rect(ctx.screen_rect()).add(gradient(ctx.screen_rect().shrink(0.5), radius, rgb(p.background), rgb(bottom)));
                // Le contour passe par-dessus le dégradé.
                ui.painter().with_clip_rect(ctx.screen_rect()).rect_stroke(ctx.screen_rect(), radius, (1.0_f32, border), egui::StrokeKind::Inside);
            }
            if p.mono {
                ui.style_mut().override_font_id = Some(egui::FontId::monospace(12.0));
            }
            // Le fond sert à déplacer la fenêtre ; double-clic pour réduire ou développer.
            let background = ui.interact(ctx.screen_rect(), ui.id().with("move"), egui::Sense::click_and_drag());
            if background.drag_started() {
                self.dragging = true;
                self.anchor = Default::default();
                ctx.send_viewport_cmd(Cmd::StartDrag);
            }
            if background.double_clicked() && !self.menu {
                self.set_expanded(!self.state.expanded);
            }
            if self.menu {
                size = egui::vec2(430.0, 560.0);
                self.menu_page(ui);
            } else if self.state.expanded {
                // La fenêtre suit son contenu ; le réglage « Hauteur » n'est qu'un maximum.
                let room = egui::vec2(412.0, tall);
                let content = ui
                    .allocate_ui(room, |ui| ui.vertical(|ui| self.expanded(ui, &snapshot, stats, tall - 70.0)).response.rect.height())
                    .inner;
                size = egui::vec2(430.0, (content + margin.sum().y + 2.0).ceil());
            } else {
                ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
                let spacing = ui.spacing_mut();
                spacing.interact_size.y = 16.0 * self.scale;
                spacing.button_padding = egui::vec2(3.0, 0.0);
                spacing.item_spacing = egui::vec2(8.0, 2.0) * self.scale;
                if classic {
                    size = self.classic(ui, &snapshot.rows, stats);
                } else {
                    let content = self.compact_bar(ui, &snapshot.rows, stats);
                    // Deux fois l'épaisseur du contour : pas un pixel de trop en bas ni à droite.
                    size = (content + margin.sum() + egui::Vec2::splat(2.0)).ceil();
                }
            }
        });
        if (size - self.size).abs().max_elem() > 0.5 {
            if self.state.snap && self.settle == 0 {
                self.anchor = crate::win::edges(crate::tray::TITLE);
            }
            self.size = size;
            ctx.send_viewport_cmd(Cmd::InnerSize(size));
            self.settle = 3;
        }
        // Hors Windows, pas d'opacité globale : seul l'essai de l'interface est concerné.
        crate::win::style_window(crate::tray::TITLE, opacity(self.state.transparency), self.shape.is_some());
        // Attend que la fenêtre ait sa nouvelle taille avant de la découper.
        if self.shape != self.applied_shape && self.settle <= 1 {
            crate::win::set_shape(crate::tray::TITLE, self.shape.clone());
            self.applied_shape = self.shape.clone();
        }
        if self.settle > 0 {
            self.settle -= 1;
            if self.settle == 0 {
                crate::win::keep_on_screen(crate::tray::TITLE);
                if self.state.snap {
                    crate::win::stick(crate::tray::TITLE, self.anchor);
                }
            } else {
                ctx.request_repaint();
            }
        }
        if self.dragging {
            if crate::win::mouse_down() {
                ctx.request_repaint_after(Duration::from_millis(50));
            } else {
                self.dragging = false;
                if self.state.snap {
                    crate::win::snap(crate::tray::TITLE);
                }
            }
        }
    }
}
