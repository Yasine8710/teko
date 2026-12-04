//! Teko's own windows for the chat apps of conversation takeover (WhatsApp, Instagram,
//! Messenger and Telegram web). Each runs in one WebView2 profile of its own
//! (`%APPDATA%\Teko\convo`), apart from Teko's pages and from the person's browser, so it keeps
//! working while the person watches a fullscreen video: Teko never touches their pointer,
//! keyboard or browser. The windows sit off screen while they work (a hidden page is slowed
//! down by Chromium) and come on screen only to sign in. The remote pages get no Tauri IPC:
//! Teko reads and acts on them only through `eval_json` (WebView2 ExecuteScript).

use crate::{log, State};
use serde::Serialize;
use serde_json::Value;
use std::sync::mpsc;
use std::time::{Duration, Instant};
use tauri::{
    AppHandle, Manager, PhysicalPosition, WebviewUrl, WebviewWindow, WebviewWindowBuilder,
    WindowEvent,
};
use teko_core::convo::{self, App};

/// Chromium slows hidden, off-screen and covered pages down; these keep the chat apps live.
const ARGS: &str = "--disable-background-timer-throttling --disable-renderer-backgrounding \
--disable-backgrounding-occluded-windows --disable-features=CalculateNativeWinOcclusion";
/// Where a working window waits: far off every screen, but still "visible" to the page.
const AWAY: (i32, i32) = (-32000, -32000);
/// A working window's size: the apps lay out their chat list and chat side by side.
const SIZE: (f64, f64) = (1200.0, 820.0);
/// How long one script may take before the page counts as stuck.
const EVAL_WAIT: Duration = Duration::from_secs(10);
/// How long a voice note or photo may take to load and convert in the page.
const MEDIA_WAIT: Duration = Duration::from_secs(25);
/// How long a typed message may take to leave the box, and the time between two presses.
const SEND_WAIT: Duration = Duration::from_secs(4);
const PRESS_GAP: Duration = Duration::from_millis(400);

/// The flags, plus a debugging port when a developer sets TEKO_CONVO_DEBUG_PORT (to look at an
/// app's page while fixing its adapter). Never set on a person's PC.
fn browser_args() -> String {
    match std::env::var("TEKO_CONVO_DEBUG_PORT") {
        Ok(p) if p.parse::<u16>().is_ok() => format!("{ARGS} --remote-debugging-port={p}"),
        _ => ARGS.to_string(),
    }
}

fn label(id: &str) -> String {
    format!("convo-{id}")
}

fn profile() -> std::path::PathBuf {
    teko_core::settings::default_path()
        .parent()
        .map_or_else(|| "convo".into(), |p| p.join("convo"))
}

/// The hosts each app's window may navigate to (its own and its sign-in pages).
fn allowed_host(app: &App, host: &str) -> bool {
    let own: &[&str] = match app.id {
        "whatsapp" => &["whatsapp.com", "whatsapp.net"],
        "instagram" => &["instagram.com", "facebook.com"],
        "messenger" => &["facebook.com", "messenger.com"],
        "telegram" => &["telegram.org", "t.me"],
        _ => &[],
    };
    own.iter()
        .any(|d| host == *d || host.ends_with(&format!(".{d}")))
}

/// The app's window, made when it is missing. `show`: on screen to sign in; otherwise it works
/// off screen. Never call this on a WebView2 callback (a sync command): it may build a window.
pub fn window(app: &AppHandle, a: &'static App, show: bool) -> Result<WebviewWindow, String> {
    let w = match app.get_webview_window(&label(a.id)) {
        Some(w) => w,
        None => {
            let url = a.url.parse().map_err(|_| "bad address".to_string())?;
            let w = WebviewWindowBuilder::new(app, label(a.id), WebviewUrl::External(url))
                .title(format!("{} · Teko", a.name))
                .data_directory(profile())
                .additional_browser_args(&browser_args())
                .inner_size(SIZE.0, SIZE.1)
                .position(f64::from(AWAY.0), f64::from(AWAY.1))
                .skip_taskbar(true)
                .focused(false)
                .visible(true)
                .on_navigation(move |u| {
                    u.scheme() == "https" && u.host_str().is_some_and(|h| allowed_host(a, h))
                })
                .on_new_window(|_, _| tauri::webview::NewWindowResponse::Deny)
                .on_permission_request(crate::lock::deny_permission)
                .build()
                .map_err(|e| {
                    log(&format!("convo: window failed: {e}"));
                    "Teko couldn't open that app.".to_string()
                })?;
            let w2 = w.clone();
            // Closing the sign-in window only sends it back to work off screen.
            w.on_window_event(move |e| {
                if let WindowEvent::CloseRequested { api, .. } = e {
                    api.prevent_close();
                    away(&w2);
                }
            });
            log(&format!("convo: {} window open", a.id));
            w
        }
    };
    if show {
        let _ = w.set_skip_taskbar(false);
        let _ = w.center();
        let _ = w.set_focus();
    }
    Ok(w)
}

