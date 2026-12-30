//! Démarrage auto par tâche planifiée élevée (une clé Run ne suffit pas pour un exe administrateur).
const TASK: &str = "Argotherm";

fn schtasks(args: &[&str]) -> bool {
    crate::win::hidden("schtasks.exe").args(args).output().is_ok_and(|o| o.status.success())
}

pub fn enabled() -> bool {
    schtasks(&["/Query", "/TN", TASK])
}

pub fn set(on: bool) -> bool {
    if !on {
        return schtasks(&["/Delete", "/TN", TASK, "/F"]) || !enabled();
    }
    let Ok(exe) = std::env::current_exe() else { return false };
    let target = format!("\"{}\"", exe.display());
    schtasks(&["/Create", "/TN", TASK, "/TR", &target, "/SC", "ONLOGON", "/RL", "HIGHEST", "/F"])
}
