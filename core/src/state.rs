//! %APPDATA%\Argotherm\etat_interface.txt : même format "Clé=valeur" que la version C#,
//! pour que les réglages existants soient repris.
use std::collections::{BTreeSet, BTreeMap};

#[derive(Debug, Clone, PartialEq)]
pub struct UiState {
    pub expanded: bool,
    pub pinned: bool,
    pub transparency: u8,
    pub show_hidden: bool,
    pub show_max: bool,
    pub skin: usize,
    pub show_fps: bool,
    pub show_fps_compact: bool,
    pub fps_lows: bool,
    pub fps_label_mode: u8,
    pub fps_size: u8,
    pub fps_color: String,
    pub fps_detached: bool,
    pub fps_transparency: u8,
    pub fps_pos: Option<(f32, f32)>,
    pub compact_bar: bool,
    pub size_level: u8,
    pub refresh_ms: u64,
    pub minimize_to_tray: bool,
    pub motherboard: bool,
    pub cooling: bool,
    pub memory: bool,
    pub storage: bool,
    /// Ralentit les lectures quand une autre fenêtre est active.
    pub anti_lag: bool,
    /// Taille de la vue réduite, en pourcentage.
    pub bar_scale: u16,
    pub history: bool,
    pub alerts: bool,
    /// Effet sur la valeur qui chauffe : 0 halo, 1 pastille, 2 trait, 3 point, 4 respiration.
    pub alert_style: u8,
    pub check_updates: bool,
    pub alert_sound: bool,
    pub alert_cpu: u8,
    pub alert_gpu: u8,
    pub overlay_temps: bool,
    pub overlay_locked: bool,
    pub hotkey: bool,
    /// Aimante la fenêtre aux bords et aux coins de l'écran.
    /// Taille de la vue réduite classique (la barre compacte a la sienne, `bar_scale`).
    pub classic_scale: u16,
    pub snap: bool,
    /// Ordre des catégories de la vue développée.
    pub order: Vec<String>,
    /// CPU et GPU restent lus : seul leur affichage développé se masque.
    pub show_cpu: bool,
    pub show_gpu: bool,
    /// Noms en clair des disques désactivés.
    pub disabled_storage: BTreeSet<String>,
    /// Clés inconnues conservées telles quelles.
    other: BTreeMap<String, String>,
}

pub const CATEGORIES: [&str; 6] = ["CPU", "GPU", "CM", "REFR", "RAM", "STORAGE"];

/// Ordre enregistré, complété par les catégories absentes et débarrassé des doublons.
fn parse_order(text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for name in text.split(',').map(str::trim).chain(CATEGORIES) {
        if CATEGORIES.contains(&name) && !out.iter().any(|o| o == name) {
            out.push(name.to_string());
        }
    }
    out
}

pub const REFRESH_CHOICES: [u64; 5] = [500, 1000, 2000, 5000, 10000];

impl Default for UiState {
    fn default() -> Self {
        Self {
            expanded: false, pinned: false, transparency: 0, show_hidden: false, show_max: false,
            skin: 0, show_fps: false, show_fps_compact: false, fps_lows: false, fps_label_mode: 0,
            fps_size: 1, fps_color: "Blanc".into(), fps_detached: false, fps_transparency: 0,
            fps_pos: None, compact_bar: false, size_level: 8, refresh_ms: 500, minimize_to_tray: false,
            motherboard: true, cooling: true, memory: true, storage: true,
            anti_lag: true, bar_scale: 85, classic_scale: 110, history: false, alerts: true, check_updates: true, alert_style: 4, alert_sound: false, alert_cpu: 81, alert_gpu: 80,
            overlay_temps: false, overlay_locked: false, hotkey: false,
            snap: false, order: parse_order(""), show_cpu: true, show_gpu: true,
            disabled_storage: BTreeSet::new(), other: BTreeMap::new(),
        }
    }
}

const B64: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

pub fn b64_encode(data: &[u8]) -> String {
    let mut out = String::new();
    for chunk in data.chunks(3) {
        let n = chunk.iter().enumerate().fold(0u32, |a, (i, b)| a | (u32::from(*b) << (16 - 8 * i)));
        for i in 0..4 {
            out.push(if i <= chunk.len() { B64[(n >> (18 - 6 * i)) as usize & 63] as char } else { '=' });
        }
    }
    out
}

pub fn b64_decode(text: &str) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    let (mut n, mut bits) = (0u32, 0);
    for c in text.trim().trim_end_matches('=').bytes() {
        n = (n << 6) | B64.iter().position(|b| *b == c)? as u32;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((n >> bits) as u8);
        }
    }
    Some(out)
}

impl UiState {
    /// Rang d'affichage d'un groupe ("CPU", "STORAGE:…").
    pub fn rank(&self, group: &str) -> usize {
        let category = group.split(':').next().unwrap_or(group);
        self.order.iter().position(|c| c == category).unwrap_or(self.order.len())
    }

