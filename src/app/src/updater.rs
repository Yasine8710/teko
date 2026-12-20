//! Updates from Teko's GitHub releases (spec section 6): a check soon after start and every 6 h,
//! a notification and a tray item when one is found, and nothing installs until that item is
//! clicked. While the releases are not public the check fails quietly (only logged).

use crate::log;
use std::sync::Mutex;
use std::time::Duration;
use tauri::menu::MenuItem;
use tauri::{AppHandle, Manager};
use tauri_plugin_notification::NotificationExt;
use tauri_plugin_updater::{Update, UpdaterExt};

const FIRST_CHECK: Duration = Duration::from_secs(60);
const EVERY: Duration = Duration::from_secs(6 * 60 * 60);
/// The tray item's label while no update is waiting.
pub fn check_label() -> String {
    teko_core::i18n::t("eng.update.check")
}

/// The tray item that checks, then offers the found version.
pub struct UpdateItem(pub MenuItem<tauri::Wry>);

static FOUND: Mutex<Option<Update>> = Mutex::new(None);

pub fn start(app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(FIRST_CHECK).await;
        loop {
            check(&app, false).await;
            tokio::time::sleep(EVERY).await;
        }
    });
}

/// Tray click: installs the update already found, else checks now and says the result.
pub fn on_click(app: &AppHandle) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let found = FOUND.lock().unwrap_or_else(|e| e.into_inner()).take();
        match found {
            Some(u) => install(&app, u).await,
            None => check(&app, true).await,
        }
    });
}

async fn check(app: &AppHandle, asked: bool) {
    let result = match app.updater() {
        Ok(u) => u.check().await,
        Err(e) => Err(e),
    };
    match result {
        Ok(Some(u)) => {
            let version = u.version.clone();
            let offer = teko_core::i18n::tf("eng.update.offer", &[("version", &version)]);
            set_item(app, &offer, true);
            let before = FOUND
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .replace(u)
                .map(|old| old.version);
            if asked || before.as_deref() != Some(version.as_str()) {
                notify(
                    app,
                    &teko_core::i18n::tf(
                        "eng.update.ready",
                        &[("version", &version), ("offer", &offer)],
                    ),
                );
            }
        }
        Ok(None) if asked => notify(app, &teko_core::i18n::t("eng.update.current")),
        Ok(None) => {}
        Err(e) => {
            log(&format!("update check failed: {e}"));
            if asked {
                notify(app, &teko_core::i18n::t("eng.update.check_failed"));
            }
        }
    }
}

/// The portable zip of `version` on the release page (asset made by scripts/portable_zip.py).
pub fn portable_url(version: &str) -> String {
    format!("https://github.com/Yasine8710/teko/releases/download/v{version}/Teko-Portable-{version}.zip")
}

async fn install(app: &AppHandle, u: Update) {
    // A portable copy is not installed: the installer would put a second Teko in Program Files.
    // It downloads the new zip instead; the person unzips it over this folder.
    if teko_core::settings::portable_dir().is_some() {
        if let Err(e) = teko_win::control::open_web(&portable_url(&u.version)) {
            log(&format!("portable update link failed: {e}"));
            notify(app, &teko_core::i18n::t("eng.update.failed"));
        }
        *FOUND.lock().unwrap_or_else(|e| e.into_inner()) = Some(u);
        return;
    }
    set_item(app, "Updating Teko…", false);
    // On Windows the installer closes Teko itself; restart covers the other case.
    match u.download_and_install(|_, _| {}, || {}).await {
        Ok(()) => app.restart(),
        Err(e) => {
            log(&format!("update install failed: {e}"));
            notify(app, &teko_core::i18n::t("eng.update.failed"));
            set_item(
                app,
                &teko_core::i18n::tf("eng.update.offer", &[("version", &u.version)]),
                true,
            );
            *FOUND.lock().unwrap_or_else(|e| e.into_inner()) = Some(u);
        }
    }
}

fn set_item(app: &AppHandle, label: &str, enabled: bool) {
    if let Some(item) = app.try_state::<UpdateItem>() {
        let _ = item.0.set_text(label);
        let _ = item.0.set_enabled(enabled);
    }
}

fn notify(app: &AppHandle, body: &str) {
    let _ = app.notification().builder().title("Teko").body(body).show();
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_portable_copy_is_offered_the_zip_of_the_new_version() {
        assert_eq!(
            super::portable_url("0.65.0"),
            "https://github.com/Yasine8710/teko/releases/download/v0.65.0/Teko-Portable-0.65.0.zip"
        );
    }
}
