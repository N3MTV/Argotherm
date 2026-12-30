//! Thread capteurs : interroge le pont, construit les lignes, publie un instantané.
use argotherm_core::alarm::Alarm;
use argotherm_core::corsair::Reading;
use argotherm_core::model::Hardware;
use argotherm_core::rows::{self, Options, Row};
use argotherm_core::rules::Rules;
use std::collections::HashSet;
use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;
use std::process::{Child, ChildStdin, ChildStdout, Stdio};
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[derive(Clone)]
pub struct Plan {
    pub interval: Duration,
    /// Vue développée : sinon seuls CPU et GPU sont lus.
    pub expanded: bool,
    pub anti_lag: bool,
    /// Lire CPU/GPU même fenêtre masquée (overlay avec températures, alertes).
    pub background: bool,
    pub alerts: Option<(f64, f64)>,
    pub alert_sound: bool,
    pub pinned: bool,
    pub motherboard: bool,
    pub cooling: bool,
    pub memory: bool,
    pub storage: bool,
    /// Stockage affiché : suit la fréquence du menu, sinon 8 s.
    pub storage_visible: bool,
    pub disabled_storage: HashSet<String>,
}

#[derive(Default)]
pub struct Snapshot {
    pub rows: Vec<Row>,
    /// Tous les disques détectés, cochés ou non.
    pub drives: Vec<String>,
    pub status: Option<String>,
    /// Numéro du relevé, pour l'historique.
    pub seq: u64,
    pub alert: bool,
}

pub type Shared = Arc<Mutex<Snapshot>>;

struct Bridge {
    child: Child,
    input: ChildStdin,
    output: BufReader<ChildStdout>,
}

impl Bridge {
    fn start(dir: &std::path::Path) -> std::io::Result<Self> {
        let mut child = crate::win::with_flags(dir.join("ArgothermSensors.exe"), crate::win::BELOW_NORMAL)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()?;
        crate::win::kill_with_us(&child);
        let missing = || std::io::Error::other("flux du pont indisponible");
        let input = child.stdin.take().ok_or_else(missing)?;
        let output = BufReader::new(child.stdout.take().ok_or_else(missing)?);
        Ok(Self { child, input, output })
    }

    fn query(&mut self, request: &str) -> std::io::Result<Vec<Hardware>> {
        writeln!(self.input, "{request}")?;
        self.input.flush()?;
        let mut line = String::new();
        if self.output.read_line(&mut line)? == 0 {
            return Err(std::io::Error::other("le pont capteurs s'est arrêté"));
        }
        serde_json::from_str(line.trim_start_matches('\u{feff}')).map_err(std::io::Error::other)
    }
}

