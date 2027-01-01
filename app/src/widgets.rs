//! Petits composants visuels communs : interrupteur, carte, choix segmenté, courbe.
use eframe::egui::{self, Color32, CornerRadius, FontFamily, FontId, RichText, Sense};

pub fn rgb(c: u32) -> Color32 {
    Color32::from_rgb((c >> 16) as u8, (c >> 8) as u8, c as u8)
}

/// Segoe UI (la police de la version d'origine) quand Windows la fournit.
pub fn install_fonts(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    let windows = std::env::var_os("WINDIR").map(std::path::PathBuf::from).unwrap_or_default().join("Fonts");
    let load = |file: &str, fonts: &mut egui::FontDefinitions| {
        std::fs::read(windows.join(file)).ok().map(|bytes| {
            fonts.font_data.insert(file.into(), std::sync::Arc::new(egui::FontData::from_owned(bytes)));
            file.to_string()
        })
    };
    let regular = load("segoeui.ttf", &mut fonts);
    let bold = load("segoeuib.ttf", &mut fonts);
    let proportional = fonts.families.entry(FontFamily::Proportional).or_default();
    if let Some(r) = regular {
        proportional.insert(0, r);
    }
    let mut strong = proportional.clone();
    if let Some(b) = bold {
        strong.insert(0, b);
    }
    fonts.families.insert(FontFamily::Name("bold".into()), strong);
    ctx.set_fonts(fonts);
}

pub fn bold(text: impl Into<String>, size: f32) -> RichText {
    RichText::new(text).font(FontId::new(size, FontFamily::Name("bold".into())))
}

/// Ligne « libellé … interrupteur ». Renvoie vrai si la valeur a changé.
pub fn switch(ui: &mut egui::Ui, on: &mut bool, label: &str, accent: Color32) -> bool {
    let enabled = ui.is_enabled();
    let width = ui.available_width();
    let (rect, mut response) = ui.allocate_exact_size(egui::vec2(width, 26.0), Sense::click());
    if response.clicked() {
        *on = !*on;
        response.mark_changed();
    }
    let visuals = ui.visuals();
    let text = visuals.text_color().gamma_multiply(if enabled { 1.0 } else { 0.4 });
    ui.painter().text(rect.left_center(), egui::Align2::LEFT_CENTER, label, FontId::proportional(13.0), text);
    let track = egui::Rect::from_min_size(egui::pos2(rect.right() - 36.0, rect.center().y - 10.0), egui::vec2(36.0, 20.0));
    let t = ui.ctx().animate_bool(response.id, *on);
    let off = visuals.widgets.inactive.bg_fill;
    let fill = if *on { accent } else { off };
    ui.painter().rect_filled(track, CornerRadius::same(10), fill.gamma_multiply(if enabled { 1.0 } else { 0.4 }));
    let knob = egui::pos2(track.left() + 10.0 + 16.0 * t, track.center().y);
    ui.painter().circle_filled(knob, 7.0, Color32::WHITE.gamma_multiply(if enabled { 1.0 } else { 0.5 }));
    response.changed()
}

/// Boutons côte à côte, un seul actif.
pub fn choice<T: PartialEq + Copy>(ui: &mut egui::Ui, value: &mut T, options: &[(T, &str)]) {
    ui.horizontal_wrapped(|ui| {
        for (v, name) in options {
            if ui.add(egui::Button::selectable(*value == *v, *name).min_size(egui::vec2(44.0, 24.0))).clicked() {
                *value = *v;
            }
        }
    });
}

pub fn card(ui: &mut egui::Ui, fill: Color32, title: &str, add: impl FnOnce(&mut egui::Ui)) {
    egui::Frame::new().fill(fill).corner_radius(8.0).inner_margin(10.0).show(ui, |ui| {
        ui.set_width(ui.available_width());
        if !title.is_empty() {
            ui.label(bold(title, 11.0));
        }
        add(ui);
    });
    ui.add_space(4.0);
}

/// Courbe des dernières températures, échelle 30–100 °C.
pub fn sparkline(ui: &mut egui::Ui, values: impl Iterator<Item = f64>, len: usize, color: Color32) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 28.0), Sense::hover());
    let step = rect.width() / 119.0;
    let points: Vec<egui::Pos2> = values
        .enumerate()
        .map(|(i, v)| {
            let x = rect.right() - step * (len - 1 - i) as f32;
            let y = rect.bottom() - rect.height() * ((v - 30.0) / 70.0).clamp(0.0, 1.0) as f32;
            egui::pos2(x, y)
        })
        .collect();
    ui.painter().add(egui::Shape::line(points, egui::Stroke::new(1.5_f32, color)));
}

