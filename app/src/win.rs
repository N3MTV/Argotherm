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

#[derive(Debug, Default, Clone, Copy)]
pub struct Edges {
    pub left: bool,
    pub right: bool,
    pub top: bool,
    pub bottom: bool,
}

#[cfg(windows)]
mod imp {
    use windows_sys::Win32::Foundation::{CloseHandle, GetLastError, ERROR_ALREADY_EXISTS, HWND, RECT};
    use windows_sys::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST};
    use windows_sys::Win32::System::Diagnostics::Debug::MessageBeep;
    use windows_sys::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_BORDER_COLOR, DWMWA_COLOR_DEFAULT, DWMWA_COLOR_NONE, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DONOTROUND, DWMWCP_ROUND};
    use super::Edges;
    use windows_sys::Win32::Graphics::Gdi::{CombineRgn, CreatePolygonRgn, CreateRoundRectRgn, DeleteObject, SetWindowRgn, RGN_OR, WINDING};
    use windows_sys::Win32::System::JobObjects::*;
    use windows_sys::Win32::System::Performance::*;
    use windows_sys::Win32::UI::HiDpi::GetDpiForWindow;
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON, VK_RBUTTON};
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

    fn message(text: &str, flags: u32) -> i32 {
        use windows_sys::Win32::UI::WindowsAndMessaging::MessageBoxW;
        // Titre différent de la fenêtre principale, sinon elle serait découpée à sa forme.
        let (text, title) = (wide(text), wide("Mise à jour Argotherm"));
        // Sans fenêtre parente : elle s'affiche même quand Argotherm est rangé.
        unsafe { MessageBoxW(std::ptr::null_mut(), text.as_ptr(), title.as_ptr(), flags) }
    }

    pub fn ask(text: &str) -> bool {
        use windows_sys::Win32::UI::WindowsAndMessaging::{IDYES, MB_ICONINFORMATION, MB_TOPMOST, MB_YESNO};
        message(text, MB_YESNO | MB_ICONINFORMATION | MB_TOPMOST) == IDYES
    }

    pub fn alert(text: &str) {
        use windows_sys::Win32::UI::WindowsAndMessaging::{MB_ICONWARNING, MB_OK, MB_TOPMOST};
        message(text, MB_OK | MB_ICONWARNING | MB_TOPMOST);
    }

    /// Ouvre une adresse dans le navigateur.
    pub fn open(url: &str) {
        let _ = super::hidden("explorer.exe").arg(url).spawn();
    }

    /// Version inscrite dans les propriétés d'un exécutable.
    pub fn file_version(path: &std::path::Path) -> Option<String> {
        use windows_sys::Win32::Storage::FileSystem::{GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW, VS_FIXEDFILEINFO};
        let file = wide(&path.to_string_lossy());
        let root = wide("\\");
        unsafe {
            let size = GetFileVersionInfoSizeW(file.as_ptr(), std::ptr::null_mut());
            let mut data = vec![0u8; size as usize];
            if size == 0 || GetFileVersionInfoW(file.as_ptr(), 0, size, data.as_mut_ptr().cast()) == 0 {
                return None;
            }
            let (mut info, mut len) = (std::ptr::null_mut(), 0u32);
            if VerQueryValueW(data.as_ptr().cast(), root.as_ptr(), &mut info, &mut len) == 0 || (len as usize) < std::mem::size_of::<VS_FIXEDFILEINFO>() {
                return None;
            }
            let v = std::ptr::read_unaligned(info.cast::<VS_FIXEDFILEINFO>());
            Some(format!("{}.{}.{}", v.dwFileVersionMS >> 16, v.dwFileVersionMS & 0xffff, v.dwFileVersionLS >> 16))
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
    pub fn style_window(title: &str, opacity: u8, shaped: bool) {
        let Some(h) = find(title, true) else { return };
        unsafe {
            hide_from_taskbar(h);
            // Découpée (vue classique), la fenêtre ne doit pas avoir le cadre de Windows 11 :
            // il entourerait aussi la zone de la flèche, sous l'interface.
            let corners: i32 = if shaped { DWMWCP_DONOTROUND } else { DWMWCP_ROUND };
            DwmSetWindowAttribute(h, DWMWA_WINDOW_CORNER_PREFERENCE as u32, (&raw const corners).cast(), 4);
            let border: u32 = if shaped { DWMWA_COLOR_NONE } else { DWMWA_COLOR_DEFAULT };
            DwmSetWindowAttribute(h, DWMWA_BORDER_COLOR as u32, (&raw const border).cast(), 4);
            let ex = GetWindowLongPtrW(h, GWL_EXSTYLE);
            let layered = ex & WS_EX_LAYERED as isize != 0;
            if !layered {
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

    /// winit force `WS_EX_APPWINDOW` (bouton dans la barre des tâches) : on le remplace par le
    /// style « fenêtre outil ». Argotherm ne reste accessible que par l'icône près de l'heure.
    unsafe fn hide_from_taskbar(h: HWND) {
        unsafe {
            let ex = GetWindowLongPtrW(h, GWL_EXSTYLE);
            let wanted = (ex & !(WS_EX_APPWINDOW as isize)) | WS_EX_TOOLWINDOW as isize;
            if ex == wanted {
                return;
            }
            // Le bouton déjà affiché ne disparaît qu'après avoir masqué puis remontré la fenêtre.
            let visible = IsWindowVisible(h) != 0;
            if visible {
                ShowWindow(h, SW_HIDE);
            }
            SetWindowLongPtrW(h, GWL_EXSTYLE, wanted);
            if visible {
                ShowWindow(h, SW_SHOW);
            }
        }
    }

    fn rects(h: HWND) -> Option<(RECT, RECT)> {
        unsafe {
            let mut r: RECT = std::mem::zeroed();
            let mut info: MONITORINFO = std::mem::zeroed();
            info.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
            (GetWindowRect(h, &mut r) != 0 && GetMonitorInfoW(MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST), &mut info) != 0)
                .then_some((r, info.rcWork))
        }
    }

    fn move_to(h: HWND, x: i32, y: i32) {
        unsafe { SetWindowPos(h, std::ptr::null_mut(), x, y, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE) };
    }

    /// Découpe la fenêtre : corps arrondi de hauteur `body` et flèche qui dépasse dessous
    /// (`(corps, rayon, polygone)` en pixels). `None` rend la fenêtre entière.
    pub fn set_shape(title: &str, shape: Option<(i32, i32, i32, Vec<(i32, i32)>)>) {
        let Some(h) = find(title, true) else { return };
        unsafe {
            let Some((width, body, radius, arrow)) = shape else {
                SetWindowRgn(h, std::ptr::null_mut(), 1);
                return;
            };
            let region = CreateRoundRectRgn(0, 0, width + 1, body + 1, radius * 2, radius * 2);
            let points: Vec<windows_sys::Win32::Foundation::POINT> = arrow.iter().map(|&(x, y)| windows_sys::Win32::Foundation::POINT { x, y }).collect();
            let tip = CreatePolygonRgn(points.as_ptr(), points.len() as i32, WINDING);
            CombineRgn(region, region, tip, RGN_OR);
            DeleteObject(tip);
            // La région appartient ensuite à Windows.
            SetWindowRgn(h, region, 1);
        }
    }

    /// Un bouton de la souris est-il enfoncé (déplacement en cours) ?
    pub fn mouse_down() -> bool {
        unsafe { GetAsyncKeyState(VK_LBUTTON as i32) < 0 || GetAsyncKeyState(VK_RBUTTON as i32) < 0 }
    }

    /// Bords de l'écran contre lesquels la fenêtre est posée.
    pub fn edges(title: &str) -> Edges {
        let Some((r, w)) = find(title, true).and_then(rects) else { return Edges::default() };
        Edges { left: r.left == w.left, right: r.right == w.right, top: r.top == w.top, bottom: r.bottom == w.bottom }
    }

    /// Repose la fenêtre contre ces bords (après un changement de taille).
    pub fn stick(title: &str, e: Edges) {
        let Some(h) = find(title, true) else { return };
        let Some((r, w)) = rects(h) else { return };
        let x = if e.right { w.right - (r.right - r.left) } else if e.left { w.left } else { r.left };
        let y = if e.bottom { w.bottom - (r.bottom - r.top) } else if e.top { w.top } else { r.top };
        if (x, y) != (r.left, r.top) {
            move_to(h, x, y);
        }
    }

    /// Aimante la fenêtre aux bords et aux coins si elle en est proche.
    pub fn snap(title: &str) {
        let Some(h) = find(title, true) else { return };
        let Some((r, w)) = rects(h) else { return };
        let near = (32 * unsafe { GetDpiForWindow(h) }.max(96) / 96) as i32;
        stick(
            title,
            Edges {
                left: (r.left - w.left).abs() <= near,
                right: (w.right - r.right).abs() <= near,
                top: (r.top - w.top).abs() <= near,
                bottom: (w.bottom - r.bottom).abs() <= near,
            },
        );
    }

    /// Plus haute zone thermique ACPI, via les compteurs de performance (sans WMI).
    pub struct ThermalZones {
        query: PDH_HQUERY,
        counter: PDH_HCOUNTER,
    }

    impl ThermalZones {
        pub fn open() -> Option<Self> {
            unsafe {
                let mut query = std::mem::zeroed();
                if PdhOpenQueryW(std::ptr::null(), 0, &mut query) != 0 {
                    return None;
                }
                let mut counter = std::mem::zeroed();
                let path = wide(r"\Thermal Zone Information(*)\Temperature");
                if PdhAddEnglishCounterW(query, path.as_ptr(), 0, &mut counter) != 0 {
                    PdhCloseQuery(query);
                    return None;
                }
                Some(Self { query, counter })
            }
        }

        pub fn read(&self) -> Option<f64> {
            unsafe {
                if PdhCollectQueryData(self.query) != 0 {
                    return None;
                }
                let (mut bytes, mut count) = (0u32, 0u32);
                PdhGetFormattedCounterArrayW(self.counter, PDH_FMT_DOUBLE, &mut bytes, &mut count, std::ptr::null_mut());
                if bytes == 0 {
                    return None;
                }
                // Tampon aligné sur 8 octets.
                let mut buf = vec![0u64; (bytes as usize).div_ceil(8)];
                let items = buf.as_mut_ptr().cast::<PDH_FMT_COUNTERVALUE_ITEM_W>();
                if PdhGetFormattedCounterArrayW(self.counter, PDH_FMT_DOUBLE, &mut bytes, &mut count, items) != 0 {
                    return None;
                }
                std::slice::from_raw_parts(items, count as usize)
                    .iter()
                    .map(|i| i.FmtValue.Anonymous.doubleValue - 273.15)
                    .filter(|c| *c > 0.0 && *c < 110.0)
                    .reduce(f64::max)
            }
        }
    }

    impl Drop for ThermalZones {
        fn drop(&mut self) {
            unsafe { PdhCloseQuery(self.query) };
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
    pub fn file_version(_: &std::path::Path) -> Option<String> {
        None
    }
    pub fn ask(_: &str) -> bool {
        false
    }
    pub fn alert(_: &str) {}
    pub fn open(_: &str) {}
    pub fn window_hidden(_: &str) -> bool {
        false
    }
    pub fn focused() -> bool {
        true
    }
    pub fn raise(_: &str) {}
    pub fn keep_on_screen(_: &str) {}
    pub fn style_window(_: &str, _: u8, _: bool) {}
    pub fn set_shape(_: &str, _: Option<(i32, i32, i32, Vec<(i32, i32)>)>) {}
    pub fn mouse_down() -> bool {
        false
    }
    pub fn edges(_: &str) -> super::Edges {
        super::Edges::default()
    }
    pub fn stick(_: &str, _: super::Edges) {}
    pub fn snap(_: &str) {}
    pub struct ThermalZones;
    impl ThermalZones {
        pub fn open() -> Option<Self> {
            None
        }
        pub fn read(&self) -> Option<f64> {
            None
        }
    }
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