    pub fn shows(&self, category: &str) -> bool {
        match category {
            "CPU" => self.show_cpu,
            "GPU" => self.show_gpu,
            "CM" => self.motherboard,
            "REFR" => self.cooling,
            "RAM" => self.memory,
            _ => self.storage,
        }
    }

    pub fn set_shown(&mut self, category: &str, on: bool) {
        match category {
            "CPU" => self.show_cpu = on,
            "GPU" => self.show_gpu = on,
            "CM" => self.motherboard = on,
            "REFR" => self.cooling = on,
            "RAM" => self.memory = on,
            _ => self.storage = on,
        }
    }

    pub fn parse(text: &str) -> Self {
        let mut s = Self::default();
        for line in text.trim_start_matches('\u{feff}').lines() {
            let Some((k, v)) = line.split_once('=') else { continue };
            let b = v.eq_ignore_ascii_case("true");
            let n = v.parse::<i64>().ok();
            let level = |max: i64, old: u8| n.map_or(old, |n| n.clamp(0, max) as u8);
            match k {
                "Expanded" => s.expanded = b,
                "Pinned" => s.pinned = b,
                "TransparencyLevel" => s.transparency = level(10, s.transparency),
                "ShowHiddenRows" => s.show_hidden = b,
                "ShowMaxValues" => s.show_max = b,
                "UiSkin" => s.skin = n.map_or(s.skin, |n| n.clamp(0, crate::theme::PALETTES.len() as i64 - 1) as usize),
                "ShowFps" => s.show_fps = b,
                "ShowFpsCompact" => s.show_fps_compact = b,
                "ShowFpsPercentLows" => s.fps_lows = b,
                "FpsLabelMode" => s.fps_label_mode = u8::from(n == Some(1)),
                "FpsSizeLevel" => s.fps_size = level(2, s.fps_size),
                "FpsColorName" => s.fps_color = v.to_string(),
                "FpsDetached" => s.fps_detached = b,
                "FpsTransparencyLevel" => s.fps_transparency = level(10, s.fps_transparency),
                "FpsOverlayX" | "FpsOverlayY" => {
                    if let Some(f) = v.parse::<f32>().ok().filter(|f| f.is_finite()) {
                        let mut p = s.fps_pos.unwrap_or((40.0, 40.0));
                        if k.ends_with('X') { p.0 = f } else { p.1 = f }
                        s.fps_pos = Some(p);
                    }
                }
                "ReducedStyle" => s.compact_bar = v.eq_ignore_ascii_case("BarreCompacte"),
                "SizeLevel" => s.size_level = n.map_or(s.size_level, |n| n.clamp(1, 10) as u8),
                "SensorRefreshRateMs" => {
                    s.refresh_ms = n.and_then(|n| u64::try_from(n).ok()).filter(|n| REFRESH_CHOICES.contains(n)).unwrap_or(500)
                }
                "MinimizeToTrayOnClose" => s.minimize_to_tray = b,
                "MonitorMotherboard" => s.motherboard = !v.eq_ignore_ascii_case("false"),
                "MonitorCooling" => s.cooling = !v.eq_ignore_ascii_case("false"),
                "MonitorMemory" => s.memory = !v.eq_ignore_ascii_case("false"),
                "MonitorStorage" => s.storage = !v.eq_ignore_ascii_case("false"),
                "AntiLag" => s.anti_lag = !v.eq_ignore_ascii_case("false"),
                "ShowHistory" => s.history = b,
                "ReducedScale" => s.bar_scale = n.map_or(s.bar_scale, |n| n.clamp(70, 160) as u16),
                "AlertPulse" => s.alerts = b,
                "AlertEffect" => s.alert_style = n.map_or(s.alert_style, |n| n.clamp(0, 4) as u8),
                // Avant la 1.22 : 0 (Halo) était écrit d'office, il laisse place à la respiration.
                "AlertStyle" => s.alert_style = n.filter(|n| *n != 0).map_or(s.alert_style, |n| n.clamp(0, 4) as u8),
                "AlertSound" => s.alert_sound = b,
                "CheckUpdates" => s.check_updates = !v.eq_ignore_ascii_case("false"),
                "TempAlertCpu" => s.alert_cpu = n.map_or(s.alert_cpu, |n| n.clamp(50, 105) as u8),
                "TempAlertGpu" => s.alert_gpu = n.map_or(s.alert_gpu, |n| n.clamp(50, 105) as u8),
                "FpsOverlayTemps" => s.overlay_temps = b,
                "FpsOverlayLocked" => s.overlay_locked = b,
                "FpsOverlayHotkey" => s.hotkey = b,
                "ClassicScale" => s.classic_scale = n.map_or(s.classic_scale, |n| n.clamp(70, 160) as u16),
                "SnapToEdges" => s.snap = b,
                "CategoryOrder" => s.order = parse_order(v),
                "ShowCpu" => s.show_cpu = !v.eq_ignore_ascii_case("false"),
                "ShowGpu" => s.show_gpu = !v.eq_ignore_ascii_case("false"),
                "DisabledStorage" => {
                    if let Some(name) = b64_decode(v).and_then(|d| String::from_utf8(d).ok()) {
                        s.disabled_storage.insert(crate::text::collapse_spaces(&name));
                    }
                }
                _ => {
                    s.other.insert(k.to_string(), v.to_string());
                }
            }
        }
        // Réglages d'avant la 1.19 : le son n'est repris que si l'alerte était activée, et les
        // anciens seuils par défaut laissent place au début du rouge.
        if !text.contains("AlertPulse=") {
            let has = |line: &str| text.lines().any(|l| l.trim().eq_ignore_ascii_case(line));
            s.alert_sound = has("TempAlerts=True") && !has("TempAlertSound=False");
            if (s.alert_cpu, s.alert_gpu) == (85, 83) {
                (s.alert_cpu, s.alert_gpu) = (81, 80);
            }
        }
        s
    }

