#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod about;
mod agent;
mod along;
mod backup;
mod brook;
mod bubble;
mod chat;
mod cheatsheet;
mod cliphist;
mod commands;
mod crash;
mod dictate;
mod drop;
mod finder;
mod focus;
mod guide;
#[cfg(test)]
mod i18n_audit;
mod local_voice;
mod lock;
#[cfg(test)]
mod log_audit;
#[cfg(test)]
mod main_thread_audit;
mod meeting;
mod memory;
mod onboarding;
mod pebble;
mod read_aloud;
mod reap;
mod remind;
mod routine;
mod screen_tools;
mod serve;
mod settings_win;
mod sfx;
mod shortcut;
mod updater;
mod usage;
mod voice;
mod watchdog;
mod whatsnew;

use std::cell::RefCell;
use std::io::Write;
use std::sync::Mutex;
use tauri::menu::{CheckMenuItem, Menu, MenuItem, PredefinedMenuItem, Submenu};
use tauri::tray::TrayIconBuilder;
use tauri::Manager;
use teko_core::settings::{self, Corner, Settings};
use teko_pebble::window::on_display_change;

const CORNERS: [(&str, &str, Corner); 4] = [
    ("dock_tl", "eng.tray.top_left", Corner::TopLeft),
    ("dock_tr", "eng.tray.top_right", Corner::TopRight),
    ("dock_bl", "eng.tray.bottom_left", Corner::BottomLeft),
    ("dock_br", "eng.tray.bottom_right", Corner::BottomRight),
];

thread_local! {
    static HANDLE: RefCell<Option<tauri::AppHandle>> = const { RefCell::new(None) };
}

struct State(Mutex<Settings>);

/// The tray's check marks, kept so the settings window can bring them back in line.
struct TrayItems {
    show: CheckMenuItem<tauri::Wry>,
    corners: Vec<CheckMenuItem<tauri::Wry>>,
}

/// Makes the tray check marks match `s`. Called after any change, from the tray or the window.
pub(crate) fn sync_tray(app: &tauri::AppHandle, s: &Settings) {
    let Some(items) = app.try_state::<TrayItems>() else {
        return;
    };
    let _ = items.show.set_checked(s.show_pebble);
    for (item, (_, _, c)) in items.corners.iter().zip(CORNERS.iter()) {
        let _ = item.set_checked(*c == s.dock);
    }
}

/// Conversations, Catch-up, the calendar and the Telegram link were removed in 0.55.0. What they
/// left behind (signed-in web profiles, the conversation log, the bot token and calendar
/// address) is deleted, so none of it stays on the PC.
fn forget_conversations() {
    let dir = settings::default_path().with_file_name("convo");
    if dir.exists() {
        if let Err(e) = std::fs::remove_dir_all(&dir) {
            log(&format!("old conversations folder not removed: {e}"));
        }
    }
    let _ = std::fs::remove_file(settings::default_path().with_file_name("conversations.json"));
    for entry in ["telegram", "calendar"] {
        let _ = teko_win::keys::delete(teko_win::keys::SERVICE, entry);
    }
}

/// Release builds have no console: errors go to %APPDATA%\Teko\teko.log.
pub(crate) fn log(msg: &str) {
    if cfg!(test) {
        return; // unit tests must not fill the real log with made-up events
    }
    // One writer at a time and one write per line: threads never mix their lines.
    static LOCK: Mutex<()> = Mutex::new(());
    let _one = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let path = settings::default_path().with_file_name("teko.log");
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    // Kept small: the newest ~1 MB, the one before it in teko.log.1.
    if std::fs::metadata(&path).is_ok_and(|m| m.len() > LOG_MAX) {
        let _ = std::fs::rename(&path, path.with_extension("log.1"));
    }
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
    {
        let line = format!("{} {} {msg}\n", teko_core::usage::today_utc(), clock_utc());
        let _ = f.write_all(line.as_bytes());
    }
}