impl Drop for Bridge {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// `demo` : relevé JSON figé, pour essayer l'interface sans matériel.
pub fn spawn(dir: PathBuf, demo: Option<PathBuf>, plan: Plan, shared: Shared, repaint: impl Fn() + Send + 'static) -> Sender<Plan> {
    let (tx, rx) = mpsc::channel::<Plan>();
    std::thread::spawn(move || {
        crate::win::lower_thread_priority();
        let rules = Rules::parse(&std::fs::read_to_string(dir.join("compatibility_rules.json")).unwrap_or_default());
        let mut plan = plan;
        let mut bridge: Option<Bridge> = None;
        let mut failures = 0u32;
        let mut retry_at = Instant::now();
        let mut slow_at: Option<Instant> = None;
        let mut raised_at = Instant::now();
        let mut system_names = crate::win::system();
        let mut dump = std::env::args().any(|a| a == "--debug");
        let mut alarm = Alarm::default();
        // USB Corsair : au plus une lecture toutes les 4 s.
        let mut corsair_cache: Option<(Instant, Option<Reading>)> = None;
        let mut seq = 0;
        loop {
            let started = Instant::now();
            let hidden = crate::win::window_hidden(crate::tray::TITLE);
            let focused = crate::win::focused();
            if plan.pinned && !hidden && raised_at.elapsed() >= Duration::from_secs(10) {
                raised_at = started;
                crate::win::raise(crate::tray::TITLE);
            }
            // Rien d'affiché : aucun accès matériel.
            if hidden && !plan.background {
                match rx.recv_timeout(Duration::from_millis(500)) {
                    Ok(p) => plan = p,
                    Err(RecvTimeoutError::Disconnected) => break,
                    Err(RecvTimeoutError::Timeout) => {}
                }
                continue;
            }
            let detail = plan.expanded && !hidden;
            let slow = slow_at.is_none_or(|t| started.duration_since(t) >= Duration::from_secs(8));
            let mut families = vec!["cpu", "gpu"];
            if detail {
                if plan.motherboard || plan.cooling {
                    families.push("board");
                }
                if plan.cooling {
                    families.push("controller");
                }
                if plan.memory {
                    families.push("memory");
                }
                if plan.storage && (slow || plan.storage_visible) {
                    slow_at = Some(started);
                    families.push("storage");
                }
            }
            let mut request = families.join(",");
            for name in &plan.disabled_storage {
                request.push('\t');
                request.push_str(name);
            }

            let mut status = None;
            let hardware = if let Some(path) = &demo {
                std::fs::read_to_string(path).ok().and_then(|t| serde_json::from_str(&t).ok())
            } else {
                if bridge.is_none() && started >= retry_at {
                    bridge = Bridge::start(&dir).map_err(|e| status = Some(format!("Capteurs indisponibles : {e}"))).ok();
                }
                match bridge.as_mut().map(|b| b.query(&request)) {
                    Some(Ok(h)) => {
                        failures = 0;
                        Some(h)
                    }
                    Some(Err(e)) => {
                        crate::log::write(&format!("Pont capteurs : {e}"));
                        status = Some(format!("Capteurs indisponibles : {e}"));
                        bridge = None;
                        failures += 1;
                        retry_at = started + Duration::from_secs(u64::from(failures.min(10)));
                        None
                    }
                    None => {
                        status.get_or_insert_with(|| "Capteurs indisponibles".into());
                        if retry_at <= started {
                            retry_at = started + Duration::from_secs(5);
                        }
                        None
                    }
                }
            };

            // --debug : le premier relevé brut est conservé (rejouable avec --demo).
            if let Some(h) = hardware.as_ref().filter(|_| dump) {
                if let (Some(out), Ok(json)) = (crate::log::dir(), serde_json::to_string_pretty(h)) {
                    dump = std::fs::write(out.join("releve.json"), json).is_err();
                }
            }

            let (total, free) = crate::win::memory();
            system_names.ram_total = total;
            system_names.ram_free = free;
            if detail && plan.cooling && corsair_cache.as_ref().is_none_or(|c| c.0.elapsed() >= Duration::from_secs(4)) {
                corsair_cache = Some((started, crate::corsair_io::read(&dir)));
            }
            let corsair = corsair_cache.as_ref().filter(|_| plan.cooling).and_then(|c| c.1.as_ref());
            // En cas de panne, aucune ancienne valeur n'est conservée à l'écran.
            let hardware: Vec<Hardware> = hardware.unwrap_or_default();
            let options = Options { motherboard: plan.motherboard, cooling: plan.cooling, memory: plan.memory, storage: plan.storage, disabled_storage: &plan.disabled_storage };
            let rows = rows::build(&hardware, &rules, &system_names, corsair, &options);
            let temp = |key: &str| rows.iter().find(|r| r.key == key).and_then(|r| r.temperature());
            let limits = plan.alerts.map_or_else(Vec::new, |(cpu, gpu)| vec![(temp("CPU"), cpu), (temp("GPU"), gpu)]);
            if alarm.update(&limits) && plan.alert_sound {
                crate::win::beep();
            }
            seq += 1;
            if let Ok(mut s) = shared.lock() {
                s.seq = seq;
                s.alert = alarm.active();
                s.rows = rows;
                if !hardware.is_empty() {
                    s.drives = hardware.iter().filter(|h| h.kind == "Storage").map(|h| argotherm_core::text::collapse_spaces(&h.name)).collect();
                }
                s.status = status;
            }
            repaint();

            // Fenêtre inactive : on espace les lectures pour ne pas gêner la saisie ni le jeu.
            let mut interval = plan.interval;
            if plan.anti_lag && !focused {
                interval = (interval * 5).max(Duration::from_millis(2500));
            }
            let deadline = started + interval;
            loop {
                let left = deadline.saturating_duration_since(Instant::now());
                match rx.recv_timeout(left.clamp(Duration::from_millis(20), Duration::from_millis(200))) {
                    Ok(p) => {
                        plan = p;
                        break;
                    }
                    Err(RecvTimeoutError::Disconnected) => return,
                    Err(RecvTimeoutError::Timeout) => {}
                }
                // Retour sur Argotherm : relevé immédiat.
                if Instant::now() >= deadline || (!focused && crate::win::focused()) {
                    break;
                }
            }
        }
    });
    tx
}