    pub fn serialize(&self) -> String {
        let b = |v: bool| if v { "True" } else { "False" };
        let (x, y) = self.fps_pos.map_or(("NaN".into(), "NaN".into()), |p| (p.0.to_string(), p.1.to_string()));
        let mut lines = vec![
            format!("Expanded={}", b(self.expanded)),
            format!("Pinned={}", b(self.pinned)),
            format!("TransparencyLevel={}", self.transparency),
            format!("ShowHiddenRows={}", b(self.show_hidden)),
            format!("ShowMaxValues={}", b(self.show_max)),
            format!("UiSkin={}", self.skin),
            format!("ShowFps={}", b(self.show_fps)),
            format!("ShowFpsCompact={}", b(self.show_fps_compact)),
            format!("ShowFpsPercentLows={}", b(self.fps_lows)),
            format!("FpsLabelMode={}", self.fps_label_mode),
            format!("FpsSizeLevel={}", self.fps_size),
            format!("FpsColorName={}", self.fps_color),
            format!("FpsDetached={}", b(self.fps_detached)),
            format!("FpsTransparencyLevel={}", self.fps_transparency),
            format!("FpsOverlayX={x}"),
            format!("FpsOverlayY={y}"),
            format!("ReducedStyle={}", if self.compact_bar { "BarreCompacte" } else { "Classique" }),
            format!("SizeLevel={}", self.size_level),
            format!("SensorRefreshRateMs={}", self.refresh_ms),
            format!("MinimizeToTrayOnClose={}", b(self.minimize_to_tray)),
            format!("MonitorMotherboard={}", b(self.motherboard)),
            format!("MonitorCooling={}", b(self.cooling)),
            format!("MonitorMemory={}", b(self.memory)),
            format!("MonitorStorage={}", b(self.storage)),
            format!("AntiLag={}", b(self.anti_lag)),
            format!("ShowHistory={}", b(self.history)),
            format!("ReducedScale={}", self.bar_scale),
            format!("AlertPulse={}", b(self.alerts)),
            format!("AlertEffect={}", self.alert_style),
            format!("AlertSound={}", b(self.alert_sound)),
            format!("CheckUpdates={}", b(self.check_updates)),
            format!("TempAlertCpu={}", self.alert_cpu),
            format!("TempAlertGpu={}", self.alert_gpu),
            format!("FpsOverlayTemps={}", b(self.overlay_temps)),
            format!("FpsOverlayLocked={}", b(self.overlay_locked)),
            format!("FpsOverlayHotkey={}", b(self.hotkey)),
            format!("ClassicScale={}", self.classic_scale),
            format!("SnapToEdges={}", b(self.snap)),
            format!("CategoryOrder={}", self.order.join(",")),
            format!("ShowCpu={}", b(self.show_cpu)),
            format!("ShowGpu={}", b(self.show_gpu)),
        ];
        lines.extend(self.disabled_storage.iter().map(|n| format!("DisabledStorage={}", b64_encode(n.as_bytes()))));
        lines.extend(self.other.iter().map(|(k, v)| format!("{k}={v}")));
        lines.join("\r\n") + "\r\n"
    }
}

#[cfg(test)]
mod alert_effect_tests {
    use super::UiState;

    #[test]
    fn respiration_is_the_default_and_a_chosen_effect_is_kept() {
        assert_eq!(UiState::parse("").alert_style, 4);
        assert_eq!(UiState::parse("AlertStyle=0").alert_style, 4);
        assert_eq!(UiState::parse("AlertStyle=2").alert_style, 2);
        let mut halo = UiState::default();
        halo.alert_style = 0;
        assert_eq!(UiState::parse(&halo.serialize()).alert_style, 0);
    }
}