const LOG_MAX: u64 = 1024 * 1024;

/// "13:05:09Z": the time of day in UTC, so a freeze in the log can be matched to what was done.
fn clock_utc() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
        % 86_400;
    format!("{:02}:{:02}:{:02}Z", secs / 3600, secs / 60 % 60, secs % 60)
}

/// Someone started Teko again: show them the running one instead of a silent nothing.
fn second_launch(app: &tauri::AppHandle) {
    if let Some(w) = app.get_webview_window("onboarding") {
        let _ = w.show();
        let _ = w.set_focus();
    } else {
        settings_win::open(app);
    }
}

fn main() {
    // The freeze watchdog starts a copy of Teko only to dump the frozen one: no app, no window.
    if let Some(code) = teko_win::hang::helper_main(std::env::args()) {
        std::process::exit(code);
    }
    crash::install_hook();
    // A portable copy (#267) keeps the WebView's data beside it too, not in LOCALAPPDATA.
    if let Some(dir) = settings::portable_dir() {
        std::env::set_var("WEBVIEW2_USER_DATA_FOLDER", dir.join("webview"));
    }
    tauri::Builder::default()
        .on_permission_request(lock::deny_permission)
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            // A second launch opens Settings in the running Teko (onboarding first if it is open).
            second_launch(app);
        }))
        .invoke_handler(tauri::generate_handler![
            about::about_version,
            about::feedback_send,
            usage::usage_today,
            cheatsheet::sheet_rows,
            cliphist::clip_search,
            cliphist::clip_copy,
            cliphist::clip_wipe,
            backup::backup_export,
            backup::backup_preview,
            backup::backup_import,
            whatsnew::whatsnew_version,
            whatsnew::whatsnew_close,
            local_voice::local_voice_state,
            local_voice::local_voice_install,
            local_voice::local_voice_remove,
            along::along_state,
            drop::drop_scene,
            drop::drop_close,
            drop::drop_look,
            drop::drop_mood,
            drop::drop_info,
            drop::drop_picks,
            drop::drop_run,
            drop::drop_undo,
            drop::drop_copy,
            about::replay_tutorial,
            about::open_chat_thread,
            commands::actions_info,
            commands::set_key,
            commands::has_key,
            commands::delete_key,
            commands::validate_key,
            commands::provider_models,
            commands::ollama_pull,
            commands::ollama_pull_cancel,
            commands::get_settings,
            screen_tools::screen_pick,
            screen_tools::screen_shot,
            screen_tools::region_done,
            screen_tools::region_cancel,
            commands::get_autostart,
            commands::set_autostart,
            commands::search_languages,
            commands::save_settings,
            commands::check_pc,
            crash::crash_pending,
            crash::crash_send,
            crash::crash_discard,
            voice::list_mics,
            read_aloud::list_voices,
            read_aloud::preview_speech,
            read_aloud::stop_speech,
            onboarding::practice_run,
            onboarding::finish_onboarding,
            onboarding::open_target,
            bubble::bubble_state,
            bubble::bubble_resize,
            bubble::bubble_menu_room,
            bubble::bubble_menu_place,
            read_aloud::provider_voices,
            agent::agent_start,
            brook::brook_state,
            brook::brook_add,
            brook::brook_later,
            brook::brook_accept,
            brook::brook_pause,
            brook::brook_resume,
            brook::brook_cancel,
            brook::brook_reveal,
            brook::brook_resize,
            brook::brook_close,
            brook::brook_take_open,
            finder::finder_open,
            finder::finder_close,
            finder::finder_search,
            finder::finder_act,
            guide::guide_state,
            guide::guide_stop,
            guide::guide_choice,
            guide::guide_confirm,
            guide::guide_start,
            agent::agent_place,
            agent::agent_state,
            agent::agent_decide,
            agent::agent_cancel,
            agent::agent_undo,
            pebble::pebble_play,
            pebble::life_presets,
            pebble::mascot_previews,
            sfx::sfx,
            sfx::sfx_preview,
            bubble::bubble_close,
            bubble::copy_text,
            bubble::open_settings,
            bubble::run_action,
            bubble::bubble_replace,
            bubble::continue_in_chat,
            chat::chat_initial,
            chat::chat_threads,
            chat::chat_open,
            chat::chat_search,
            chat::chat_rename,
            chat::chat_delete,
            chat::chat_wipe,
            chat::chat_set_model,
            chat::chat_stop,
            chat::chat_send,
            chat::chat_screenshot,
            chat::chat_read_file,
            chat::chat_rec_start,
            chat::chat_rec_stop,
            chat::chat_rec_cancel,
            chat::chat_mascot,
            chat::chat_grow,
            chat::chat_take_ask,
            memory::memory_list,
            memory::memory_add,
            memory::memory_update,
            memory::memory_enable,
            memory::memory_delete,
            meeting::meeting_elapsed,
            meeting::meeting_stop,
            focus::focus_elapsed,
            focus::focus_stop,
            remind::remind_list,
            remind::remind_delete,
            memory::memory_wipe,
            chat::chat_close
        ])
        .setup(|app| {
            teko_win::sfx::warm();
            if std::env::var_os("APPDATA").is_none_or(|v| v.is_empty()) {
                log(&format!(
                    "APPDATA missing, using {}",
                    settings::default_path().display()
                ));
            }
            let mut s = settings::load(&settings::default_path());
            // Messages written in Rust follow the chosen language (#170).
            teko_core::i18n::set_lang(&s.ui_lang);
            // A used-up quota says when it comes back in local time (#191).
            teko_ai::quota::set_local_clock(teko_win::control::local_seconds_of_day);
            let version = env!("CARGO_PKG_VERSION");
            let whats_new = s.whats_new_due(version);
            if s.last_version != version {
                s.last_version = version.into();
                if let Err(e) = settings::save(&settings::default_path(), &s) {
                    log(&format!("settings save failed: {e}"));
                }
            }

            pebble::init(&s);
            watchdog::start(app.handle().clone());
            let handle = app.handle().clone();
            HANDLE.with(|h| *h.borrow_mut() = Some(handle));
            on_display_change(|| {
                HANDLE.with(|h| {
                    // try_state: a display change can arrive before State is managed.
                    if let Some(state) = h.borrow().as_ref().and_then(|a| a.try_state::<State>()) {
                        let s = state.0.lock().unwrap_or_else(|e| e.into_inner()).clone();
                        pebble::apply(&s);
                    }
                })
            });

            let show = CheckMenuItem::with_id(
                app,
                "show",
                teko_core::i18n::t("eng.tray.show"),
                true,
                s.show_pebble,
                None::<&str>,
            )?;
            let corner_items: Vec<CheckMenuItem<_>> = CORNERS
                .iter()
                .map(|(id, label, c)| {
                    CheckMenuItem::with_id(
                        app,
                        *id,
                        teko_core::i18n::t(label),
                        true,
                        s.dock == *c,
                        None::<&str>,
                    )
                })
                .collect::<Result<_, _>>()?;
            let corner_refs: Vec<&dyn tauri::menu::IsMenuItem<_>> = corner_items
                .iter()
                .map(|i| i as &dyn tauri::menu::IsMenuItem<_>)
                .collect();
            let dock = Submenu::with_items(
                app,
                teko_core::i18n::t("eng.tray.position"),
                true,
                &corner_refs,
            )?;
            let talk = MenuItem::with_id(
                app,
                "chat",
                teko_core::i18n::t("eng.tray.chat"),
                true,
                None::<&str>,
            )?;
            let prefs = MenuItem::with_id(
                app,
                "settings",
                teko_core::i18n::t("eng.tray.settings"),
                true,
                None::<&str>,
            )?;
            let tour = MenuItem::with_id(
                app,
                "tutorial",
                teko_core::i18n::t("eng.tray.tutorial"),
                true,
                None::<&str>,
            )?;
            let feedback = MenuItem::with_id(
                app,
                "feedback",
                teko_core::i18n::t("eng.tray.feedback"),
                true,
                None::<&str>,
            )?;
            let update =
                MenuItem::with_id(app, "update", updater::check_label(), true, None::<&str>)?;
            let quit = MenuItem::with_id(
                app,
                "quit",
                teko_core::i18n::t("eng.tray.quit"),
                true,
                None::<&str>,
            )?;
            let sep = PredefinedMenuItem::separator(app)?;
            let menu = Menu::with_items(
                app,
                &[
                    &talk, &show, &dock, &prefs, &tour, &feedback, &update, &sep, &quit,
                ],
            )?;
            app.manage(updater::UpdateItem(update));
            updater::start(app.handle().clone());

            app.manage(chat::ChatState::default());
            app.manage(TrayItems {
                show: show.clone(),
                corners: corner_items.clone(),
            });
            let first_run = !s.onboarded;
            crash::set_enabled(s.crash_reports);
            drop::start(app.handle(), &s);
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
                    if id == "chat" {
                        chat::open_window(app);
                        return;
                    }
                    if id == "settings" {
                        settings_win::open(app);
                        return;
                    }
                    if id == "tutorial" {
                        onboarding::open(app);
                        return;
                    }
                    if id == "feedback" {
                        let _ = about::feedback_send();
                        return;
                    }
                    if id == "update" {
                        updater::on_click(app);
                        return;
                    }
                    let state = app.state::<State>();
                    let mut s = state.0.lock().unwrap_or_else(|e| e.into_inner());
                    if id == "show" {
                        s.show_pebble = !s.show_pebble;
                    } else if let Some((_, _, c)) = CORNERS.iter().find(|(cid, _, _)| *cid == id) {
                        s.dock = *c;
                    } else {
                        return;
                    }
                    let snapshot = s.clone();
                    drop(s); // apply() may re-enter via the display hook; never hold the lock there
                    sync_tray(app, &snapshot);
                    pebble::apply(&snapshot);
                    if let Err(e) = settings::save(&settings::default_path(), &snapshot) {
                        log(&format!("settings save failed: {e}"));
                    }
                })
                .build(app)?;
            shortcut::init(
                app.handle(),
                &app.state::<State>()
                    .0
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .clone(),
            ); // after the tray: a conflict sets its tooltip
               // Do it for me notices the person's own hand on the mouse through this hook.
            if let Err(e) = teko_win::mouse::start() {
                log(&format!("mouse hook failed: {e}"));
            }
            let now = app
                .state::<State>()
                .0
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .clone();
            commands::apply_right_hold(app.handle(), &now);
            if first_run {
                onboarding::open(app.handle());
            } else if whats_new {
                whatsnew::open(app.handle());
            }
            crash::offer_if_pending(app.handle());
            usage::init(app.handle());
            cheatsheet::start(app.handle());
            std::thread::spawn(forget_conversations);
            cliphist::start(app.handle());
            remind::start(app.handle());
            reap::start(app.handle());
            brook::watch_clipboard(app.handle());
            pebble::watch(app.handle());
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("error while building Teko")
        .run(|_, event| {
            // Teko lives in the tray: closing its last window (Settings, or a hidden one let go
            // by `reap`) must not quit it. Only Quit, which passes an exit code, ends it.
            match event {
                tauri::RunEvent::ExitRequested {
                    code: None, api, ..
                } => api.prevent_exit(),
                // Free the RAM/VRAM of the Ollama models Teko loaded, and stop the server Teko
                // started (#261, #262). Capped so Quit never hangs.
                tauri::RunEvent::Exit => tauri::async_runtime::block_on(async {
                    let quit = teko_ai::ollama::on_quit();
                    let _ = tokio::time::timeout(std::time::Duration::from_secs(3), quit).await;
                }),
                _ => {}
            }
        });
}