#[derive(Clone, Copy, PartialEq)]
pub enum Dir {
    Up,
    Down,
    Right,
}

#[derive(Clone, Copy)]
pub enum Glyph {
    Pin,
    Menu,
    Close,
    Triangle(Dir),
}

/// Triangle plein, dessiné pour rester net quelle que soit la police.
pub fn triangle(painter: &egui::Painter, c: egui::Pos2, size: f32, dir: Dir, color: Color32) {
    let h = size / 2.0;
    let points = match dir {
        Dir::Up => [(-h, h * 0.6), (0.0, -h * 0.6), (h, h * 0.6)],
        Dir::Down => [(-h, -h * 0.6), (h, -h * 0.6), (0.0, h * 0.6)],
        Dir::Right => [(-h * 0.6, -h), (h * 0.6, 0.0), (-h * 0.6, h)],
    };
    let points = points.map(|(x, y)| c + egui::vec2(x, y)).to_vec();
    painter.add(egui::Shape::convex_polygon(points, color, egui::Stroke::NONE));
}

/// Flèche « pic atteint », à la place du mot « max ».
pub fn arrow_up(painter: &egui::Painter, c: egui::Pos2, height: f32, color: Color32) {
    let stroke = egui::Stroke::new(1.8_f32, color);
    let (top, bottom, w) = (c - egui::vec2(0.0, height / 2.0), c + egui::vec2(0.0, height / 2.0), height * 0.32);
    painter.line_segment([top, bottom], stroke);
    painter.line_segment([top, top + egui::vec2(-w, w)], stroke);
    painter.line_segment([top, top + egui::vec2(w, w)], stroke);
}

/// Bouton à icône dessinée ; `on` le met en évidence.
pub fn glyph_button(ui: &mut egui::Ui, glyph: Glyph, size: egui::Vec2, color: Color32, on: bool, tip: &str) -> bool {
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    if on || response.hovered() {
        ui.painter().rect_filled(rect, 5.0, color.gamma_multiply(if on { 0.22 } else { 0.12 }));
    }
    let (c, r) = (rect.center(), size.y * 0.30);
    let stroke = egui::Stroke::new((size.y * 0.085).max(1.4), color);
    let painter = ui.painter();
    match glyph {
        Glyph::Menu => {
            for dy in [-r * 0.8, 0.0, r * 0.8] {
                painter.line_segment([c + egui::vec2(-r, dy), c + egui::vec2(r, dy)], stroke);
            }
        }
        Glyph::Close => {
            painter.line_segment([c + egui::vec2(-r, -r), c + egui::vec2(r, r)], stroke);
            painter.line_segment([c + egui::vec2(r, -r), c + egui::vec2(-r, r)], stroke);
        }
        Glyph::Pin => {
            painter.text(c, egui::Align2::CENTER_CENTER, "📌", FontId::proportional(size.y * 0.68), color);
        }
        Glyph::Triangle(dir) => triangle(painter, c, size.y * 0.58, dir, color),
    }
    response.on_hover_text(tip).clicked()
}

/// Contour d'un rectangle arrondi, dans le sens horaire.
fn outline(r: egui::Rect, radius: f32) -> Vec<egui::Pos2> {
    let radius = radius.min(r.width() / 2.0).min(r.height() / 2.0);
    let corners = [
        (r.left() + radius, r.top() + radius, 2.0),
        (r.right() - radius, r.top() + radius, 3.0),
        (r.right() - radius, r.bottom() - radius, 0.0),
        (r.left() + radius, r.bottom() - radius, 1.0),
    ];
    let mut points = Vec::with_capacity(36);
    for (x, y, quarter) in corners {
        for i in 0..=8 {
            let a = (quarter + i as f32 / 8.0) * std::f32::consts::FRAC_PI_2;
            points.push(egui::pos2(x + radius * a.cos(), y + radius * a.sin()));
        }
    }
    points
}

/// Fond arrondi en dégradé vertical.
pub fn gradient(r: egui::Rect, radius: f32, top: Color32, bottom: Color32) -> egui::Shape {
    let color = |y: f32| {
        let t = ((y - r.top()) / r.height().max(1.0)).clamp(0.0, 1.0);
        let mix = |a: u8, b: u8| (f32::from(a) + (f32::from(b) - f32::from(a)) * t).round() as u8;
        Color32::from_rgb(mix(top.r(), bottom.r()), mix(top.g(), bottom.g()), mix(top.b(), bottom.b()))
    };
    let points = outline(r, radius);
    let mut mesh = egui::Mesh::default();
    mesh.colored_vertex(r.center(), color(r.center().y));
    for p in &points {
        mesh.colored_vertex(*p, color(p.y));
    }
    let n = points.len() as u32;
    for i in 0..n {
        mesh.add_triangle(0, 1 + i, 1 + (i + 1) % n);
    }
    egui::Shape::mesh(mesh)
}

