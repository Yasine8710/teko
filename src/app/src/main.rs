#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::cell::RefCell;
use std::io::Write;
use std::sync::Mutex;
use tauri::menu::{CheckMenuItem, Menu, MenuItem, PredefinedMenuItem, Submenu};
use tauri::tray::TrayIconBuilder;
use tauri::Manager;
use teko_core::dock::dock_origin;
use teko_core::settings::{self, Corner, Settings};
use teko_pebble::window::{dpi_scale, on_display_change, primary_work_area, PebbleWindow};

const PEBBLE_DIP: f32 = 72.0;
const MARGIN_DIP: f32 = 20.0;
const CORNERS: [(&str, &str, Corner); 4] = [
    ("dock_tl", "Top left", Corner::TopLeft),
    ("dock_tr", "Top right", Corner::TopRight),
    ("dock_bl", "Bottom left", Corner::BottomLeft),
    ("dock_br", "Bottom right", Corner::BottomRight),
];

struct Pebble {
    win: PebbleWindow,
    img: Vec<u8>,
    size: u32,
}

thread_local! {
    // The HWND belongs to the main thread; setup, tray callbacks and the wndproc all run there.
    static PEBBLE: RefCell<Option<Pebble>> = const { RefCell::new(None) };
    static HANDLE: RefCell<Option<tauri::AppHandle>> = const { RefCell::new(None) };
}

struct State(Mutex<Settings>);

/// Release builds have no console: errors go to %APPDATA%\Teko\teko.log.
fn log(msg: &str) {
    let path = settings::default_path().with_file_name("teko.log");
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
    {
        let _ = writeln!(f, "{msg}");
    }
}

/// Re-renders for the current DPI, docks, then shows or hides. Pebble is shown only after a
/// successful paint.
fn apply(s: &Settings) {
    PEBBLE.with(|cell| {
        let Ok(mut slot) = cell.try_borrow_mut() else {
            return;
        };
        let Some(p) = slot.as_mut() else { return };
        let scale = dpi_scale(&p.win);
        let size = (PEBBLE_DIP * scale).round() as u32;
        if size != p.size {
            match teko_pebble::render::render_bgra(teko_pebble::PEBBLE_SVG, size) {
                Ok(img) => (p.img, p.size) = (img, size),
                Err(e) => log(&format!("pebble render failed: {e}")),
            }
        }
        let margin = (MARGIN_DIP * scale).round() as i32;
        let (x, y) = dock_origin(primary_work_area(), s.dock, p.size as i32, margin);
        match p.win.paint(&p.img, p.size, x, y) {
            Ok(()) if s.show_pebble => p.win.show(),
            Ok(()) => p.win.hide(),
            Err(e) => {
                log(&format!("pebble paint failed: {e}"));
                p.win.hide();
            }
        }
    });
}

fn main() {
    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|_app, _args, _cwd| {
            // A second launch just exits; the running Teko keeps its tray and Pebble.
        }))
        .setup(|app| {
            if std::env::var_os("APPDATA").is_none_or(|v| v.is_empty()) {
                log(&format!(
                    "APPDATA missing, using {}",
                    settings::default_path().display()
                ));
            }
            let s = settings::load(&settings::default_path());

            match PebbleWindow::new() {
                Ok(win) => {
                    PEBBLE.with(|c| {
                        *c.borrow_mut() = Some(Pebble {
                            win,
                            img: Vec::new(),
                            size: 0, // forces the first render in apply()
                        })
                    });
                    apply(&s);
                }
                Err(e) => log(&format!("pebble unavailable: {e}")), // tray still works
            }
            let handle = app.handle().clone();
            HANDLE.with(|h| *h.borrow_mut() = Some(handle));
            on_display_change(|| {
                HANDLE.with(|h| {
                    // try_state: a display change can arrive before State is managed.
                    if let Some(state) = h.borrow().as_ref().and_then(|a| a.try_state::<State>()) {
                        let s = state.0.lock().unwrap_or_else(|e| e.into_inner()).clone();
                        apply(&s);
                    }
                })
            });

            let show = CheckMenuItem::with_id(
                app,
                "show",
                "Show Pebble",
                true,
                s.show_pebble,
                None::<&str>,
            )?;
            let corner_items: Vec<CheckMenuItem<_>> = CORNERS
                .iter()
                .map(|(id, label, c)| {
                    CheckMenuItem::with_id(app, *id, *label, true, s.dock == *c, None::<&str>)
                })
                .collect::<Result<_, _>>()?;
            let corner_refs: Vec<&dyn tauri::menu::IsMenuItem<_>> = corner_items
                .iter()
                .map(|i| i as &dyn tauri::menu::IsMenuItem<_>)
                .collect();
            let dock = Submenu::with_items(app, "Pebble position", true, &corner_refs)?;
            let quit = MenuItem::with_id(app, "quit", "Quit Teko", true, None::<&str>)?;
            let sep = PredefinedMenuItem::separator(app)?;
            let menu = Menu::with_items(app, &[&show, &dock, &sep, &quit])?;

            app.manage(State(Mutex::new(s)));

            TrayIconBuilder::with_id("teko")
                .icon(
                    app.default_window_icon()
                        .cloned()
                        .expect("icon set in tauri.conf.json"),
                )
                .tooltip("Teko")
                .menu(&menu)
                .show_menu_on_left_click(true)
                .on_menu_event(move |app, ev| {
                    let id = ev.id().as_ref();
                    if id == "quit" {
                        app.exit(0);
                        return;
                    }
                    let state = app.state::<State>();
                    let mut s = state.0.lock().unwrap_or_else(|e| e.into_inner());
                    if id == "show" {
                        s.show_pebble = !s.show_pebble;
                        let _ = show.set_checked(s.show_pebble);
                    } else if let Some((_, _, c)) = CORNERS.iter().find(|(cid, _, _)| *cid == id) {
                        s.dock = *c;
                        for (item, (_, _, ic)) in corner_items.iter().zip(CORNERS.iter()) {
                            let _ = item.set_checked(ic == c);
                        }
                    } else {
                        return;
                    }
                    let snapshot = s.clone();
                    drop(s); // apply() may re-enter via the display hook; never hold the lock there
                    apply(&snapshot);
                    if let Err(e) = settings::save(&settings::default_path(), &snapshot) {
                        log(&format!("settings save failed: {e}"));
                    }
                })
                .build(app)?;
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("error while running Teko");
}