fn away(w: &WebviewWindow) {
    let _ = w.unminimize(); // a minimized page is slowed down
    let _ = w.unmaximize(); // a maximized window ignores the move
    let _ = w.set_skip_taskbar(true);
    let _ = w.set_position(PhysicalPosition::new(AWAY.0, AWAY.1));
}

/// Once signed in, a window left on screen goes back to work off screen. Before, the sign-in
/// window stayed in the taskbar under Teko's icon, so clicking Teko opened Instagram.
pub fn park(app: &AppHandle, id: &str) {
    let Some(w) = app.get_webview_window(&label(id)) else {
        return;
    };
    let parked = w.outer_position().is_ok_and(|p| (p.x, p.y) == AWAY)
        && !w.is_minimized().unwrap_or(false)
        && !w.is_maximized().unwrap_or(false);
    if !parked {
        away(&w);
        log(&format!("convo: {id} signed in, window sent off screen"));
    }
}

/// Runs `js` (an expression) in the app's page and returns its value as JSON. A thrown error
/// comes back as Err with its words. Blocks up to EVAL_WAIT: never on the main thread.
pub fn eval_json(app: &AppHandle, id: &str, js: &str) -> Result<Value, String> {
    let w = app
        .get_webview_window(&label(id))
        .ok_or("That app's window is not open.")?;
    let (tx, rx) = mpsc::channel();
    // ExecuteScript hands back the expression's value as JSON; the wrapper turns a throw into
    // a value, since Windows drops exceptions.
    let wrapped = format!(
        "(() => {{ try {{ return {{ ok: ({js}) }}; }} catch (e) {{ return {{ err: String(e && e.message || e) }}; }} }})()"
    );
    w.eval_with_callback(wrapped, move |res| {
        let _ = tx.send(res);
    })
    .map_err(|_| "Teko couldn't reach that app's page.".to_string())?;
    let raw = rx
        .recv_timeout(EVAL_WAIT)
        .map_err(|_| "That app's page stopped answering.".to_string())?;
    let v: Value = serde_json::from_str(&raw).unwrap_or(Value::Null);
    match v.get("err").and_then(Value::as_str) {
        Some(e) => Err(e.to_string()),
        None => Ok(v.get("ok").cloned().unwrap_or(Value::Null)),
    }
}

/// The page scripts: the shared kit, then one file per app (see src/ui/convo/).
const KIT: &str = include_str!("../../ui/convo/common.js");

fn adapter(id: &str) -> &'static str {
    match id {
        "whatsapp" => include_str!("../../ui/convo/whatsapp.js"),
        "instagram" => include_str!("../../ui/convo/instagram.js"),
        "messenger" => include_str!("../../ui/convo/messenger.js"),
        _ => include_str!("../../ui/convo/telegram.js"),
    }
}

/// One app's hidden window as the takeover engine reads and writes it.
pub struct WebPage<'a> {
    pub app: &'a AppHandle,
    pub id: &'static str,
}

impl WebPage<'_> {
    /// Calls `window.__teko.<call>` with the adapter loaded fresh (the app may have reloaded).
    fn call(&self, call: &str) -> Result<Value, String> {
        let js = format!(
            "(() => {{ {KIT}
{}
return window.__teko.{call}; }})()",
            adapter(self.id)
        );
        eval_json(self.app, self.id, &js)
    }
}

