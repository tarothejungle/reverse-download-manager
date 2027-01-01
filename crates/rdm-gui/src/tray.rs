use crate::language::tr;
use eframe::egui;
use tray_icon::menu::{Menu, MenuEvent, MenuItem};
use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};

pub(crate) fn wake_window(close: bool) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{FindWindowW, PostMessageW, ShowWindow, SW_RESTORE, WM_CLOSE};
    let title: Vec<u16> = format!("Reverse Download Manager · RDM {}\0", env!("CARGO_PKG_VERSION")).encode_utf16().collect();
    // The single-instance lock guarantees one RDM window with this title.
    unsafe {
        let window = FindWindowW(std::ptr::null(), title.as_ptr());
        if !window.is_null() {
            ShowWindow(window, SW_RESTORE);
            if close { PostMessageW(window, WM_CLOSE, 0, 0); }
        }
    }
}

#[derive(Debug, PartialEq)]
pub(crate) enum Action {
    Open,
    Pause,
    Resume,
    Exit,
}

pub(crate) struct Tray {
    _icon: TrayIcon,
    items: [MenuItem; 4],
    events: std::sync::mpsc::Receiver<Action>,
}

impl Tray {
    fn labels() -> [&'static str; 4] {
        [tr("Buka RDM", "Open RDM"), tr("Jeda antrean", "Pause queue"), tr("Lanjutkan antrean", "Resume queue"), tr("Keluar", "Exit")]
    }

    pub(crate) fn refresh_language(&self) {
        for (item, label) in self.items.iter().zip(Self::labels()) {
            item.set_text(label);
        }
    }

    pub(crate) fn new(ctx: &egui::Context) -> Result<Self, String> {
        let menu = Menu::new();
        let [open, pause, resume, exit] = Self::labels().map(|label| MenuItem::new(label, true, None));
        menu.append_items(&[&open, &pause, &resume, &exit])
            .map_err(|error| error.to_string())?;
        let icon = Icon::from_rgba(
            include_bytes!("../../../branding/rdm-icon-64.rgba").to_vec(),
            64,
            64,
        )
        .map_err(|error| error.to_string())?;
        let icon = TrayIconBuilder::new()
            .with_tooltip("Reverse Download Manager (RDM)")
            .with_icon(icon)
            .with_menu(Box::new(menu))
            .with_menu_on_left_click(false)
            .build()
            .map_err(|error| error.to_string())?;
        // Wake eframe even while its viewport is hidden.
        let (send, events) = std::sync::mpsc::channel();
        let menu_send = send.clone();
        let open_id = open.id().clone();
        let pause_id = pause.id().clone();
        let resume_id = resume.id().clone();
        let exit_id = exit.id().clone();
        let wake = ctx.clone();
        MenuEvent::set_event_handler(Some(move |event: MenuEvent| {
            let action = if event.id == open_id { Some(Action::Open) }
                else if event.id == pause_id { Some(Action::Pause) }
                else if event.id == resume_id { Some(Action::Resume) }
                else if event.id == exit_id { Some(Action::Exit) }
                else { None };
            if let Some(action) = action {
                let _ = menu_send.send(action);
                wake_window(false);
                wake.send_viewport_cmd(egui::ViewportCommand::Visible(true));
                wake.request_repaint();
            }
        }));
        let wake = ctx.clone();
        TrayIconEvent::set_event_handler(Some(move |event: TrayIconEvent| {
            if matches!(event, TrayIconEvent::Click {
                button: MouseButton::Left, button_state: MouseButtonState::Up, ..
            }) {
                let _ = send.send(Action::Open);
                wake_window(false);
                wake.send_viewport_cmd(egui::ViewportCommand::Visible(true));
                wake.request_repaint();
            }
        }));
        Ok(Self { _icon: icon, items: [open, pause, resume, exit], events })
    }

    pub(crate) fn actions(&self) -> Vec<Action> {
        self.events.try_iter().collect()
    }
}
