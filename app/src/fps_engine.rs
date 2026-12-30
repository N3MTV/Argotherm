//! Suit le processus au premier plan et lance PresentMon sur lui.
use argotherm_core::fps::{ignored_process, Stats, Tracker};
use std::io::{BufRead, BufReader};
use std::path::PathBuf;
use std::process::{Child, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub struct Engine {
    pub tracker: Arc<Mutex<Tracker>>,
    /// Explication affichée tant qu'aucune valeur n'arrive.
    status: Arc<Mutex<String>>,
    stop: Arc<AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Engine {
    pub fn start(dir: PathBuf) -> Self {
        let tracker = Arc::new(Mutex::new(Tracker::default()));
        let stop = Arc::new(AtomicBool::new(false));
        let status = Arc::new(Mutex::new("En attente d'un jeu au premier plan".to_string()));
        let (t, s, m) = (tracker.clone(), stop.clone(), status.clone());
        let thread = std::thread::spawn(move || run(dir.join("PresentMon").join("PresentMon-2.5.1-x64.exe"), t, s, m));
        Self { tracker, status, stop, thread: Some(thread) }
    }

    pub fn stats(&self) -> Stats {
        self.tracker.lock().map(|mut t| t.stats(Instant::now())).unwrap_or_default()
    }

    pub fn status(&self) -> String {
        self.status.lock().map(|s| s.clone()).unwrap_or_default()
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

fn kill(child: &mut Option<Child>) {
    if let Some(mut c) = child.take() {
        let _ = c.kill();
        let _ = c.wait();
    }
}

fn set(status: &Mutex<String>, text: String) {
    if let Ok(mut s) = status.lock() {
        *s = text;
    }
}

fn run(exe: PathBuf, tracker: Arc<Mutex<Tracker>>, stop: Arc<AtomicBool>, status: Arc<Mutex<String>>) {
    crate::win::lower_thread_priority();
    let mut child: Option<Child> = None;
    let mut target = 0;
    let mut started = Instant::now();
    if !exe.is_file() {
        crate::log::write("FPS : PresentMon introuvable dans le dossier PresentMon");
        set(&status, "PresentMon absent du dossier PresentMon".into());
        return;
    }
    while !stop.load(Ordering::Relaxed) {
        if let Some(code) = child.as_mut().and_then(|c| c.try_wait().ok().flatten()) {
            let code = code.code().unwrap_or(-1);
            crate::log::write(&format!("FPS : PresentMon arrêté (code {code})"));
            set(&status, format!("PresentMon s'est arrêté (code {code}), voir le journal"));
            child = None;
        }
        if let Some((pid, name)) = crate::win::foreground() {
            // Même cible : relance après 5 s si PresentMon est mort. Nouvelle cible : au plus toutes les 2 s.
            let wait = if pid == target { 5 } else { 2 };
            let needed = (pid != target || child.is_none()) && (target == 0 || started.elapsed() >= Duration::from_secs(wait));
            if needed && !ignored_process(&name) && crate::win::foreground_on_primary() {
                kill(&mut child);
                target = pid;
                started = Instant::now();
                if let Ok(mut t) = tracker.lock() {
                    *t = Tracker::new(pid);
                }
                match launch(&exe, pid, tracker.clone()) {
                    Ok(c) => {
                        crate::log::write(&format!("FPS : cible {name} (pid {pid})"));
                        set(&status, format!("Mesure de {name}…"));
                        child = Some(c);
                    }
                    Err(e) => {
                        crate::log::write(&format!("FPS : lancement PresentMon impossible : {e}"));
                        set(&status, format!("PresentMon impossible à lancer : {e}"));
                    }
                }
            }
        }
        std::thread::sleep(Duration::from_millis(500));
    }
    kill(&mut child);
    // Libère la session de trace Windows.
    if cfg!(windows) {
        let _ = crate::win::hidden("logman.exe").args(["stop", "ArgothermFPS", "-ets"]).output();
    }
}

/// Lit un flux ligne à ligne sans s'arrêter sur un caractère non UTF-8.
fn lines(stream: impl std::io::Read + Send + 'static, mut each: impl FnMut(&str) + Send + 'static) {
    std::thread::spawn(move || {
        for line in BufReader::new(stream).split(b'\n').map_while(Result::ok) {
            each(String::from_utf8_lossy(&line).trim_start_matches('\u{feff}').trim_end());
        }
    });
}

fn launch(exe: &std::path::Path, pid: u32, tracker: Arc<Mutex<Tracker>>) -> std::io::Result<Child> {
    let mut child = crate::win::with_flags(exe, crate::win::IDLE)
        .args(["--session_name", "ArgothermFPS", "--stop_existing_session", "--process_id"])
        .arg(pid.to_string())
        .args(["--output_stdout", "--no_console_stats", "--v1_metrics", "--no_track_gpu", "--no_track_input", "--exclude_dropped"])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    crate::win::kill_with_us(&child);
    if let Some(out) = child.stdout.take() {
        lines(out, move |line| {
            if let Ok(mut t) = tracker.lock() {
                if t.pid == pid {
                    t.line(line, Instant::now());
                }
            }
        });
    }
    if let Some(err) = child.stderr.take() {
        lines(err, |line| {
            if !line.is_empty() {
                crate::log::write(&format!("PresentMon : {line}"));
            }
        });
    }
    Ok(child)
}
