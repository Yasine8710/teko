//! Saved routines (#124): the last job Ask finished can be saved by name, run again, deleted,
//! listed or scheduled (through a reminder). Kept in `%APPDATA%\Teko\routines.json`.

use crate::log;
use std::sync::Mutex;
use tauri::AppHandle;
use teko_core::command::RoutineAction;
use teko_core::routine::{self, Routine};

/// The last Ask job that reached its goal: (request, steps).
static LAST: Mutex<Option<(String, Vec<String>)>> = Mutex::new(None);
static FILE: Mutex<()> = Mutex::new(());

fn path() -> std::path::PathBuf {
    teko_core::settings::default_path().with_file_name("routines.json")
}

fn load() -> Vec<Routine> {
    std::fs::read_to_string(path())
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default()
}

fn store(list: &[Routine]) -> Result<(), String> {
    let p = path();
    let tmp = p.with_extension("json.tmp");
    let text = serde_json::to_string_pretty(list).map_err(|e| e.to_string())?;
    std::fs::write(&tmp, text)
        .and_then(|_| std::fs::rename(&tmp, &p))
        .map_err(|e| format!("Teko couldn't save the routine: {e}"))
}

/// Called by Ask when a job reached its goal.
pub fn remember(goal: &str, steps: Vec<String>) {
    *LAST.lock().unwrap_or_else(|e| e.into_inner()) = Some((goal.to_string(), steps));
}

/// Runs a saved routine through Ask (Free), in the window in front now.
pub fn run(app: &AppHandle, name: &str) -> Result<String, String> {
    let list = load();
    let r =
        routine::find(&list, name).ok_or_else(|| format!("I have no routine called {name}."))?;
    log("routine: running a saved routine");
    crate::guide::begin_free(
        app,
        teko_win::foreground::get(),
        routine::goal_with_hint(r),
        0,
    );
    Ok(format!("Running {}", r.name))
}

/// The voice command's `routine` step.
pub fn step(
    app: &AppHandle,
    action: RoutineAction,
    name: &str,
    at: Option<&str>,
    daily: bool,
) -> Result<String, String> {
    let _g = FILE.lock().unwrap_or_else(|e| e.into_inner());
    let mut list = load();
    match action {
        RoutineAction::Save => {
            let (goal, steps) = LAST
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .clone()
                .ok_or("Ask hasn't finished a job yet. Ask Teko to do it once, then save it.")?;
            routine::save(&mut list, name, &goal, &steps)?;
            store(&list)?;
            Ok(format!(
                "Saved as {}. Say \"do {}\" to run it.",
                name.trim(),
                name.trim()
            ))
        }
        RoutineAction::Run => {
            drop(_g);
            run(app, name)
        }
        RoutineAction::Delete => {
            let found = routine::find(&list, name)
                .map(|r| r.name.clone())
                .ok_or_else(|| format!("I have no routine called {name}."))?;
            list.retain(|r| r.name != found);
            store(&list)?;
            Ok(format!("Deleted {found}"))
        }
        RoutineAction::List => Ok(if list.is_empty() {
            "No routines yet. After Ask does a job, say \"save that as ...\".".into()
        } else {
            format!(
                "Your routines: {}",
                list.iter()
                    .map(|r| r.name.as_str())
                    .collect::<Vec<_>>()
                    .join(", ")
            )
        }),
        RoutineAction::Schedule => {
            let found = routine::find(&list, name)
                .map(|r| r.name.clone())
                .ok_or_else(|| format!("I have no routine called {name}."))?;
            drop(_g);
            crate::remind::add_routine(app, &found, at.unwrap_or(""), daily)
        }
    }
}
