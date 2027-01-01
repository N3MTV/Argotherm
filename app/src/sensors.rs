//! Thread capteurs : interroge le pont, construit les lignes, publie un instantané.
use argotherm_core::alarm::Alarm;
use argotherm_core::corsair::Reading;
use argotherm_core::fallback;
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
    /// Augmente à chaque demande de diagnostic : lecture complète puis rapport.
    pub diagnose: u32,
}

#[derive(Default)]
pub struct Snapshot {
    pub rows: Vec<Row>,
    /// Tous les disques détectés, cochés ou non.
    pub drives: Vec<String>,
    pub status: Option<String>,
    /// Numéro du relevé, pour l'historique.
    pub seq: u64,
    /// (processeur, carte graphique) au-dessus de leur seuil.
    pub alert: (bool, bool),
    /// (numéro de la demande, capteurs bruts)
    pub report: Option<(u32, String)>,
}

pub type Shared = Arc<Mutex<Snapshot>>;

/// Santé des disques selon Windows. Lent (PowerShell) : hors du thread capteurs.
fn windows_health() -> fallback::Health {
    let output = crate::win::with_flags("powershell.exe", crate::win::IDLE)
        .args(["-NoProfile", "-NonInteractive", "-Command", fallback::HEALTH_SCRIPT])
        .stdin(Stdio::null())
        .output();
    match output {
        Ok(o) => fallback::parse_health(&String::from_utf8_lossy(&o.stdout)),
        Err(e) => {
            crate::log::write(&format!("Santé Windows des disques : {e}"));
            Vec::new()
        }
    }
}

fn describe(hardware: &[Hardware], health: &fallback::Health, acpi: Option<f64>) -> String {
    let mut out = String::new();
    for h in hardware {
        out += &format!("[{}] {} ({})\r\n", h.kind, h.name, h.id);
        for s in &h.sensors {
            let value = s.value.map_or_else(|| "—".to_string(), |v| format!("{v:.2}"));
            out += &format!("    {} | {} = {value}\r\n", s.kind, s.name);
        }
    }
    out += &format!("Santé Windows : {health:?}\r\nZone ACPI : {acpi:?}\r\n");
    out
}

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
        let mut alarms = (Alarm::default(), Alarm::default());
        // USB Corsair : au plus une lecture toutes les 4 s.
        let mut corsair_last: Option<(Instant, Reading)> = None;
        let mut corsair_tried: Option<Instant> = None;
        let mut seq = 0;
        let mut zones: Option<Option<crate::win::ThermalZones>> = None;
        let mut health = fallback::Health::new();
        let mut health_job: Option<mpsc::Receiver<fallback::Health>> = None;
        let mut health_at: Option<Instant> = None;
        let mut diagnosed = 0;
        loop {
            let started = Instant::now();
            let hidden = crate::win::window_hidden(crate::tray::TITLE);
            let focused = crate::win::focused();
            if plan.pinned && !hidden && raised_at.elapsed() >= Duration::from_secs(10) {
                raised_at = started;
                crate::win::raise(crate::tray::TITLE);
            }
            // Rien d'affiché : aucun accès matériel.
            let diagnose = plan.diagnose != diagnosed;
            if hidden && !plan.background && !diagnose {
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
            if diagnose {
                slow_at = Some(started);
                families.extend(["board", "controller", "memory", "storage"]);
            } else if detail {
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
            if detail && plan.cooling && corsair_tried.is_none_or(|t| t.elapsed() >= Duration::from_secs(4)) {
                // Une lecture USB ratée (iCUE, périphérique occupé) ne doit pas faire basculer
                // la ligne sur le ventilateur par défaut : on garde la dernière réussie 10 min.
                let fresh = crate::corsair_io::read(&dir).filter(|r| r.liquid.is_some() || r.pump.is_some());
                match fresh {
                    Some(mut reading) => {
                        if let Some((_, previous)) = &corsair_last {
                            reading.liquid = reading.liquid.or(previous.liquid);
                            reading.pump = reading.pump.or(previous.pump);
                        }
                        corsair_last = Some((started, reading));
                    }
                    None => {
                        corsair_last = corsair_last.filter(|c| c.0.elapsed() < Duration::from_secs(600));
                    }
                }
                corsair_tried = Some(started);
            }
            let corsair = corsair_last.as_ref().filter(|_| plan.cooling).map(|c| &c.1);
            // En cas de panne, aucune ancienne valeur n'est conservée à l'écran.
            let hardware: Vec<Hardware> = hardware.unwrap_or_default();
            let options = Options { motherboard: plan.motherboard, cooling: plan.cooling, memory: plan.memory, storage: plan.storage, disabled_storage: &plan.disabled_storage };
            let mut rows = rows::build(&hardware, &rules, &system_names, corsair, &options);

            // Secours : zone ACPI si une température principale manque.
            let mut acpi = None;
            if fallback::needs_temperature(&rows) || diagnose {
                acpi = zones.get_or_insert_with(crate::win::ThermalZones::open).as_ref().and_then(|z| z.read());
                if let Some(t) = acpi {
                    fallback::apply_temperature(&mut rows, t);
                }
            }
            // Secours : santé Windows si un disque n'en donne pas, au plus toutes les 30 min.
            if let Some(Ok(h)) = health_job.as_ref().map(|j| j.try_recv()) {
                health = h;
                health_job = None;
            }
            let missing = rows.iter().any(|r| r.key.ends_with(":health") && r.unavailable());
            if (missing || diagnose) && health_job.is_none() && health_at.is_none_or(|t| t.elapsed() >= Duration::from_secs(1800)) {
                health_at = Some(started);
                let (send, receive) = mpsc::channel();
                std::thread::spawn(move || send.send(windows_health()));
                health_job = Some(receive);
            }
            // Pour le diagnostic, on attend la réponse (10 s au plus).
            if diagnose {
                if let Some(Ok(h)) = health_job.as_ref().map(|j| j.recv_timeout(Duration::from_secs(10))) {
                    health = h;
                    health_job = None;
                }
            }
            fallback::apply_health(&mut rows, &health);
            let report = diagnose.then(|| (plan.diagnose, describe(&hardware, &health, acpi)));
            diagnosed = plan.diagnose;
            let temp = |key: &str| rows.iter().find(|r| r.key == key).and_then(|r| r.temperature());
            let limit = |key: &str, pick: fn((f64, f64)) -> f64| plan.alerts.map_or_else(Vec::new, |a| vec![(temp(key), pick(a))]);
            // Les deux sont mises à jour, même si la première vient de se déclencher.
            let fired = alarms.0.update(&limit("CPU", |a| a.0)) | alarms.1.update(&limit("GPU", |a| a.1));
            if fired && plan.alert_sound {
                crate::win::beep();
            }
            seq += 1;
            if let Ok(mut s) = shared.lock() {
                s.seq = seq;
                s.alert = (alarms.0.active(), alarms.1.active());
                s.rows = rows;
                if !hardware.is_empty() {
                    s.drives = hardware.iter().filter(|h| h.kind == "Storage").map(|h| argotherm_core::text::collapse_spaces(&h.name)).collect();
                }
                s.status = status;
                if report.is_some() {
                    s.report = report;
                }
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