/// Anneau de jauge ouvert en bas (270°).
pub fn ring(painter: &egui::Painter, c: egui::Pos2, radius: f32, ratio: f32, color: Color32, track: Color32) {
    let arc = |to: f32| -> Vec<egui::Pos2> {
        let steps = (48.0 * to).ceil().max(1.0) as usize;
        (0..=steps)
            .map(|i| {
                let a = (135.0 + 270.0 * to * i as f32 / steps as f32).to_radians();
                c + radius * egui::vec2(a.cos(), a.sin())
            })
            .collect()
    };
    painter.add(egui::Shape::line(arc(1.0), egui::Stroke::new(3.0_f32, track)));
    if ratio > 0.0 {
        painter.add(egui::Shape::line(arc(ratio), egui::Stroke::new(3.0_f32, color)));
    }
}

/// Équerres lumineuses aux quatre coins.
pub fn brackets(painter: &egui::Painter, r: egui::Rect, color: Color32) {
    let s = egui::Stroke::new(1.6_f32, color);
    for (corner, dx, dy) in [(r.left_top(), 1.0, 1.0), (r.right_top(), -1.0, 1.0), (r.left_bottom(), 1.0, -1.0), (r.right_bottom(), -1.0, -1.0)] {
        painter.line_segment([corner, corner + egui::vec2(10.0 * dx, 0.0)], s);
        painter.line_segment([corner, corner + egui::vec2(0.0, 10.0 * dy)], s);
    }
}

/// Effet d'alerte autour d'une valeur, à peindre sous le texte. `pulse` va de 0 à 1.
pub fn alert_mark(style: u8, value: egui::Rect, dot: egui::Pos2, red: Color32, pulse: f32) -> Vec<egui::Shape> {
    let breath = 0.3 + 0.7 * pulse;
    let soft = |rect: egui::Rect, radius: u8, blur: u8, strength: f32| {
        egui::epaint::Shadow { offset: [0, 0], blur, spread: 1, color: red.gamma_multiply(strength * breath) }.as_shape(rect, radius).into()
    };
    match style {
        // Halo : une lueur diffuse derrière la température.
        0 => vec![soft(value.shrink2(egui::vec2(2.0, 3.0)), 8, 14, 0.85)],
        // Pastille : fond arrondi translucide.
        1 => {
            let pill = value.expand2(egui::vec2(5.0, 0.0));
            vec![
                egui::Shape::rect_filled(pill, pill.height() / 2.0, red.gamma_multiply(0.16 + 0.22 * pulse)),
                egui::Shape::rect_stroke(pill, pill.height() / 2.0, egui::Stroke::new(1.0_f32, red.gamma_multiply(0.35 + 0.35 * pulse)), egui::StrokeKind::Inside),
            ]
        }
        // Trait lumineux sous la valeur.
        2 => {
            let line = egui::Rect::from_min_max(egui::pos2(value.left(), value.bottom() - 1.5), egui::pos2(value.right(), value.bottom() + 0.5));
            vec![soft(line, 1, 8, 1.0), egui::Shape::rect_filled(line, 1.0, red.gamma_multiply(0.55 + 0.45 * pulse))]
        }
        // Point : un voyant.
        3 => vec![
            egui::Shape::circle_filled(dot, 5.5, red.gamma_multiply(0.3 * pulse)),
            egui::Shape::circle_filled(dot, 3.0, red.gamma_multiply(0.55 + 0.45 * pulse)),
        ],
        // Respiration : seul le chiffre s'anime, rien autour.
        _ => Vec::new(),
    }
}

/// Phase de l'animation d'alerte à l'instant `time`, de 0 à 1. La respiration est plus lente.
pub fn alert_phase(style: u8, time: f64) -> f32 {
    let period = if style == 4 { 2.8 } else { 1.4 };
    (0.5 - 0.5 * (time * std::f64::consts::TAU / period).cos()) as f32
}

/// Rouge qui s'éteint en partie puis revient, sans jamais devenir illisible.
pub fn breathing(red: Color32, phase: f32) -> Color32 {
    red.gamma_multiply(0.32 + 0.68 * phase)
}
