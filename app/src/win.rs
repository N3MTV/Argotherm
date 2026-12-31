//! Appels Windows. Les versions non Windows servent uniquement aux essais de l'interface.
use argotherm_core::rows::System;
use std::process::Command;

/// Commande sans fenêtre console.
pub fn hidden(program: impl AsRef<std::ffi::OsStr>) -> Command {
    with_flags(program, 0)
}

pub const BELOW_NORMAL: u32 = 0x0000_4000;
pub const IDLE: u32 = 0x0000_0040;

/// Commande sans console, à priorité réduite pour ne pas gêner le jeu ou la saisie.
pub fn with_flags(program: impl AsRef<std::ffi::OsStr>, priority: u32) -> Command {
    #[allow(unused_mut)]
    let mut c = Command::new(program);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x0800_0000 | priority);
    }
    #[cfg(not(windows))]
    let _ = priority;
    c
}

#[cfg(windows)]
mod imp {
    use windows_sys::Win32::Foundation::{CloseHandle, GetLastError, ERROR_ALREADY_EXISTS, HWND, RECT};
    use windows_sys::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST};
    use windows_sys::Win32::System::Diagnostics::Debug::MessageBeep;
    use windows_sys::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND};
    use windows_sys::Win32::System::JobObjects::*;
    use windows_sys::Win32::System::Registry::*;
    use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    use windows_sys::Win32::System::Threading::*;
    use windows_sys::Win32::UI::WindowsAndMessaging::*;

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(Some(0)).collect()
    }

    fn registry(path: &str, value: &str) -> Option<String> {
        let mut buf = [0u16; 256];
        let mut len = (buf.len() * 2) as u32;
        let rc = unsafe {
            RegGetValueW(HKEY_LOCAL_MACHINE, wide(path).as_ptr(), wide(value).as_ptr(), RRF_RT_REG_SZ, std::ptr::null_mut(), buf.as_mut_ptr().cast(), &mut len)
        };
        if rc != 0 {
            return None;
        }
        let n = buf.iter().position(|c| *c == 0).unwrap_or(buf.len());
        Some(String::from_utf16_lossy(&buf[..n]).trim().to_string()).filter(|s| !s.is_empty())
    }

    pub fn board_name() -> Option<String> {
        registry(r"HARDWARE\DESCRIPTION\System\BIOS", "BaseBoardProduct")
    }
    pub fn cpu_name() -> Option<String> {
        registry(r"HARDWARE\DESCRIPTION\System\CentralProcessor\0", "ProcessorNameString")
    }
    pub fn memory() -> (u64, u64) {
        let mut m: MEMORYSTATUSEX = unsafe { std::mem::zeroed() };
        m.dwLength = std::mem::size_of::<MEMORYSTATUSEX>() as u32;
        if unsafe { GlobalMemoryStatusEx(&mut m) } == 0 {
            return (0, 0);
        }
        (m.ullTotalPhys, m.ullAvailPhys)
    }

    /// (pid, nom sans extension) du processus au premier plan.
    pub fn foreground() -> Option<(u32, String)> {
        let hwnd = unsafe { GetForegroundWindow() };
        if hwnd.is_null() {
            return None;
        }
        let mut pid = 0;
        unsafe { GetWindowThreadProcessId(hwnd, &mut pid) };
        Some((pid, process_name(pid)?))
    }

    /// Fenêtre principale d'Argotherm portant ce titre (et pas, par exemple, le dossier « Argotherm »
    /// ouvert dans l'explorateur). `own` : seulement celle de ce processus.
    fn find(title: &str, own: bool) -> Option<HWND> {
        let title = wide(title);
        let mut hwnd: HWND = std::ptr::null_mut();
        loop {
            hwnd = unsafe { FindWindowExW(std::ptr::null_mut(), hwnd, std::ptr::null(), title.as_ptr()) };
            if hwnd.is_null() {
                return None;
            }
            let mut pid = 0;
            unsafe { GetWindowThreadProcessId(hwnd, &mut pid) };
            let ours = pid == std::process::id();
            if ours || (!own && process_name(pid).is_some_and(|n| n.eq_ignore_ascii_case("Argotherm"))) {
                return Some(hwnd);
            }
        }
    }

    pub fn show_window(title: &str) {
        if let Some(hwnd) = find(title, false) {
            unsafe {
                ShowWindow(hwnd, SW_SHOW);
                ShowWindow(hwnd, SW_RESTORE);
                SetForegroundWindow(hwnd);
            }
        }
    }

    /// Vrai si la fenêtre est rangée dans la zone de notification ou réduite.
    pub fn window_hidden(title: &str) -> bool {
        find(title, true).is_some_and(|h| unsafe { IsWindowVisible(h) == 0 || IsIconic(h) != 0 })
    }

    /// Vrai si une fenêtre d'Argotherm a le clavier.
    pub fn focused() -> bool {
        let mut pid = 0;
        unsafe { GetWindowThreadProcessId(GetForegroundWindow(), &mut pid) };
        pid == std::process::id()
    }

    /// Réaffirme « toujours devant » sans voler le focus.
    pub fn raise(title: &str) {
        if let Some(h) = find(title, true) {
            unsafe { SetWindowPos(h, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE) };
        }
    }

    /// Opacité de toute la fenêtre (comme la version d'origine) et coins arrondis de Windows 11.
    /// Réappliqué à chaque image car winit réécrit parfois le style de la fenêtre.
    pub fn style_window(title: &str, opacity: u8) {
        let Some(h) = find(title, true) else { return };
        unsafe {
            hide_from_taskbar(h);
            let ex = GetWindowLongPtrW(h, GWL_EXSTYLE);
            let layered = ex & WS_EX_LAYERED as isize != 0;
            if !layered {
                let round: i32 = DWMWCP_ROUND;
                DwmSetWindowAttribute(h, DWMWA_WINDOW_CORNER_PREFERENCE as u32, (&raw const round).cast(), 4);
                if opacity == 255 {
                    return;
                }
                SetWindowLongPtrW(h, GWL_EXSTYLE, ex | WS_EX_LAYERED as isize);
            }
            let mut current = 0u8;
            if !layered || GetLayeredWindowAttributes(h, std::ptr::null_mut(), &mut current, std::ptr::null_mut()) == 0 || current != opacity {
                SetLayeredWindowAttributes(h, 0, opacity, LWA_ALPHA);
            }
        }
    }

    /// Une fenêtre « possédée » par une fenêtre invisible n'a pas de bouton dans la barre des tâches :
    /// Argotherm ne reste accessible que par l'icône près de l'heure.
    unsafe fn hide_from_taskbar(h: HWND) {
        static OWNER: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
        unsafe {
            if GetWindowLongPtrW(h, GWLP_HWNDPARENT) != 0 {
                return;
            }
            let owner = *OWNER.get_or_init(|| {
                let class = wide("STATIC");
                CreateWindowExW(WS_EX_TOOLWINDOW, class.as_ptr(), std::ptr::null(), WS_POPUP, 0, 0, 0, 0, std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null()) as usize
            });
            // Le bouton déjà affiché ne disparaît qu'après avoir masqué puis remontré la fenêtre.
            let visible = IsWindowVisible(h) != 0;
            if visible {
                ShowWindow(h, SW_HIDE);
            }
            SetWindowLongPtrW(h, GWLP_HWNDPARENT, owner as isize);
            if visible {
                ShowWindow(h, SW_SHOW);
            }
        }
    }

    /// Ramène la fenêtre entièrement dans la zone de travail de son écran.
    pub fn keep_on_screen(title: &str) {
        let Some(h) = find(title, true) else { return };
        unsafe {
            let mut r: RECT = std::mem::zeroed();
            let mut info: MONITORINFO = std::mem::zeroed();
            info.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
            if GetWindowRect(h, &mut r) == 0 || GetMonitorInfoW(MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST), &mut info) == 0 {
                return;
            }
            let w = info.rcWork;
            let x = r.left.min(w.right - (r.right - r.left)).max(w.left);
            let y = r.top.min(w.bottom - (r.bottom - r.top)).max(w.top);
            if (x, y) != (r.left, r.top) {
                SetWindowPos(h, std::ptr::null_mut(), x, y, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
            }
        }
    }

    /// La fenêtre au premier plan est-elle sur l'écran principal ?
    pub fn foreground_on_primary() -> bool {
        unsafe {
            let mut info: MONITORINFO = std::mem::zeroed();
            info.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
            let monitor = MonitorFromWindow(GetForegroundWindow(), MONITOR_DEFAULTTONEAREST);
            GetMonitorInfoW(monitor, &mut info) == 0 || info.dwFlags & 1 != 0
        }
    }

    pub fn beep() {
        unsafe { MessageBeep(MB_ICONWARNING) };
    }

    pub fn lower_thread_priority() {
        unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL) };
    }

    /// Les processus confiés au « job » sont tués par Windows si Argotherm disparaît.
    pub fn kill_with_us(child: &std::process::Child) {
        use std::os::windows::io::AsRawHandle;
        static JOB: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
        unsafe {
            let job = *JOB.get_or_init(|| {
                let job = CreateJobObjectW(std::ptr::null(), std::ptr::null());
                let mut limits: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
                limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
                SetInformationJobObject(job, JobObjectExtendedLimitInformation, (&raw const limits).cast(), std::mem::size_of_val(&limits) as u32);
                job as usize
            });
            AssignProcessToJobObject(job as _, child.as_raw_handle() as _);
        }
    }

    fn process_name(pid: u32) -> Option<String> {
        unsafe {
            let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
            if process.is_null() {
                return None;
            }
            let mut buf = [0u16; 512];
            let mut len = buf.len() as u32;
            let ok = QueryFullProcessImageNameW(process, 0, buf.as_mut_ptr(), &mut len);
            CloseHandle(process);
            if ok == 0 {
                return None;
            }
            let path = String::from_utf16_lossy(&buf[..len as usize]);
            let file = path.rsplit('\\').next()?;
            Some(file.rsplit_once('.').map_or(file, |x| x.0).to_string())
        }
    }

    /// Faux si une autre instance tourne déjà. Le mutex vit jusqu'à la fin du processus.
    pub fn single_instance() -> bool {
        unsafe {
            let h = CreateMutexW(std::ptr::null(), 0, wide(r"Local\ArgothermInstance").as_ptr());
            !h.is_null() && GetLastError() != ERROR_ALREADY_EXISTS
        }
    }
}

#[cfg(not(windows))]
mod imp {
    pub fn board_name() -> Option<String> {
        None
    }
    pub fn cpu_name() -> Option<String> {
        None
    }
    pub fn memory() -> (u64, u64) {
        (32 << 30, 19 << 30)
    }
    pub fn foreground() -> Option<(u32, String)> {
        None
    }
    pub fn show_window(_: &str) {}
    pub fn window_hidden(_: &str) -> bool {
        false
    }
    pub fn focused() -> bool {
        true
    }
    pub fn raise(_: &str) {}
    pub fn keep_on_screen(_: &str) {}
    pub fn style_window(_: &str, _: u8) {}
    pub fn foreground_on_primary() -> bool {
        true
    }
    pub fn beep() {}
    pub fn lower_thread_priority() {}
    pub fn kill_with_us(_: &std::process::Child) {}
    pub fn single_instance() -> bool {
        true
    }
}

pub use imp::*;

pub fn system() -> System {
    let (ram_total, ram_free) = memory();
    System { board_name: board_name(), cpu_name: cpu_name(), ram_total, ram_free }
}
