//! The desktop around the window: the alerts of the system, the icon of the notification area and
//! staying in the background. What to tell is decided by the core (`App::watch`).

use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Sender};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::Duration;

use notify_rust::Notification;
use spillway_ui_commands::{App, Watched};
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Manager, Wry};

/// The application for the system: also `identifier` in `tauri.conf.json`.
#[cfg(windows)]
const IDENTIFIER: &str = "dev.spillway.desktop";

/// The window reads the environments when it opens: the first watch comes after.
const FIRST: Duration = Duration::from_secs(10);
/// Each watch connects to every environment.
const EVERY: Duration = Duration::from_secs(120);

const ICON: &str = "main";

struct Icon {
    state: MenuItem<Wry>,
    pause: MenuItem<Wry>,
}

pub struct Desktop {
    /// Until the application ends: a pause that outlived it would be forgotten.
    paused: AtomicBool,
    icon: Mutex<Option<Icon>>,
    core: Option<Arc<App>>,
    wake: Sender<()>,
}

fn state_text(running: usize, waiting: usize) -> String {
    let tasks = if running > 1 {
        "tâches en cours"
    } else {
        "tâche en cours"
    };
    format!("{running} {tasks} · {waiting} à traiter")
}

fn pause_text(paused: bool) -> &'static str {
    if paused {
        "Reprendre les notifications"
    } else {
        "Mettre les notifications en pause"
    }
}

impl Desktop {
    /// Watch from now on. Without a core, there is nothing to watch.
    pub fn start(app: &AppHandle, core: Option<Arc<App>>) -> Arc<Self> {
        let (wake, woken) = channel();
        let desktop = Arc::new(Self {
            paused: AtomicBool::new(false),
            icon: Mutex::new(None),
            core,
            wake,
        });
        prepare();
        let (app, this) = (app.clone(), desktop.clone());
        thread::spawn(move || {
            this.place(&app);
            let mut wait = FIRST;
            loop {
                // Woken by a setting or a pause, or by the time.
                let _ = woken.recv_timeout(wait);
                wait = EVERY;
                this.place(&app);
                this.watch(&app);
            }
        });
        desktop
    }

    pub fn paused(&self) -> bool {
        self.paused.load(Ordering::Relaxed)
    }

    /// Apply the settings now.
    pub fn refresh(&self) {
        let _ = self.wake.send(());
    }

    /// Whether closing the window leaves the application running. Never without an icon that the
    /// desktop shows now: there would be no way back to it.
    pub fn stays(&self) -> bool {
        self.wants(|on| on.tray && on.background) && self.icon().is_some() && shows_icons()
    }

    fn wants(&self, choice: impl Fn(&spillway_ui_commands::Notifications) -> bool) -> bool {
        let settings = self.core.as_ref().and_then(|c| c.notifications().ok());
        settings.is_some_and(|on| choice(&on))
    }

    fn icon(&self) -> MutexGuard<'_, Option<Icon>> {
        self.icon.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Show or take away the icon, as chosen and as the desktop allows. When it can no longer be
    /// shown, a hidden window comes back.
    fn place(self: &Arc<Self>, app: &AppHandle) {
        let shown = self.wants(|on| on.tray) && shows_icons();
        let (this, handle) = (self.clone(), app.clone());
        // Icons and menus belong to the main thread.
        let _ = app.run_on_main_thread(move || {
            let present = this.icon().is_some();
            if shown && !present {
                // The library of the icons is loaded at run time on Linux, and panics when it is
                // not installed: the application then goes on without an icon.
                let built = catch_unwind(AssertUnwindSafe(|| this.build(&handle)));
                *this.icon() = built.ok().and_then(Result::ok);
            } else if !shown && present {
                this.icon().take();
                handle.remove_tray_by_id(ICON);
            }
            let hidden = || {
                let window = handle.get_webview_window("main");
                window.is_some_and(|w| matches!(w.is_visible(), Ok(false)))
            };
            if this.icon().is_none() && hidden() {
                open(&handle);
            }
        });
    }

