//! Lecture du CSV v1 de PresentMon et calcul FPS (MsBetweenDisplayChange).
use std::collections::VecDeque;
use std::time::{Duration, Instant};

#[derive(Default)]
pub struct Tracker {
    pid_col: Option<usize>,
    ms_col: Option<usize>,
    dropped_col: Option<usize>,
    samples: VecDeque<(Instant, f64)>,
    smoothed: Option<f64>,
    last_valid: Option<Instant>,
    pub pid: u32,
}

#[derive(Debug, Default, Clone, Copy)]
pub struct Stats {
    pub fps: Option<f64>,
    pub low1: Option<f64>,
    pub low01: Option<f64>,
}

impl Tracker {
    pub fn new(pid: u32) -> Self {
        Self { pid, ..Default::default() }
    }

    pub fn line(&mut self, line: &str, now: Instant) {
        let cols: Vec<&str> = line.trim().split(',').map(str::trim).collect();
        if cols.first().is_some_and(|c| c.eq_ignore_ascii_case("Application")) {
            let find = |name: &str| cols.iter().position(|c| c.eq_ignore_ascii_case(name));
            self.pid_col = find("ProcessID");
            self.ms_col = find("msBetweenDisplayChange");
            self.dropped_col = find("Dropped");
            return;
        }
        let (Some(p), Some(m)) = (self.pid_col, self.ms_col) else { return };
        if cols.get(p).and_then(|c| c.parse::<u32>().ok()) != Some(self.pid) {
            return;
        }
        if self.dropped_col.and_then(|d| cols.get(d)) == Some(&"1") {
            return;
        }
        let Some(ms) = cols.get(m).and_then(|c| c.parse::<f64>().ok()) else { return };
        if !(ms > 0.0 && ms <= 2000.0) {
            return;
        }
        self.samples.push_back((now, ms));
        self.trim(now);
        self.update(now);
    }

    fn trim(&mut self, now: Instant) {
        while self.samples.front().is_some_and(|s| now.duration_since(s.0) > Duration::from_secs(8)) {
            self.samples.pop_front();
        }
    }

    fn update(&mut self, now: Instant) {
        let recent: Vec<f64> = self
            .samples
            .iter()
            .filter(|s| now.duration_since(s.0) <= Duration::from_secs(1))
            .map(|s| s.1)
            .collect();
        if recent.len() < 2 {
            return;
        }
        let fps = 1000.0 / (recent.iter().sum::<f64>() / recent.len() as f64);
        if !(1.0..=2000.0).contains(&fps) {
            return;
        }
        self.smoothed = Some(self.smoothed.map_or(fps, |old| old * 0.25 + fps * 0.75));
        self.last_valid = Some(now);
    }

    pub fn stats(&mut self, now: Instant) -> Stats {
        self.trim(now);
        if self.last_valid.is_none_or(|t| now.duration_since(t) > Duration::from_secs(8)) {
            self.smoothed = None;
            return Stats::default();
        }
        let mut frames: Vec<f64> = self.samples.iter().map(|s| 1000.0 / s.1).filter(|v| (1.0..=2000.0).contains(v)).collect();
        frames.sort_by(f64::total_cmp);
        let at = |q: f64| (frames.len() >= 20).then(|| frames[((frames.len() as f64 * q) as usize).min(frames.len() - 1)]);
        Stats { fps: self.smoothed, low1: at(0.01), low01: at(0.001) }
    }
}

/// Processus qui ne sont jamais considérés comme un jeu.
pub fn ignored_process(name: &str) -> bool {
    const IGNORED: &[&str] = &[
        "argotherm", "explorer", "searchhost", "startmenuexperiencehost", "shellexperiencehost",
        "applicationframehost", "firefox", "chrome", "msedge", "opera", "brave", "powershell", "pwsh",
        "cmd", "windowsterminal", "conhost", "discord", "discordptb", "discordcanary", "spotify", "code",
        "devenv", "notepad", "taskmgr", "steamwebhelper", "files", "snippingtool", "screensketch",
        "textinputhost", "dwm",
    ];
    let n = name.to_ascii_lowercase();
    let n = n.trim_end_matches(".exe");
    IGNORED.contains(&n) || n.contains("argotherm")
}

/// « 144 FPS » ou « FPS 144 » selon le réglage.
pub fn label(mode: u8, fps: Option<f64>) -> String {
    let n = fps.map_or_else(|| "—".to_string(), |v| format!("{v:.0}"));
    if mode == 1 { format!("FPS {n}") } else { format!("{n} FPS") }
}
