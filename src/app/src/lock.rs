//! Hardening: Teko's windows show Teko's own pages and nothing else. They cannot navigate away,
//! open new windows or ask for permissions (the microphone and screen are read by Rust, never by
//! the page), so a page that somehow loaded foreign content could not act on the PC.

use tauri::webview::{NewWindowResponse, PermissionResponse};
use tauri::{Manager, Runtime, Url, WebviewWindowBuilder};

/// Pages the app serves itself: `tauri://` or `http(s)://tauri.localhost`, and the blank page
/// WebView2 starts on.
pub fn is_app_url(url: &Url) -> bool {
    match url.scheme() {
        "tauri" => true,
        "http" | "https" => url.host_str() == Some("tauri.localhost"),
        "about" => url.as_str() == "about:blank",
        _ => false,
    }
}

/// Runs `f` on a thread of its own. A sync command runs on the main thread inside a WebView2
/// callback, and building a window there hangs the app (nothing pumps the new webview's
/// messages), so every command that may open a window hands the work to this.
pub fn off_callback(f: impl FnOnce() + Send + 'static) {
    std::thread::spawn(f);
}

/// The window may not leave the app's pages, and `window.open` is refused.
pub fn locked<'a, R: Runtime, M: Manager<R>>(
    builder: WebviewWindowBuilder<'a, R, M>,
) -> WebviewWindowBuilder<'a, R, M> {
    builder
        .on_navigation(is_app_url)
        .on_new_window(|_, _| NewWindowResponse::Deny)
}

/// Every permission a page may ask for (microphone, camera, location, notifications, clipboard
/// read, screen capture) is refused.
pub fn deny_permission<R: Runtime>(
    _: tauri::Webview<R>,
    _: tauri::webview::PermissionKind,
) -> PermissionResponse {
    PermissionResponse::Deny
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app(u: &str) -> bool {
        is_app_url(&Url::parse(u).unwrap())
    }

    #[test]
    fn only_the_apps_own_pages_are_allowed() {
        assert!(app("tauri://localhost/chat.html"));
        assert!(app("http://tauri.localhost/bubble.html"));
        assert!(app("https://tauri.localhost/settings.html?x=1"));
        assert!(app("about:blank"));
        for bad in [
            "https://example.com/",
            "http://tauri.localhost.evil.com/",
            "http://evil.com/tauri.localhost",
            "http://localhost:1420/",
            "file:///C:/Windows/win.ini",
            "ftp://tauri.localhost/",
            "javascript:alert(1)",
            "data:text/html,hi",
            "ms-settings:privacy",
            "about:srcdoc",
        ] {
            assert!(!app(bad), "{bad}");
        }
    }

    /// The content security policy in tauri.conf.json must stay strict.
    #[test]
    fn the_content_security_policy_stays_strict() {
        let conf: serde_json::Value =
            serde_json::from_str(include_str!("../tauri.conf.json")).unwrap();
        let csp = conf["app"]["security"]["csp"]
            .as_str()
            .expect("a policy is set, not null");
        let directive = |name: &str| -> Vec<&str> {
            csp.split(';')
                .map(str::trim)
                .find_map(|d| d.strip_prefix(name).filter(|r| r.starts_with(' ')))
                .map(|r| r.split_whitespace().collect())
                .unwrap_or_default()
        };
        assert_eq!(directive("default-src"), ["'self'"]);
        assert_eq!(directive("script-src"), ["'self'"]);
        // Tauri adds a nonce to style-src, which makes the browser ignore 'unsafe-inline' there, so
        // inline style="" attributes need their own directive (found by running the real app).
        assert_eq!(directive("style-src-attr"), ["'unsafe-inline'"]);
        assert_eq!(directive("object-src"), ["'none'"]);
        assert_eq!(directive("base-uri"), ["'none'"]);
        assert_eq!(directive("form-action"), ["'none'"]);
        assert_eq!(directive("frame-ancestors"), ["'none'"]);
        let connect = directive("connect-src");
        assert!(connect.contains(&"ipc:") && connect.contains(&"http://ipc.localhost"));
        assert!(!csp.contains("unsafe-eval") && !csp.contains('*'), "{csp}");
        assert!(
            !csp.contains("http://") || csp.matches("http://").count() == 1,
            "only the IPC host may use http"
        );
    }

    /// Ask's Enter (`bubble::run_action`, a sync command) froze the app on a typed job: it built
    /// the command window inside the WebView2 callback. Every call that opens the command window
    /// from a command must go through `off_callback`; Ask now hands its order to
    /// `guide::begin_free`, which only starts a thread.
    #[test]
    fn a_typed_job_opens_the_command_window_off_the_callback() {
        let src = include_str!("bubble.rs");
        assert!(
            src.contains("guide::begin_free("),
            "Ask hands orders to Teko"
        );
        let guide = include_str!("guide.rs");
        let start = guide.find("fn start(app").expect("guide::start");
        assert!(
            guide[start..start + 300].contains("std::thread::spawn(move ||"),
            "begin_free runs its job on its own thread"
        );
        let calls: Vec<usize> = src
            .match_indices("agent::from_text(")
            .map(|(i, _)| i)
            .collect();
        for i in calls {
            let before = &src[i.saturating_sub(160)..i];
            assert!(
                before.contains("off_callback(move ||"),
                "from_text called on the callback thread: {}",
                &src[i.saturating_sub(160)..i + 20]
            );
        }
    }
}
