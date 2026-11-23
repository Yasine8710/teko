#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::sync::Mutex;
use tauri::menu::{CheckMenuItem, Menu, MenuItem, PredefinedMenuItem, Submenu};
use tauri::tray::TrayIconBuilder;
use tauri::Manager;
use teko_core::dock::dock_origin;
use teko_core::settings::{self, Corner, Settings};
use teko_pebble::window::{dpi_scale, primary_work_area, PebbleWindow};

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

/// Main-thread-only state. Tauri runs setup and tray callbacks on the main thread, so the
/// HWND inside never crosses threads; the wrapper only lets the state live in `manage`.
struct State(Mutex<(Settings, Option<SendPebble>)>);
struct SendPebble(Pebble);
// SAFETY: only touched from tray/setup callbacks, which Tauri runs on the main thread.
unsafe impl Send for SendPebble {}

fn place(p: &Pebble, corner: Corner) {
    let margin = (MARGIN_DIP * dpi_scale()).round() as i32;
    let (x, y) = dock_origin(primary_work_area(), corner, p.size as i32, margin);
    if let Err(e) = p.win.paint(&p.img, p.size, x, y) {
        eprintln!("pebble paint failed: {e}");
    }
}

fn apply(s: &Settings, p: &Pebble) {
    place(p, s.dock);
    if s.show_pebble {
        p.win.show()
    } else {
        p.win.hide()
    }
}

fn main() {
    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|_app, _args, _cwd| {
            // A second launch just exits; the running Teko keeps its tray and Pebble.
        }))
        .setup(|app| {
            let path = settings::default_path();
            let s = settings::load(&path);

            let size = (PEBBLE_DIP * dpi_scale()).round() as u32;
            let pebble = match teko_pebble::render::render_bgra(teko_pebble::PEBBLE_SVG, size)
                .map_err(|e| e.to_string())
                .and_then(|img| {
                    PebbleWindow::new()
                        .map(|win| Pebble { win, img, size })
                        .map_err(|e| e.to_string())
                }) {
                Ok(p) => {
                    apply(&s, &p);
                    Some(SendPebble(p))
                }
                Err(e) => {
                    eprintln!("pebble unavailable: {e}"); // tray still works
                    None
                }
            };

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

            app.manage(State(Mutex::new((s, pebble))));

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
                    let mut guard = state.0.lock().unwrap();
                    let (s, p) = &mut *guard;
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
                    if let Some(SendPebble(p)) = p {
                        apply(s, p);
                    }
                    if let Err(e) = settings::save(&settings::default_path(), s) {
                        eprintln!("settings save failed: {e}");
                    }
                })
                .build(app)?;
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("error while running Teko");
}
