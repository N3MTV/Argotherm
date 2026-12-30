#![cfg_attr(windows, windows_subsystem = "windows")]

#[cfg(windows)]
mod remove;

#[cfg(windows)]
fn main() {
    remove::run();
}

#[cfg(not(windows))]
fn main() {
    eprintln!("Le désinstallateur Argotherm ne fonctionne que sous Windows.");
}