impl crate::convo::Page for WebPage<'_> {
    fn signed_in(&self) -> Result<bool, String> {
        Ok(self.call("signedIn()")?.as_bool().unwrap_or(false))
    }
    fn unread(&self) -> Result<Vec<crate::convo::Unread>, String> {
        let v = self.call("unread()")?;
        Ok(v.as_array()
            .map(Vec::as_slice)
            .unwrap_or_default()
            .iter()
            .filter_map(|u| {
                let key = u["key"].as_str().filter(|k| !k.is_empty())?;
                Some(crate::convo::Unread {
                    key: key.to_string(),
                    name: u["name"].as_str().unwrap_or(key).chars().take(80).collect(),
                    preview: u["preview"]
                        .as_str()
                        .unwrap_or_default()
                        .chars()
                        .take(200)
                        .collect(),
                    group: u["group"].as_bool().unwrap_or(false),
                    mentioned: u["mentioned"].as_bool().unwrap_or(false),
                })
            })
            .collect())
    }
    fn chats(&self) -> Result<Vec<crate::convo::Unread>, String> {
        let v = self.call("chats()")?;
        Ok(v.as_array()
            .map(Vec::as_slice)
            .unwrap_or_default()
            .iter()
            .filter_map(|u| {
                let key = u["key"].as_str().filter(|k| !k.is_empty())?;
                Some(crate::convo::Unread {
                    key: key.to_string(),
                    name: u["name"].as_str().unwrap_or(key).chars().take(80).collect(),
                    preview: String::new(),
                    ..Default::default()
                })
            })
            .collect())
    }
    fn current(&self) -> Result<Option<String>, String> {
        Ok(self.call("current()")?.as_str().map(str::to_string))
    }
    fn open(&self, key: &str) -> Result<bool, String> {
        let k = serde_json::to_string(key).unwrap_or_default();
        if !self.call(&format!("open({k})"))?.as_bool().unwrap_or(false) {
            return Ok(false);
        }
        // Ready as soon as the chat shows its name and messages, not after a fixed pause.
        let until = std::time::Instant::now() + Duration::from_secs(3);
        while std::time::Instant::now() < until {
            if self.current()?.as_deref() == Some(key) && !self.lines()?.is_empty() {
                break;
            }
            std::thread::sleep(Duration::from_millis(40));
        }
        Ok(true)
    }
    fn lines(&self) -> Result<Vec<convo::Line>, String> {
        let v = self.call("lines()")?;
        Ok(v.as_array()
            .map(Vec::as_slice)
            .unwrap_or_default()
            .iter()
            .filter_map(|l| {
                Some(convo::Line {
                    mine: l["mine"].as_bool().unwrap_or(false),
                    words: l["words"].as_str()?.to_string(),
                    media: l["media"].as_str().map(str::to_string),
                    id: l["ref"].as_str().unwrap_or_default().to_string(),
                })
            })
            // The person's own photos and voice notes: not words Teko could have sent.
            .filter(|l| !(l.mine && l.words.is_empty()))
            .collect())
    }
    /// Reads a voice note or photo in the page (it may have to load): up to MEDIA_WAIT.
    fn media(&self, id: &str) -> Result<Option<crate::convo::Media>, String> {
        let r = serde_json::to_string(id).unwrap_or_default();
        if self.call(&format!("mediaStart({r})"))?.as_bool() != Some(true) {
            return Ok(None);
        }
        let until = Instant::now() + MEDIA_WAIT;
        while Instant::now() < until {
            let v = self.call(&format!("mediaTake({r})"))?;
            if let Some(e) = v["err"].as_str() {
                return Err(format!("media: {e}"));
            }
            if let (Some(kind), Some(mime), Some(b64)) =
                (v["kind"].as_str(), v["mime"].as_str(), v["b64"].as_str())
            {
                return Ok(Some(crate::convo::Media {
                    kind: kind.into(),
                    mime: mime.into(),
                    b64: b64.into(),
                }));
            }
            std::thread::sleep(Duration::from_millis(200));
        }
        Err("media: the page took too long".into())
    }
    fn home(&self) -> Result<(), String> {
        self.call("home()").map(|_| ())
    }
    /// Types, then presses send until the box is empty: the send button shows up a moment after
    /// the text, so one press right away was often lost and the words sat in the box. Presses
    /// are PRESS_GAP apart so a message that is already going out is never sent twice.
    fn send(&self, words: &str) -> Result<(), String> {
        let w = serde_json::to_string(words).unwrap_or_default();
        if self.call(&format!("send({w})"))?.as_bool() != Some(true) {
            return Err("the message box was not found".into());
        }
        let until = Instant::now() + SEND_WAIT;
        let mut pressed: Option<Instant> = None;
        loop {
            let press = pressed.is_none_or(|t| t.elapsed() >= PRESS_GAP);
            match self.call(&format!("submit({press})"))?.as_str() {
                Some("sent") => return Ok(()),
                Some("pressed") => pressed = Some(Instant::now()),
                Some("wait") => {}
                _ => return Err("the message box was not found".into()),
            }
            if Instant::now() > until {
                return Err("the message did not go out".into());
            }
            std::thread::sleep(Duration::from_millis(40));
        }
    }
}

