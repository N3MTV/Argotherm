//! Overlay FPS : fenêtre Windows à alpha par pixel, dans son propre fil.
//! Il reste transparent et à jour même quand la fenêtre principale est rangée.
use argotherm_core::fps::Tracker;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

/// Réglages écrits par l'interface, lus par l'overlay.
#[derive(Clone, Default, PartialEq)]
pub struct Config {
    pub color: u32,
    pub font: f32,
    pub label_mode: u8,
    pub temps: bool,
    pub background: u32,
    pub border: u32,
    pub text: u32,
    pub transparency: u8,
    pub locked: bool,
    pub hotkey: bool,
    /// Position enregistrée (coordonnées logiques).
    pub position: (f32, f32),
}

pub struct Overlay {
    pub config: Arc<Mutex<Config>>,
    /// Dernier déplacement fait à la souris, à enregistrer.
    pub moved: Arc<Mutex<Option<(f32, f32)>>>,
    stop: Arc<AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Overlay {
    pub fn start(config: Config, tracker: Arc<Mutex<Tracker>>, sensors: crate::sensors::Shared) -> Self {
        let config = Arc::new(Mutex::new(config));
        let moved = Arc::new(Mutex::new(None));
        let stop = Arc::new(AtomicBool::new(false));
        #[cfg(windows)]
        let thread = {
            let (c, m, s) = (config.clone(), moved.clone(), stop.clone());
            Some(std::thread::spawn(move || imp::run(c, m, s, tracker, sensors)))
        };
        #[cfg(not(windows))]
        let thread = {
            let _ = (tracker, sensors);
            None
        };
        Self { config, moved, stop, thread }
    }
}

impl Drop for Overlay {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

#[cfg(windows)]
mod imp {
    use super::Config;
    use argotherm_core::fps::{self, Tracker};
    use argotherm_core::overlay::{compose, Look};
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Arc, Mutex};
    use std::time::{Duration, Instant};
    use windows_sys::Win32::Foundation::*;
    use windows_sys::Win32::Graphics::Gdi::*;
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::UI::HiDpi::GetDpiForWindow;
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
    use windows_sys::Win32::UI::WindowsAndMessaging::*;

    const MOVED: u32 = WM_APP + 1;

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(Some(0)).collect()
    }

    unsafe extern "system" fn wndproc(hwnd: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
        match message {
            // Toute la surface sert de poignée de déplacement, sans jamais prendre le focus.
            WM_NCHITTEST => HTCAPTION as LRESULT,
            WM_MOUSEACTIVATE => MA_NOACTIVATE as LRESULT,
            WM_NCLBUTTONDBLCLK => 0,
            WM_EXITSIZEMOVE => {
                unsafe { PostMessageW(hwnd, MOVED, 0, 0) };
                0
            }
            _ => unsafe { DefWindowProcW(hwnd, message, wparam, lparam) },
        }
    }

    /// Image 32 bits sur laquelle GDI dessine.
    struct Canvas {
        dc: HDC,
        bitmap: HBITMAP,
        old: HGDIOBJ,
        bits: *mut u32,
        len: usize,
    }

