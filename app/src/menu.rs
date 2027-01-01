//! Page des réglages : onglets, retour aux valeurs toujours visible (bouton et Échap).
use crate::ui::{App, FPS_COLORS};
use crate::update::Status;
use crate::widgets::{alert_mark, alert_phase, breathing, bold, card, choice, glyph_button, rgb, switch, Dir, Glyph};
use argotherm_core::state::{UiState, REFRESH_CHOICES};
use argotherm_core::theme::{look, FIRST_DESIGN, PALETTES, SKIN_NAMES};
use eframe::egui::{self, ViewportCommand as Cmd};

const TABS: [&str; 5] = ["Général", "Affichage", "FPS", "Capteurs", "Aide"];

impl App {
    pub fn menu_page(&mut self, ui: &mut egui::Ui) {
        let p = self.palette();
        ui.horizontal(|ui| {
            if ui.add(egui::Button::new(bold("⏴  Valeurs", 13.0)).min_size(egui::vec2(96.0, 28.0))).on_hover_text("Échap").clicked() {
                self.set_menu(false);
            }
            ui.label(bold("Réglages", 15.0));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| self.close_button(ui));
        });
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            for (i, name) in TABS.iter().enumerate() {
                if ui.add(egui::Button::selectable(self.tab == i, *name).min_size(egui::vec2(74.0, 26.0))).clicked() {
                    self.tab = i;
                }
            }
        });
        ui.add_space(4.0);

        let before = self.state.clone();
        let tab = self.tab;
        egui::ScrollArea::vertical().id_salt(tab).auto_shrink([false, false]).show(ui, |ui| match tab {
            0 => self.general(ui, rgb(look(self.state.skin).accent), rgb(p.card)),
            1 => self.display(ui, rgb(look(self.state.skin).accent), rgb(p.card)),
            2 => self.fps_tab(ui, rgb(look(self.state.skin).accent), rgb(p.card)),
            3 => self.sensor_tab(ui, rgb(look(self.state.skin).accent), rgb(p.card)),
            _ => self.help(ui, rgb(p.card)),
        });
        if self.state != before {
            if self.state.pinned != before.pinned {
                self.apply_pin(ui.ctx());
            }
            self.changed();
        }
    }

    fn general(&mut self, ui: &mut egui::Ui, accent: egui::Color32, fill: egui::Color32) {
        card(ui, fill, "FENÊTRE", |ui| {
            if switch(ui, &mut self.autostart, "Lancer avec Windows", accent) && !crate::autostart::set(self.autostart) {
                self.autostart = !self.autostart;
                crate::log::write("Démarrage auto : schtasks a échoué");
            }
            switch(ui, &mut self.state.minimize_to_tray, "× range dans la zone de notification", accent);
            switch(ui, &mut self.state.pinned, "Toujours devant les autres fenêtres", accent);
        });
        if matches!(self.updater.status(), Status::Available(_) | Status::Downloading) {
            card(ui, fill, "NOUVELLE VERSION", |ui| self.updates(ui));
        }
        card(ui, fill, "PERFORMANCES", |ui| {
            switch(ui, &mut self.state.anti_lag, "Anti-lag clavier et jeu", accent);
            ui.label(egui::RichText::new("Espace les lectures quand une autre fenêtre est active.").size(11.0));
        });
        card(ui, fill, "ALERTES DE TEMPÉRATURE", |ui| {
            let s = &mut self.state;
            switch(ui, &mut s.alerts, "Signaler la valeur qui chauffe", accent);
            ui.add_enabled_ui(s.alerts, |ui| {
                ui.label(egui::RichText::new("Effet").size(11.0));
                choice(ui, &mut s.alert_style, &[(0, "Halo"), (1, "Pastille"), (2, "Trait"), (3, "Point"), (4, "Respiration")]);
                alert_sample(ui, s.alert_style);
                switch(ui, &mut s.alert_sound, "Son d'avertissement", accent);
                ui.add(egui::Slider::new(&mut s.alert_cpu, 50..=105).suffix(" °C").text("CPU"));
                ui.add(egui::Slider::new(&mut s.alert_gpu, 50..=105).suffix(" °C").text("GPU"));
            });
        });
    }

    fn updates(&mut self, ui: &mut egui::Ui) {
        let status = self.updater.status();
        let wide = |text: String| egui::Button::new(text).min_size(egui::vec2(220.0, 28.0));
        match &status {
            Status::Idle => {}
            Status::Checking => {
                ui.label("Recherche en cours…");
            }
            Status::UpToDate => {
                ui.label("Argotherm est à jour.");
            }
            Status::Downloading => {
                ui.label("Téléchargement… Argotherm redémarrera tout seul.");
            }
            Status::Failed(error) => {
                ui.label(egui::RichText::new(format!("Échec : {error}")).size(11.0));
            }
            Status::Available(release) => {
                let text = if release.installer.is_some() { "Télécharger et installer" } else { "Ouvrir la page de téléchargement" };
                ui.label(bold(&format!("Version {} disponible", release.version), 13.0));
                if ui.add(wide(text.to_string())).clicked() {
                    self.updater.install(release.clone());
                }
            }
        }
        let accent = rgb(look(self.state.skin).accent);
        switch(ui, &mut self.state.check_updates, "Vérifier au démarrage", accent);
        if ui.add(wide("Vérifier maintenant".to_string())).clicked() {
            self.updater.check(false);
        }
    }

    fn display(&mut self, ui: &mut egui::Ui, accent: egui::Color32, fill: egui::Color32) {
        card(ui, fill, "VUE RÉDUITE", |ui| {
            choice(ui, &mut self.state.compact_bar, &[(false, "Classique"), (true, "Barre compacte")]);
            let scale = if self.state.compact_bar { &mut self.state.bar_scale } else { &mut self.state.classic_scale };
            ui.add(egui::Slider::new(scale, 70..=160).step_by(5.0).suffix(" %").text("Taille"));
            switch(ui, &mut self.state.snap, "Aimanter la fenêtre aux bords et coins", accent);
        });
        card(ui, fill, "CATÉGORIES (VUE DÉVELOPPÉE)", |ui| self.categories(ui, accent));
        card(ui, fill, "VUE DÉVELOPPÉE", |ui| {
            ui.add(egui::Slider::new(&mut self.state.size_level, 1..=10).text("Hauteur maximale"));
            switch(ui, &mut self.state.history, "Courbes d'historique CPU / GPU", accent);
            switch(ui, &mut self.state.show_max, "Afficher les pics", accent);
            if self.state.show_max && ui.button("Remettre les pics à zéro").clicked() {
                self.maxima.clear();
            }
            switch(ui, &mut self.state.show_hidden, "Afficher les lignes masquées", accent);
        });
        card(ui, fill, "APPARENCE", |ui| {
            ui.add(egui::Slider::new(&mut self.state.transparency, 0..=10).text("Transparence"));
            ui.label(bold("Designs", 12.0));
            self.skins(ui, FIRST_DESIGN..SKIN_NAMES.len(), accent);
            ui.label(bold("Couleurs classiques", 12.0));
            self.skins(ui, 0..FIRST_DESIGN, accent);
        });
    }

    fn skins(&mut self, ui: &mut egui::Ui, range: std::ops::Range<usize>, accent: egui::Color32) {
        ui.horizontal_wrapped(|ui| {
            for i in range {
                let (palette, style) = (&PALETTES[i], look(i));
                let selected = self.state.skin == i;
                let border = if selected { accent } else { rgb(style.card_border.unwrap_or(palette.border)) };
                let button = egui::Button::new(egui::RichText::new(SKIN_NAMES[i]).color(rgb(palette.text)))
                    .fill(rgb(palette.background))
                    .stroke((if selected { 2.0 } else { 1.0 }, border))
                    .corner_radius(f32::from(style.card_radius))
                    .min_size(egui::vec2(92.0, 28.0));
                if ui.add(button).clicked() {
                    self.state.skin = i;
                }
            }
        });
    }

    /// Choix et ordre des catégories de la vue développée.
    fn categories(&mut self, ui: &mut egui::Ui, accent: egui::Color32) {
        let color = ui.visuals().text_color();
        let mut moved = None;
        let count = self.state.order.len();
        for (i, category) in self.state.order.clone().iter().enumerate() {
            ui.horizontal(|ui| {
                for (dir, to, tip, possible) in [(Dir::Up, i.wrapping_sub(1), "Monter", i > 0), (Dir::Down, i + 1, "Descendre", i + 1 < count)] {
                    ui.add_enabled_ui(possible, |ui| {
                        if glyph_button(ui, Glyph::Triangle(dir), egui::vec2(24.0, 24.0), color, false, tip) && possible {
                            moved = Some((i, to));
                        }
                    });
                }
                let name = match category.as_str() {
                    "CPU" => "Processeur",
                    "GPU" => "Carte graphique",
                    "CM" => "Carte mère",
                    "REFR" => "Refroidissement",
                    "RAM" => "Mémoire RAM",
                    _ => "Stockage",
                };
                let mut on = self.state.shows(category);
                if switch(ui, &mut on, name, accent) {
                    self.state.set_shown(category, on);
                }
            });
        }
        if let Some((from, to)) = moved {
            self.state.order.swap(from, to);
        }
    }

    fn fps_tab(&mut self, ui: &mut egui::Ui, accent: egui::Color32, fill: egui::Color32) {
        if let Some(engine) = &self.fps {
            card(ui, fill, "ÉTAT", |ui| {
                ui.label(engine.status());
            });
        }
        card(ui, fill, "OÙ L'AFFICHER", |ui| {
            let s = &mut self.state;
            switch(ui, &mut s.show_fps, "Vue développée", accent);
            switch(ui, &mut s.show_fps_compact, "Vue réduite", accent);
            ui.add_enabled_ui(s.show_fps || s.show_fps_compact, |ui| {
                switch(ui, &mut s.fps_detached, "Détaché, par-dessus le jeu", accent);
            });
            switch(ui, &mut s.fps_lows, "1% et 0,1% low (vue développée)", accent);
        });
        card(ui, fill, "OVERLAY DÉTACHÉ", |ui| {
            let s = &mut self.state;
            ui.add_enabled_ui(s.fps_detached && (s.show_fps || s.show_fps_compact), |ui| {
                ui.add(egui::Slider::new(&mut s.fps_transparency, 0..=10).text("Transparence du fond"));
                switch(ui, &mut s.overlay_temps, "Ajouter les températures CPU / GPU", accent);
                switch(ui, &mut s.overlay_locked, "Verrouiller (les clics traversent)", accent);
                switch(ui, &mut s.hotkey, "Ctrl+Alt+F : masquer / afficher", accent);
                ui.label(egui::RichText::new("Verrouillé ou à 10 : maintenir Alt pour le déplacer.").size(11.0));
            });
        });
        card(ui, fill, "TEXTE", |ui| {
            let s = &mut self.state;
            choice(ui, &mut s.fps_label_mode, &[(0, "144 FPS"), (1, "FPS 144")]);
            choice(ui, &mut s.fps_size, &[(0, "Petite"), (1, "Moyenne"), (2, "Grande")]);
            ui.horizontal(|ui| {
                for (name, color) in FPS_COLORS {
                    let selected = s.fps_color == name;
                    let (rect, response) = ui.allocate_exact_size(egui::vec2(28.0, 28.0), egui::Sense::click());
                    ui.painter().circle_filled(rect.center(), 9.0, rgb(color));
                    if selected {
                        ui.painter().circle_stroke(rect.center(), 12.0, (2.0, accent));
                    }
                    if response.on_hover_text(name).clicked() {
                        s.fps_color = name.to_string();
                    }
                }
            });
        });
    }

    fn sensor_tab(&mut self, ui: &mut egui::Ui, accent: egui::Color32, fill: egui::Color32) {
        let drives = self.shared.lock().map(|s| s.drives.clone()).unwrap_or_default();
        card(ui, fill, "DISQUES SURVEILLÉS", |ui| {
            let s = &mut self.state;
            ui.label(egui::RichText::new("Les catégories se règlent dans l'onglet Affichage.").size(11.0));
            if drives.is_empty() {
                ui.label(egui::RichText::new("Aucun disque détecté").size(11.0));
            }
            ui.add_enabled_ui(s.storage, |ui| {
                ui.indent("disques", |ui| {
                    for name in &drives {
                        let mut on = !s.disabled_storage.iter().any(|d| d.eq_ignore_ascii_case(name));
                        if switch(ui, &mut on, name, accent) {
                            s.disabled_storage.retain(|d| !d.eq_ignore_ascii_case(name));
                            if !on {
                                s.disabled_storage.insert(name.clone());
                            }
                        }
                    }
                });
            });
        });
        card(ui, fill, "RAFRAÎCHISSEMENT", |ui| {
            let labels = ["0,5 s", "1 s", "2 s", "5 s", "10 s"];
            let options: Vec<(u64, &str)> = REFRESH_CHOICES.into_iter().zip(labels).collect();
            choice(ui, &mut self.state.refresh_ms, &options);
        });
    }

    fn help(&mut self, ui: &mut egui::Ui, fill: egui::Color32) {
        card(ui, fill, "MISES À JOUR", |ui| self.updates(ui));
        card(ui, fill, "OUTILS", |ui| {
            let wide = |text: &str| egui::Button::new(text).min_size(egui::vec2(220.0, 28.0));
            if ui.add(wide("Actualiser les capteurs")).clicked() {
                self.send_plan();
            }
            if ui.add(wide("Copier le diagnostic")).clicked() {
                self.ask_diagnostic();
            }
            if let Some(state) = &self.diagnostic {
                ui.label(egui::RichText::new(state).size(11.0));
            }
            if ui.add(wide("Copier les valeurs")).clicked() {
                let lines: Vec<String> = self
                    .shared
                    .lock()
                    .map(|s| {
                        s.rows.iter().filter(|r| !r.unavailable()).map(|r| format!("{} | {} : {}", r.label, r.name.replace('\n', "/"), r.text().replace('\n', " / "))).collect()
                    })
                    .unwrap_or_default();
                ui.ctx().copy_text(format!("Argotherm V{}\r\n{}", argotherm_core::VERSION, lines.join("\r\n")));
            }
            if ui.add(wide("Ouvrir le dossier des journaux")).clicked() {
                if let Some(dir) = crate::log::dir() {
                    let _ = crate::win::hidden("explorer.exe").arg(dir).spawn();
                }
            }
            // Deux clics, pour ne pas tout perdre par erreur.
            let text = if self.confirm_reset { "Cliquer encore pour confirmer" } else { "Réinitialiser les réglages" };
            if ui.add(wide(text)).clicked() {
                if std::mem::replace(&mut self.confirm_reset, false) {
                    self.state = UiState::default();
                    self.open_groups.clear();
                    self.maxima.clear();
                    ui.ctx().send_viewport_cmd(Cmd::OuterPosition(egui::pos2(40.0, 40.0)));
                    self.apply_pin(ui.ctx());
                } else {
                    self.confirm_reset = true;
                }
            }
        });
        card(ui, fill, "RACCOURCIS", |ui| {
            ui.label("Glisser le fond : déplacer la fenêtre");
            ui.label("Double-clic sur le fond : réduire / développer");
            ui.label("Clic droit sur une carte : pics à zéro, copier");
            ui.label("Échap : revenir aux valeurs");
        });
        ui.label(format!("Argotherm V{}", argotherm_core::VERSION));
    }
}

/// Aperçu animé de l'effet choisi, sans attendre une surchauffe.
fn alert_sample(ui: &mut egui::Ui, style: u8) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(130.0, 30.0), egui::Sense::hover());
    let pulse = alert_phase(style, ui.input(|i| i.time));
    let red = egui::Color32::from_rgb(0xf0, 0x46, 0x5a);
    let ink = ui.visuals().text_color();
    let label = ui.painter().layout_no_wrap("CPU".into(), egui::FontId::proportional(16.0), ink);
    let value = ui.painter().layout_no_wrap("88°C".into(), egui::FontId::proportional(16.0), match style { 0 => ink, 4 => breathing(red, pulse), _ => red });
    let left = egui::pos2(rect.left() + 8.0, rect.center().y - label.size().y / 2.0);
    let second = left + egui::vec2(label.size().x + 12.0, 0.0);
    let at = egui::Rect::from_min_size(second, value.size());
    ui.painter().extend(alert_mark(style, at, egui::pos2(second.x - 6.0, at.center().y), red, pulse));
    ui.painter().galley(left, label, ink);
    ui.painter().galley(second, value, ink);
    ui.ctx().request_repaint_after(std::time::Duration::from_millis(33));
}