    fn build(self: &Arc<Self>, app: &AppHandle) -> tauri::Result<Icon> {
        let name = concat!("Spillway ", env!("CARGO_PKG_VERSION"));
        let name = MenuItem::with_id(app, "name", name, false, None::<&str>)?;
        let state = MenuItem::with_id(app, "state", state_text(0, 0), false, None::<&str>)?;
        let show = MenuItem::with_id(app, "open", "Ouvrir Spillway", true, None::<&str>)?;
        let pause = pause_text(self.paused());
        let pause = MenuItem::with_id(app, "pause", pause, true, None::<&str>)?;
        let quit = MenuItem::with_id(app, "quit", "Quitter", true, None::<&str>)?;
        let line = PredefinedMenuItem::separator(app)?;
        let last = PredefinedMenuItem::separator(app)?;
        let menu = Menu::with_items(app, &[&name, &state, &line, &show, &pause, &last, &quit])?;
        let this = self.clone();
        let mut builder = TrayIconBuilder::with_id(ICON)
            .menu(&menu)
            .tooltip("Spillway")
            // On Windows, a click opens the window and the other button the menu.
            .show_menu_on_left_click(false)
            .on_menu_event(move |app, event| match event.id().as_ref() {
                "open" => open(app),
                "pause" => this.pause(),
                "quit" => app.exit(0),
                _ => {}
            })
            .on_tray_icon_event(|tray, event| {
                if let TrayIconEvent::Click {
                    button: MouseButton::Left,
                    button_state: MouseButtonState::Up,
                    ..
                } = event
                {
                    open(tray.app_handle());
                }
            });
        if let Some(icon) = app.default_window_icon() {
            builder = builder.icon(icon.clone());
        }
        builder.build(app)?;
        Ok(Icon { state, pause })
    }

    fn pause(&self) {
        let paused = !self.paused.fetch_xor(true, Ordering::Relaxed);
        if let Some(icon) = self.icon().as_ref() {
            let _ = icon.pause.set_text(pause_text(paused));
        }
    }

    fn watch(self: &Arc<Self>, app: &AppHandle) {
        let Some(core) = &self.core else { return };
        if !self.wants(|on| on.watching()) {
            return;
        }
        // An environment that does not answer is part of the answer; the rest is tried again.
        let Ok(Watched {
            alerts,
            running,
            waiting,
        }) = core.watch(self.paused())
        else {
            return;
        };
        for alert in alerts {
            // The notification stays in the window, whatever the system does with it.
            let _ = tell(&alert.title, &alert.body);
        }
        let this = self.clone();
        let _ = app.run_on_main_thread(move || {
            if let Some(icon) = this.icon().as_ref() {
                let _ = icon.state.set_text(state_text(running, waiting));
            }
        });
    }
}

/// Bring the window back, from the background too.
pub fn open(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.show();
        let _ = window.unminimize();
        let _ = window.set_focus();
    }
}

/// An alert of the system. The texts are the application's own (`spillway_ui_data::alerts`).
pub fn tell(title: &str, body: &str) -> Result<(), String> {
    let mut alert = Notification::new();
    alert.appname("Spillway").summary(title).body(body);
    #[cfg(windows)]
    alert.app_id(IDENTIFIER);
    alert.show().map(drop).map_err(|e| e.to_string())
}

/// Windows drops the alerts of an application it does not know. It is declared for this account
/// only: there is no installer to do it.
fn prepare() {
    #[cfg(windows)]
    {
        let account = winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER);
        let path = format!("Software\\Classes\\AppUserModelId\\{IDENTIFIER}");
        if let Ok((key, _)) = account.create_subkey(path) {
            let _ = key.set_value("DisplayName", &"Spillway");
        }
    }
}

/// Whether the desktop shows icons in a notification area. GNOME does not without an extension.
#[cfg(target_os = "linux")]
pub fn shows_icons() -> bool {
    use dbus::blocking::stdintf::org_freedesktop_dbus::Properties;
    use dbus::blocking::Connection;

    const WATCHER: &str = "org.kde.StatusNotifierWatcher";
    let Ok(session) = Connection::new_session() else {
        return false;
    };
    // Asked when the window closes: a desktop that does not answer must not hold it.
    let watcher = session.with_proxy(
        WATCHER,
        "/StatusNotifierWatcher",
        Duration::from_millis(500),
    );
    watcher
        .get(WATCHER, "IsStatusNotifierHostRegistered")
        .unwrap_or(false)
}

#[cfg(not(target_os = "linux"))]
pub fn shows_icons() -> bool {
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_menu_says_the_state_and_the_pause() {
        assert_eq!(state_text(0, 1), "0 tâche en cours · 1 à traiter");
        assert_eq!(state_text(2, 5), "2 tâches en cours · 5 à traiter");
        assert_ne!(pause_text(true), pause_text(false));
    }
}