    impl Canvas {
        unsafe fn new(w: i32, h: i32) -> Option<Self> {
            unsafe {
                let mut info: BITMAPINFO = std::mem::zeroed();
                info.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
                info.bmiHeader.biWidth = w;
                info.bmiHeader.biHeight = -h;
                info.bmiHeader.biPlanes = 1;
                info.bmiHeader.biBitCount = 32;
                let dc = CreateCompatibleDC(std::ptr::null_mut());
                let mut bits = std::ptr::null_mut();
                let bitmap = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut bits, std::ptr::null_mut(), 0);
                if bitmap.is_null() {
                    DeleteDC(dc);
                    return None;
                }
                let old = SelectObject(dc, bitmap as _);
                Some(Self { dc, bitmap, old, bits: bits.cast(), len: (w * h) as usize })
            }
        }
        fn pixels(&mut self) -> &mut [u32] {
            unsafe { std::slice::from_raw_parts_mut(self.bits, self.len) }
        }
    }

    impl Drop for Canvas {
        fn drop(&mut self) {
            unsafe {
                SelectObject(self.dc, self.old);
                DeleteObject(self.bitmap as _);
                DeleteDC(self.dc);
            }
        }
    }

    struct Run {
        text: String,
        color: u32,
        small: bool,
    }

    unsafe fn font(height: f32) -> HFONT {
        unsafe { CreateFontW(-(height.round() as i32), 0, 0, 0, 700, 0, 0, 0, DEFAULT_CHARSET as _, 0, 0, ANTIALIASED_QUALITY as _, 0, wide("Segoe UI").as_ptr()) }
    }

    unsafe fn draw(hwnd: HWND, config: &Config, runs: &[Run], scale: f32) {
        unsafe {
            let fonts = [font(config.font * scale), font(config.font * scale * 0.72)];
            let measure = CreateCompatibleDC(std::ptr::null_mut());
            let sizes: Vec<SIZE> = runs
                .iter()
                .map(|r| {
                    SelectObject(measure, fonts[usize::from(r.small)] as _);
                    let text: Vec<u16> = r.text.encode_utf16().collect();
                    let mut size = SIZE { cx: 0, cy: 0 };
                    GetTextExtentPoint32W(measure, text.as_ptr(), text.len() as i32, &mut size);
                    size
                })
                .collect();
            DeleteDC(measure);
            let (pad_x, pad_y, gap) = ((10.0 * scale) as i32, (4.0 * scale) as i32, (10.0 * scale) as i32);
            let width = pad_x * 2 + sizes.iter().map(|s| s.cx).sum::<i32>() + gap * (runs.len() as i32 - 1).max(0);
            let height = pad_y * 2 + sizes.iter().map(|s| s.cy).max().unwrap_or(16);

            if let (Some(mut mask), Some(mut color)) = (Canvas::new(width, height), Canvas::new(width, height)) {
                for (canvas, white) in [(&mut mask, true), (&mut color, false)] {
                    SetBkMode(canvas.dc, TRANSPARENT as _);
                    let mut x = pad_x;
                    for (run, size) in runs.iter().zip(&sizes) {
                        SelectObject(canvas.dc, fonts[usize::from(run.small)] as _);
                        let c = if white { 0xffffff } else { run.color };
                        // COLORREF est au format 0x00BBGGRR.
                        SetTextColor(canvas.dc, ((c & 0xff) << 16) | (c & 0xff00) | (c >> 16));
                        let text: Vec<u16> = run.text.encode_utf16().collect();
                        TextOutW(canvas.dc, x, (height - size.cy) / 2, text.as_ptr(), text.len() as i32);
                        x += size.cx + gap;
                    }
                }
                GdiFlush();
                let look = Look {
                    background: config.background,
                    border: config.border,
                    transparency: config.transparency,
                    radius: 10.0 * scale,
                    grabbable: !config.locked,
                };
                let pixels = compose(width as usize, height as usize, mask.pixels(), color.pixels(), &look);
                mask.pixels().copy_from_slice(&pixels);
                let size = SIZE { cx: width, cy: height };
                let origin = POINT { x: 0, y: 0 };
                let blend = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: 255, AlphaFormat: AC_SRC_ALPHA as u8 };
                UpdateLayeredWindow(hwnd, std::ptr::null_mut(), std::ptr::null(), &size, mask.dc, &origin, 0, &blend, ULW_ALPHA);
            }
            for f in fonts {
                DeleteObject(f as _);
            }
        }
    }

    fn scale_of(hwnd: HWND) -> f32 {
        let dpi = unsafe { GetDpiForWindow(hwnd) };
        if dpi == 0 { 1.0 } else { dpi as f32 / 96.0 }
    }

    /// Replace la fenêtre dans le bureau virtuel (écran débranché, résolution changée).
    fn clamp(x: i32, y: i32) -> (i32, i32) {
        unsafe {
            let left = GetSystemMetrics(SM_XVIRTUALSCREEN);
            let top = GetSystemMetrics(SM_YVIRTUALSCREEN);
            let right = left + GetSystemMetrics(SM_CXVIRTUALSCREEN);
            let bottom = top + GetSystemMetrics(SM_CYVIRTUALSCREEN);
            (x.clamp(left, (right - 60).max(left)), y.clamp(top, (bottom - 30).max(top)))
        }
    }

    pub fn run(
        config: Arc<Mutex<Config>>,
        moved: Arc<Mutex<Option<(f32, f32)>>>,
        stop: Arc<AtomicBool>,
        tracker: Arc<Mutex<Tracker>>,
        sensors: crate::sensors::Shared,
    ) {
        unsafe {
            let class = wide("ArgothermOverlay");
            let instance = GetModuleHandleW(std::ptr::null());
            let mut wc: WNDCLASSW = std::mem::zeroed();
            wc.lpfnWndProc = Some(wndproc);
            wc.hInstance = instance;
            wc.lpszClassName = class.as_ptr();
            wc.hCursor = LoadCursorW(std::ptr::null_mut(), IDC_SIZEALL);
            RegisterClassW(&wc); // échoue sans gravité si la classe existe déjà

            let style = WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;
            let mut applied = config.lock().map(|c| c.position).unwrap_or((40.0, 120.0));
            let hwnd = CreateWindowExW(style, class.as_ptr(), wide("Argotherm FPS").as_ptr(), WS_POPUP, 0, 0, 1, 1, std::ptr::null_mut(), std::ptr::null_mut(), instance, std::ptr::null());
            if hwnd.is_null() {
                crate::log::write("FPS : création de l'overlay impossible");
                return;
            }
            let place = |p: (f32, f32)| {
                let s = scale_of(hwnd);
                let (x, y) = clamp((p.0 * s) as i32, (p.1 * s) as i32);
                SetWindowPos(hwnd, HWND_TOPMOST, x, y, 0, 0, SWP_NOSIZE | SWP_NOACTIVATE);
            };
            place(applied);
            ShowWindow(hwnd, SW_SHOWNOACTIVATE);
            SetTimer(hwnd, 1, 100, None);

            let mut last = String::new();
            let mut hotkey = false;
            let mut hidden = false;
            let mut drawn_at: Option<Instant> = None;
            let mut raised = Instant::now();
            let mut message: MSG = std::mem::zeroed();
            while !stop.load(Ordering::Relaxed) && GetMessageW(&mut message, std::ptr::null_mut(), 0, 0) > 0 {
                let Ok(config) = config.lock().map(|c| c.clone()) else { break };
                match message.message {
                    WM_HOTKEY => {
                        hidden = !hidden;
                        ShowWindow(hwnd, if hidden { SW_HIDE } else { SW_SHOWNOACTIVATE });
                    }
                    MOVED => {
                        let mut r: RECT = std::mem::zeroed();
                        if GetWindowRect(hwnd, &mut r) != 0 {
                            let s = scale_of(hwnd);
                            applied = (r.left as f32 / s, r.top as f32 / s);
                            if let Ok(mut m) = moved.lock() {
                                *m = Some(applied);
                            }
                        }
                    }
                    WM_TIMER => {
                        // Raccourci global (pas de hook clavier, donc aucun impact sur la saisie).
                        if config.hotkey != hotkey {
                            hotkey = config.hotkey;
                            if hotkey {
                                if RegisterHotKey(hwnd, 1, MOD_CONTROL | MOD_ALT | MOD_NOREPEAT, u32::from(b'F')) == 0 {
                                    crate::log::write("FPS : Ctrl+Alt+F est déjà pris par un autre logiciel");
                                }
                            } else {
                                UnregisterHotKey(hwnd, 1);
                                if hidden {
                                    hidden = false;
                                    ShowWindow(hwnd, SW_SHOWNOACTIVATE);
                                }
                            }
                        }
                        // Verrouillé ou fond invisible : les clics traversent, sauf avec Alt enfoncé.
                        let through = (config.locked || config.transparency >= 10) && (GetAsyncKeyState(i32::from(VK_MENU)) as u16 & 0x8000) == 0;
                        let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
                        let want = if through { ex | WS_EX_TRANSPARENT as isize } else { ex & !(WS_EX_TRANSPARENT as isize) };
                        if want != ex {
                            SetWindowLongPtrW(hwnd, GWL_EXSTYLE, want);
                        }
                        // Une position changée par l'interface (réinitialisation) est appliquée.
                        if config.position != applied {
                            applied = config.position;
                            place(applied);
                        }
                        if raised.elapsed() >= Duration::from_secs(10) && !hidden {
                            raised = Instant::now();
                            SetWindowPos(hwnd, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
                        }
                        if drawn_at.is_none_or(|t| t.elapsed() >= Duration::from_millis(250)) {
                            drawn_at = Some(Instant::now());
                            let stats = tracker.lock().map(|mut t| t.stats(Instant::now())).unwrap_or_default();
                            let mut runs = vec![Run { text: fps::label(config.label_mode, stats.fps), color: config.color, small: false }];
                            if config.temps {
                                if let Ok(s) = sensors.lock() {
                                    for key in ["CPU", "GPU"] {
                                        if let Some(t) = s.rows.iter().find(|r| r.key == key).and_then(|r| r.temperature()) {
                                            runs.push(Run { text: format!("{key} {t:.0}°"), color: config.text, small: true });
                                        }
                                    }
                                }
                            }
                            let scale = scale_of(hwnd);
                            let signature = format!(
                                "{}|{scale}|{}|{}|{}|{}|{}|{}",
                                runs.iter().map(|r| r.text.as_str()).collect::<String>(),
                                config.color, config.font, config.background, config.transparency, config.locked, config.text
                            );
                            // On ne redessine que si quelque chose a changé.
                            if signature != last {
                                last = signature;
                                draw(hwnd, &config, &runs, scale);
                            }
                        }
                    }
                    _ => {
                        DispatchMessageW(&message);
                    }
                }
            }
            DestroyWindow(hwnd);
        }
    }
}