/// Opens the windows of the enabled apps and closes the others. Off the WebView2 callback.
pub fn sync(app: &AppHandle) {
    let (on, apps) = {
        let st = app.state::<State>();
        let s = st.0.lock().unwrap_or_else(|e| e.into_inner());
        (s.convo_enabled, s.convo_apps.clone())
    };
    for a in &convo::APPS {
        let want = on && apps.iter().any(|x| x == a.id);
        match (want, app.get_webview_window(&label(a.id))) {
            (true, None) => {
                let _ = window(app, a, false);
            }
            (false, Some(w)) => {
                let _ = w.destroy();
                log(&format!("convo: {} window closed", a.id));
            }
            _ => {}
        }
    }
}

/// Settings > Conversations > Sign in: the app's window comes on screen.
#[tauri::command]
pub async fn convo_sign_in(app: AppHandle, id: String) -> Result<(), String> {
    let a = convo::app(&id).ok_or("unknown app")?;
    window(&app, a, true).map(|_| ())
}

#[derive(Serialize)]
pub struct Probe {
    href: String,
    /// "visible" while it works off screen; "hidden" would mean Chromium slows it down.
    visibility: String,
    /// Timer ticks per second over the last check (10 when not slowed down).
    ticks: f64,
}

/// Health of an app's window: where it is, whether the page counts as visible, and whether
/// its timers run at full speed. Opens the window off screen when needed.
#[tauri::command]
pub async fn convo_probe(app: AppHandle, id: String) -> Result<Probe, String> {
    let a = convo::app(&id).ok_or("unknown app")?;
    let app2 = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        window(&app2, a, false)?;
        let start = "(() => { window.__tekoTick ??= { n: 0, at: Date.now() }; window.__tekoTimer ??= setInterval(() => window.__tekoTick.n++, 100); return true; })()";
        eval_json(&app2, a.id, start)?;
        std::thread::sleep(Duration::from_secs(2));
        let v = eval_json(
            &app2,
            a.id,
            "(() => { const t = window.__tekoTick, s = (Date.now() - t.at) / 1000, r = t.n / s; t.n = 0; t.at = Date.now(); return { href: location.href, visibility: document.visibilityState, ticks: Math.round(r * 10) / 10 }; })()",
        )?;
        Ok(Probe {
            href: v["href"].as_str().unwrap_or_default().to_string(),
            visibility: v["visibility"].as_str().unwrap_or_default().to_string(),
            ticks: v["ticks"].as_f64().unwrap_or(0.0),
        })
    })
    .await
    .map_err(|_| "probe failed".to_string())?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_window_stays_on_its_own_sites() {
        let wa = convo::app("whatsapp").unwrap();
        assert!(allowed_host(wa, "web.whatsapp.com"));
        assert!(allowed_host(wa, "whatsapp.com"));
        assert!(!allowed_host(wa, "evilwhatsapp.com"));
        assert!(!allowed_host(wa, "web.whatsapp.com.evil.io"));
        let ig = convo::app("instagram").unwrap();
        assert!(allowed_host(ig, "www.instagram.com"));
        assert!(
            allowed_host(ig, "www.facebook.com"),
            "sign in with Facebook"
        );
        assert!(!allowed_host(ig, "google.com"));
        assert!(allowed_host(
            convo::app("telegram").unwrap(),
            "web.telegram.org"
        ));
        assert!(allowed_host(
            convo::app("messenger").unwrap(),
            "www.messenger.com"
        ));
    }
}
