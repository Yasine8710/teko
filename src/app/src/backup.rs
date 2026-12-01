//! Settings > Privacy > Export and Import (#83). Export writes one JSON file to Documents and
//! shows it in Explorer; import reads the file the person picked (its text comes from the page),
//! shows what changes, and only then applies it. API keys are never in the file.

use tauri::{AppHandle, Manager};
use teko_core::backup::{self, BackupError, Preview};
use teko_core::settings::Settings;

use crate::{log, State};

fn current(app: &AppHandle) -> Settings {
    app.state::<State>()
        .0
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone()
}

fn read(text: &str) -> Result<backup::Backup, String> {
    backup::parse(text).map_err(|e| {
        match e {
            BackupError::NotTeko => "not_teko",
            BackupError::Newer => "newer",
        }
        .to_string()
    })
}

/// Writes the backup to `Documents\Teko backup <date>.json` and shows it in Explorer.
#[tauri::command]
pub fn backup_export(app: AppHandle) -> Result<String, String> {
    let lines = crate::memory::lines()?;
    let text = backup::export(&current(&app), &lines, env!("CARGO_PKG_VERSION"));
    // shortcut: plain %USERPROFILE%\Documents; a Documents folder moved elsewhere (OneDrive) is
    // not followed. Upgrade to SHGetKnownFolderPath if people report it.
    let dir = std::env::var_os("USERPROFILE")
        .map(|h| std::path::PathBuf::from(h).join("Documents"))
        .filter(|d| d.is_dir())
        .unwrap_or_else(std::env::temp_dir);
    let path = dir.join(format!("Teko backup {}.json", today()));
    std::fs::write(&path, text).map_err(|e| {
        log(&format!("backup write failed: {e}"));
        "write".to_string()
    })?;
    let _ = std::process::Command::new("explorer")
        .arg(format!("/select,{}", path.display()))
        .spawn();
    Ok(path.display().to_string())
}

/// What importing `text` would change. Err is a code: not_teko or newer.
#[tauri::command]
pub fn backup_preview(app: AppHandle, text: String) -> Result<Preview, String> {
    let b = read(&text)?;
    let have: Vec<String> = crate::memory::lines()?.into_iter().map(|l| l.text).collect();
    Ok(backup::preview(&current(&app), &have, &b))
}

/// Applies the backup: its settings through the normal save (shortcuts rebound, checks run),
/// then the memory lines this PC does not have.
#[tauri::command]
pub fn backup_import(
    app: AppHandle,
    state: tauri::State<State>,
    text: String,
) -> Result<Settings, String> {
    let b = read(&text)?;
    let next = backup::merged(&current(&app), &b);
    let saved = crate::commands::save_settings(app, state, next)?;
    let have: Vec<String> = crate::memory::lines()?.into_iter().map(|l| l.text).collect();
    crate::memory::add_lines(&backup::new_lines(&have, &b))?;
    Ok(saved)
}

fn today() -> String {
    let days = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() / 86_400) as i64;
    // Civil date from days since 1970-01-01 (Howard Hinnant's algorithm).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02}")
}

#[cfg(test)]
mod tests {
    #[test]
    fn today_is_a_plain_date() {
        let t = super::today();
        assert_eq!(t.len(), 10);
        assert!(t.starts_with("20") && &t[4..5] == "-" && &t[7..8] == "-");
    }
}
