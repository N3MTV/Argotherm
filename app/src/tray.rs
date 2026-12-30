//! Icône de notification. La fenêtre masquée ne se redessine pas : on la réaffiche via Win32.
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

pub const TITLE: &str = "Argotherm";

#[cfg(windows)]
pub fn create(quit: Arc<AtomicBool>, repaint: impl Fn() + Send + Sync + 'static) -> Option<tray_icon::TrayIcon> {
    use tray_icon::menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem};
    use tray_icon::{Icon, MouseButton, TrayIconBuilder, TrayIconEvent};

    let image = image::load_from_memory(include_bytes!("../../assets/Argotherm.ico")).ok()?.into_rgba8();
    let (w, h) = image.dimensions();
    let icon = Icon::from_rgba(image.into_raw(), w, h).ok()?;
    let menu = Menu::new();
    let open = MenuItem::new("Ouvrir Argotherm", true, None);
    let leave = MenuItem::new("Quitter", true, None);
    menu.append_items(&[&open, &PredefinedMenuItem::separator(), &leave]).ok()?;

    let repaint = Arc::new(repaint);
    let (leave_id, r) = (leave.id().clone(), repaint.clone());
    MenuEvent::set_event_handler(Some(move |e: MenuEvent| {
        if e.id == leave_id {
            quit.store(true, Ordering::SeqCst);
        }
        crate::win::show_window(TITLE);
        r();
    }));
    TrayIconEvent::set_event_handler(Some(move |e: TrayIconEvent| {
        if matches!(e, TrayIconEvent::DoubleClick { button: MouseButton::Left, .. }) {
            crate::win::show_window(TITLE);
            repaint();
        }
    }));
    TrayIconBuilder::new()
        .with_menu(Box::new(menu))
        .with_menu_on_left_click(false)
        .with_tooltip(TITLE)
        .with_icon(icon)
        .build()
        .ok()
}

#[cfg(not(windows))]
pub fn create(quit: Arc<AtomicBool>, _: impl Fn() + Send + Sync + 'static) -> Option<()> {
    let _ = quit.load(Ordering::SeqCst);
    None
}
