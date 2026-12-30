use argotherm_core::install::{remove_files, KNOWN_FILES, UNINSTALL_KEY};
use std::os::windows::process::CommandExt;
use std::process::Command;
use windows_sys::Win32::UI::WindowsAndMessaging::*;
use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};
use winreg::RegKey;

const HIDDEN: u32 = 0x0800_0000;

fn hidden(program: &str, args: &[&str]) {
    let _ = Command::new(program).args(args).creation_flags(HIDDEN).output();
}

fn message(text: &str, style: u32) -> i32 {
    let wide = |s: &str| s.encode_utf16().chain(Some(0)).collect::<Vec<u16>>();
    unsafe { MessageBoxW(std::ptr::null_mut(), wide(text).as_ptr(), wide("Argotherm").as_ptr(), style) }
}

pub fn run() {
    let quiet = std::env::args().any(|a| a.eq_ignore_ascii_case("/quiet"));
    if !quiet && message("Désinstaller Argotherm de cet ordinateur ?", MB_YESNO | MB_ICONQUESTION) != IDYES {
        return;
    }
    let Ok(me) = std::env::current_exe() else { return };
    let Some(dir) = me.parent() else { return };

    for image in ["Argotherm.exe", "ArgothermSensors.exe", "PresentMon-2.5.1-x64.exe"] {
        hidden("taskkill.exe", &["/F", "/T", "/IM", image]);
    }
    std::thread::sleep(std::time::Duration::from_millis(800));
    hidden("schtasks.exe", &["/Delete", "/TN", "Argotherm", "/F"]);
    let shortcuts = "foreach($f in 'CommonDesktopDirectory','DesktopDirectory','CommonPrograms','Programs'){Remove-Item -LiteralPath (Join-Path ([Environment]::GetFolderPath($f)) 'Argotherm.lnk') -Force -ErrorAction SilentlyContinue}";
    hidden("powershell.exe", &["-NoProfile", "-NonInteractive", "-Command", shortcuts]);
    for root in [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE] {
        if let Ok(k) = RegKey::predef(root).open_subkey_with_flags(r"SOFTWARE\Microsoft\Windows\CurrentVersion\Run", winreg::enums::KEY_SET_VALUE) {
            let _ = k.delete_value("Argotherm");
        }
    }

    let hklm = RegKey::predef(HKEY_LOCAL_MACHINE);
    let mut files: Vec<String> = hklm.open_subkey(UNINSTALL_KEY).and_then(|k| k.get_value("InstalledFiles")).unwrap_or_default();
    files.extend(KNOWN_FILES.iter().map(|s| s.to_string()));
    files.extend(["Argotherm.log", "Argotherm.old.log", "Argotherm.old2.log", "Argotherm_NET10_hardware.log"].map(String::from));
    let failed = remove_files(dir, &files);
    let _ = hklm.delete_subkey_all(UNINSTALL_KEY);

    if !quiet {
        // Le programme en cours est toujours verrouillé à cet instant : il est traité après.
        let others = failed.iter().filter(|f| !me.ends_with(f.as_str())).count();
        let text = if others == 0 { "Argotherm a été désinstallé." } else { "Argotherm a été désinstallé, mais certains fichiers étaient verrouillés." };
        message(text, MB_OK | MB_ICONINFORMATION);
    }
    // Effacement différé de cet exe, puis du dossier s'il est vide. Chemins passés par l'environnement.
    let script = "Wait-Process -Id $env:AT_PID -ErrorAction SilentlyContinue; Start-Sleep -Milliseconds 500; Remove-Item -LiteralPath $env:AT_SELF -Force; if(-not (Get-ChildItem -LiteralPath $env:AT_DIR -Force)){Remove-Item -LiteralPath $env:AT_DIR -Force}";
    let _ = Command::new("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-Command", script])
        .env("AT_PID", std::process::id().to_string())
        .env("AT_SELF", &me)
        .env("AT_DIR", dir)
        .current_dir(std::env::temp_dir())
        .creation_flags(HIDDEN)
        .spawn();
}
