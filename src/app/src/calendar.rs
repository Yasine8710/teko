//! The person's calendar for Conversations (#149): a private iCal address kept in Credential
//! Manager, read at most every 10 minutes, turned into busy times (`teko_core::calendar`) for
//! the AI when someone asks whether the person is free.

use crate::log;
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use teko_core::calendar;
use teko_win::keys;

/// The Credential Manager entry for the calendar address (it is a secret: it reads the calendar).
const ENTRY: &str = "calendar";
const FRESH: Duration = Duration::from_secs(600);
const MAX_BYTES: usize = 5 << 20;
const DAYS: i64 = 7;

/// The last calendar read: when, and the file.
static CACHE: Mutex<Option<(Instant, String)>> = Mutex::new(None);

fn url() -> Option<String> {
    keys::get(keys::SERVICE, ENTRY).ok().flatten()
}

/// Local time now as local seconds, and the PC's offset from UTC in seconds.
fn now_local() -> (i64, i64) {
    let utc = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64);
    let local_sod = teko_win::control::local_seconds_of_day();
    // shortcut: assumes an offset within +-12 h (wrong for UTC+13/+14); read the zone if needed.
    let offset = (local_sod - utc.rem_euclid(86_400) + 43_200).rem_euclid(86_400) - 43_200;
    (utc + offset, offset)
}

fn fetch(url: &str) -> Result<String, String> {
    let (text, _) =
        tauri::async_runtime::block_on(teko_ai::get_text(url, MAX_BYTES, Duration::from_secs(20)))
            .map_err(|e| format!("{e:?}"))?;
    if !text.contains("BEGIN:VCALENDAR") {
        return Err("not a calendar file".into());
    }
    Ok(text)
}

/// The calendar file, fresh within 10 minutes; an older copy when the address can't be read.
fn file() -> Option<String> {
    let u = url()?;
    let old = CACHE.lock().unwrap_or_else(|e| e.into_inner()).clone();
    if let Some((at, text)) = &old {
        if at.elapsed() < FRESH {
            return Some(text.clone());
        }
    }
    match fetch(&u) {
        Ok(text) => {
            *CACHE.lock().unwrap_or_else(|e| e.into_inner()) = Some((Instant::now(), text.clone()));
            Some(text)
        }
        Err(e) => {
            log(&format!("calendar: read failed: {e}"));
            old.map(|(_, t)| t)
        }
    }
}

/// What the AI is told about the person's week; empty without a calendar.
pub fn for_ai() -> String {
    let Some(text) = file() else {
        return String::new();
    };
    let (now, offset) = now_local();
    let busy = calendar::busy(&text, offset, now, now + DAYS * 86_400);
    calendar::for_ai(&busy, now, DAYS)
}

#[tauri::command]
pub fn cal_status() -> bool {
    url().is_some()
}

/// Reads the address once to check it, saves it, and returns how many busy times the coming
/// week has.
#[tauri::command]
pub async fn cal_set(url: String) -> Result<usize, String> {
    let u = calendar::ics_url(&url)
        .ok_or("Paste the calendar's private address: it starts with https:// or webcal://.")?;
    let text = tauri::async_runtime::spawn_blocking({
        let u = u.clone();
        move || fetch(&u)
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| {
        log(&format!("calendar: check failed: {e}"));
        "Teko couldn't read a calendar at that address. Copy the private iCal (.ics) address again."
            .to_string()
    })?;
    keys::set(keys::SERVICE, ENTRY, &u)
        .map_err(|_| "Windows could not save the calendar address.".to_string())?;
    let (now, offset) = now_local();
    let n = calendar::busy(&text, offset, now, now + DAYS * 86_400).len();
    *CACHE.lock().unwrap_or_else(|e| e.into_inner()) = Some((Instant::now(), text));
    log("calendar: linked");
    Ok(n)
}

#[tauri::command]
pub fn cal_forget() -> Result<(), String> {
    *CACHE.lock().unwrap_or_else(|e| e.into_inner()) = None;
    keys::delete(keys::SERVICE, ENTRY)
        .map_err(|_| "Windows could not remove the calendar address.".to_string())
}
