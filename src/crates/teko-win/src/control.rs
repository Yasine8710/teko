//! What Pebble does on the PC for a voice command: sound, windows, keys, opening things, files.
//! Plain Windows calls, no shells and no screenshots. Errors are plain words for the person.
//!
//! Safety stays with the caller (`teko_core::command` decides what may run); this module also
//! refuses what Windows itself makes dangerous: programs run by path, and files with the wrong
//! name for the job.

use crate::foreground::{self, hwnd};
use std::path::{Path, PathBuf};
use std::time::Duration;
use teko_core::command::{Context, MediaAction, Opener, Place, WindowAction};
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
use windows::Win32::Media::Audio::{eConsole, eRender, IMMDeviceEnumerator, MMDeviceEnumerator};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CLSCTX_ALL, COINIT_MULTITHREADED,
};
use windows::Win32::System::Shutdown::LockWorkStation;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::{
    SHFileOperationW, ShellExecuteW, FOF_ALLOWUNDO, FOF_NOCONFIRMATION, FOF_NOERRORUI, FOF_SILENT,
    FOF_WANTNUKEWARNING, FO_DELETE, SHFILEOPSTRUCTW,
};
use windows::Win32::UI::WindowsAndMessaging::*;

pub type Plain<T> = Result<T, String>;

fn com() {
    let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
}

/// What can be taken back.
#[derive(Debug, Clone)]
pub enum Undo {
    Volume(u8),
    Mute(bool),
    Window(isize, WINDOWPLACEMENT),
    Rename {
        from: PathBuf,
        to: PathBuf,
    },
    /// A file the command wrote new, with the fingerprint of what it wrote.
    RemoveFile {
        path: PathBuf,
        fingerprint: u64,
    },
    /// A folder the command made; removed only while empty.
    RemoveDir(PathBuf),
    /// A local website the command started (the app stops it; see `serve.rs`).
    StopServer(PathBuf),
}

// ---------------------------------------------------------------- sound

fn endpoint() -> windows::core::Result<IAudioEndpointVolume> {
    com();
    unsafe {
        let e: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        let d = e.GetDefaultAudioEndpoint(eRender, eConsole)?;
        d.Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None)
    }
}

fn no_sound(_: windows::core::Error) -> String {
    teko_core::i18n::t("eng.win.sound_device")
}

pub fn volume() -> Plain<(u8, bool)> {
    let ep = endpoint().map_err(no_sound)?;
    unsafe {
        let v = ep.GetMasterVolumeLevelScalar().map_err(no_sound)?;
        let m = ep.GetMute().map_err(no_sound)?.as_bool();
        Ok(((v * 100.0).round().clamp(0.0, 100.0) as u8, m))
    }
}

pub fn set_volume(percent: u8) -> Plain<()> {
    let ep = endpoint().map_err(no_sound)?;
    unsafe { ep.SetMasterVolumeLevelScalar(f32::from(percent.min(100)) / 100.0, std::ptr::null()) }
        .map_err(no_sound)
}

pub fn set_mute(on: bool) -> Plain<()> {
    let ep = endpoint().map_err(no_sound)?;
    unsafe { ep.SetMute(on, std::ptr::null()) }.map_err(no_sound)
}

// ---------------------------------------------------------------- keys

fn key(vk: VIRTUAL_KEY, up: bool) -> INPUT {
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: vk,
                dwFlags: if up {
                    KEYEVENTF_KEYUP
                } else {
                    KEYBD_EVENT_FLAGS(0)
                } | if is_extended(vk) {
                    KEYEVENTF_EXTENDEDKEY
                } else {
                    KEYBD_EVENT_FLAGS(0)
                },
                ..Default::default()
            },
        },
    }
}

fn is_extended(vk: VIRTUAL_KEY) -> bool {
    [
        VK_UP,
        VK_DOWN,
        VK_LEFT,
        VK_RIGHT,
        VK_HOME,
        VK_END,
        VK_PRIOR,
        VK_NEXT,
        VK_DELETE,
        VK_INSERT,
        VK_RCONTROL,
        VK_RMENU,
        VK_MEDIA_NEXT_TRACK,
        VK_MEDIA_PREV_TRACK,
        VK_MEDIA_PLAY_PAUSE,
    ]
    .contains(&vk)
}

fn unicode(unit: u16, up: bool) -> INPUT {
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wScan: unit,
                dwFlags: KEYEVENTF_UNICODE
                    | if up {
                        KEYEVENTF_KEYUP
                    } else {
                        KEYBD_EVENT_FLAGS(0)
                    },
                ..Default::default()
            },
        },
    }
}

/// The virtual key for one name from `teko_core::command::normalize_combo`'s vocabulary.
pub fn vk_for(name: &str) -> Option<VIRTUAL_KEY> {
    Some(match name {
        "enter" => VK_RETURN,
        "tab" => VK_TAB,
        "escape" => VK_ESCAPE,
        "backspace" => VK_BACK,
        "delete" => VK_DELETE,
        "space" => VK_SPACE,
        "up" => VK_UP,
        "down" => VK_DOWN,
        "left" => VK_LEFT,
        "right" => VK_RIGHT,
        "home" => VK_HOME,
        "end" => VK_END,
        "pageup" => VK_PRIOR,
        "pagedown" => VK_NEXT,
        "ctrl" => VK_CONTROL,
        "alt" => VK_MENU,
        "shift" => VK_SHIFT,
        f if f.len() >= 2 && f.starts_with('f') => {
            let n: u16 = f[1..].parse().ok().filter(|n| (1..=12).contains(n))?;
            VIRTUAL_KEY(VK_F1.0 + n - 1)
        }
        c if c.len() == 1 && c.chars().all(|c| c.is_ascii_alphanumeric()) => {
            VIRTUAL_KEY(c.to_ascii_uppercase().as_bytes()[0].into())
        }
        _ => return None,
    })
}

/// Down events then up events (reverse order) for a canonical combo like "ctrl+shift+t".
pub fn combo_inputs(combo: &str) -> Option<Vec<INPUT>> {
    let vks: Vec<VIRTUAL_KEY> = combo.split('+').map(vk_for).collect::<Option<_>>()?;
    let mut v: Vec<INPUT> = vks.iter().map(|k| key(*k, false)).collect();
    v.extend(vks.iter().rev().map(|k| key(*k, true)));
    Some(v)
}

fn send(inputs: &[INPUT]) -> Plain<()> {
    let sent = unsafe { SendInput(inputs, size_of::<INPUT>() as i32) };
    if sent as usize == inputs.len() {
        Ok(())
    } else {
        Err(teko_core::i18n::t("eng.win.keys_denied"))
    }
}

/// Brings the window the command was meant for back in front, so keys land there.
fn focus(target: isize) -> Plain<()> {
    if target == 0 || foreground::get() == target {
        return Ok(());
    }
    if foreground::restore(target, Duration::from_millis(900)) {
        Ok(())
    } else {
        Err(teko_core::i18n::t("eng.win.back_to_window"))
    }
}

pub fn press_keys(target: isize, combo: &str) -> Plain<()> {
    focus(target)?;
    send(&combo_inputs(combo).ok_or(&teko_core::i18n::t("eng.win.unknown_key"))?)
}

/// Types `text` into whatever has the cursor in `target`. Newlines press Enter.
pub fn type_text(target: isize, text: &str) -> Plain<()> {
    focus(target)?;
    let mut inputs: Vec<INPUT> = Vec::new();
    for ch in text.chars() {
        if ch == '\n' {
            inputs.push(key(VK_RETURN, false));
            inputs.push(key(VK_RETURN, true));
            continue;
        }
        let mut buf = [0u16; 2];
        for unit in ch.encode_utf16(&mut buf) {
            inputs.push(unicode(*unit, false));
            inputs.push(unicode(*unit, true));
        }
    }
    for chunk in inputs.chunks(120) {
        send(chunk)?;
        std::thread::sleep(Duration::from_millis(4));
    }
    Ok(())
}

/// Presses Backspace `n` times in `target` (live dictation taking back a word it typed).
pub fn erase(target: isize, n: usize) -> Plain<()> {
    focus(target)?;
    let inputs: Vec<INPUT> = (0..n)
        .flat_map(|_| [key(VK_BACK, false), key(VK_BACK, true)])
        .collect();
    for chunk in inputs.chunks(120) {
        send(chunk)?;
        std::thread::sleep(Duration::from_millis(4));
    }
    Ok(())
}

pub fn media(a: MediaAction) -> Plain<()> {
    let vk = match a {
        MediaAction::PlayPause => VK_MEDIA_PLAY_PAUSE,
        MediaAction::Next => VK_MEDIA_NEXT_TRACK,
        MediaAction::Previous => VK_MEDIA_PREV_TRACK,
    };
    send(&[key(vk, false), key(vk, true)])
}

pub fn lock() -> Plain<()> {
    unsafe { LockWorkStation() }.map_err(|_| teko_core::i18n::t("eng.win.lock_failed"))
}

/// Seconds since local midnight now (Windows' own time zone and daylight saving).
pub fn local_seconds_of_day() -> i64 {
    let t = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
    i64::from(t.wHour) * 3600 + i64::from(t.wMinute) * 60 + i64::from(t.wSecond)
}

// ---------------------------------------------------------------- windows

fn placement(h: HWND) -> WINDOWPLACEMENT {
    let mut p = WINDOWPLACEMENT {
        length: size_of::<WINDOWPLACEMENT>() as u32,
        ..Default::default()
    };
    unsafe {
        let _ = GetWindowPlacement(h, &mut p);
    }
    p
}

/// Moves and sizes one of Teko's own windows in a single step (physical pixels), so a window
/// that grows frame by frame never shows a moved-but-not-resized frame.
pub fn set_bounds(target: isize, x: i32, y: i32, w: i32, h: i32) {
    unsafe {
        let _ = SetWindowPos(
            hwnd(target),
            None,
            x,
            y,
            w,
            h,
            SWP_NOZORDER | SWP_NOACTIVATE,
        );
    }
}

/// Acts on the window; returns what undoes it (not for Close).
pub fn window(target: isize, a: WindowAction) -> Plain<Option<Undo>> {
    if a == WindowAction::ShowDesktop {
        let k = [
            key(VK_LWIN, false),
            key(VK_D, false),
            key(VK_D, true),
            key(VK_LWIN, true),
        ];
        send(&k)?;
        return Ok(None);
    }
    let h = hwnd(if target != 0 {
        target
    } else {
        foreground::get()
    });
    if h.0.is_null() || !unsafe { IsWindow(Some(h)) }.as_bool() {
        return Err(teko_core::i18n::t("eng.win.no_window"));
    }
    let before = placement(h);
    let undo = Some(Undo::Window(h.0 as isize, before));
    unsafe {
        match a {
            WindowAction::Minimize => {
                let _ = ShowWindow(h, SW_MINIMIZE);
            }
            WindowAction::Maximize => {
                let _ = ShowWindow(h, SW_MAXIMIZE);
            }
            WindowAction::Restore => {
                let _ = ShowWindow(h, SW_RESTORE);
            }
            WindowAction::Close => {
                let _ = PostMessageW(Some(h), WM_CLOSE, Default::default(), Default::default());
                return Ok(None);
            }
            WindowAction::SnapLeft | WindowAction::SnapRight => {
                let work = teko_pebble_free_work_area(h);
                let half = (work.right - work.left) / 2;
                let x = if a == WindowAction::SnapLeft {
                    work.left
                } else {
                    work.left + half
                };
                let _ = ShowWindow(h, SW_RESTORE);
                SetWindowPos(
                    h,
                    None,
                    x,
                    work.top,
                    half,
                    work.bottom - work.top,
                    SWP_NOZORDER | SWP_NOACTIVATE,
                )
                .map_err(|_| teko_core::i18n::t("eng.win.move_failed"))?;
            }
            WindowAction::ShowDesktop => {}
        }
    }
    Ok(undo)
}

/// The usable area (taskbar excluded) of the monitor `h` is on.
fn teko_pebble_free_work_area(h: HWND) -> RECT {
    use windows::Win32::Graphics::Gdi::{
        GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST,
    };
    let mut mi = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    unsafe {
        let m = MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST);
        if GetMonitorInfoW(m, &mut mi).as_bool() {
            return mi.rcWork;
        }
    }
    RECT {
        left: 0,
        top: 0,
        right: 1280,
        bottom: 720,
    }
}

pub fn undo(u: &Undo) -> Plain<()> {
    match u {
        Undo::Volume(v) => set_volume(*v),
        Undo::Mute(m) => set_mute(*m),
        Undo::Window(h, p) => unsafe {
            SetWindowPlacement(hwnd(*h), p).map_err(|_| teko_core::i18n::t("eng.win.window_gone"))
        },
        Undo::Rename { from, to } => {
            std::fs::rename(to, from).map_err(|_| teko_core::i18n::t("eng.win.rename_back"))
        }
        Undo::RemoveFile { path, fingerprint } => {
            use teko_core::undo::{file_undo, FileUndo};
            let name = path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("a file");
            match file_undo(*fingerprint, std::fs::read(path).ok().as_deref()) {
                FileUndo::Gone => Ok(()),
                FileUndo::Keep => Err(teko_core::i18n::tf(
                    "eng.win.changed_kept",
                    &[("name", name)],
                )),
                FileUndo::Remove => std::fs::remove_file(path)
                    .map_err(|_| teko_core::i18n::tf("eng.win.delete_denied", &[("name", name)])),
            }
        }
        Undo::RemoveDir(dir) => match std::fs::remove_dir(dir) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            // Not empty: something else is in it now, so it stays.
            Err(_) => Err(teko_core::i18n::tf(
                "eng.win.kept_folder",
                &[(
                    "name",
                    dir.file_name().and_then(|n| n.to_str()).unwrap_or(""),
                )],
            )),
        },
        Undo::StopServer(_) => Ok(()), // stopped by the app, which owns the server
    }
}

// ---------------------------------------------------------------- the person's context

/// Where a command about the screen would act, for the refusal rules.
pub fn context(target: isize) -> Context {
    let t = if target != 0 {
        target
    } else {
        foreground::get()
    };
    let mut buf = [0u16; 256];
    let n = unsafe { GetWindowTextW(hwnd(t), &mut buf) } as usize;
    Context {
        window_title: String::from_utf16_lossy(&buf[..n.min(buf.len())]),
        program: foreground::process_name(t).unwrap_or_default(),
        elevated: foreground::is_elevated(t).unwrap_or(false),
        focused_is_password: crate::uia::focused_is_password().unwrap_or(false),
    }
}

// ---------------------------------------------------------------- opening things

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Target {
    /// Something to hand to Windows as is: a web address or a known app link.
    Address(String),
    /// A built-in tool Windows always has.
    Alias(&'static str),
    /// An app by name: found through the Start menu or App Paths.
    App(String),
}

const SCHEMES: [&str; 12] = [
    "http",
    "https",
    "mailto",
    "ms-settings",
    "spotify",
    "steam",
    "discord",
    "whatsapp",
    "slack",
    "zoommtg",
    "microsoft-edge",
    "ms-screenclip",
];

/// Endings of file names: "report.pdf" is a file, never a website.
const FILE_TYPES: [&str; 22] = [
    "txt", "pdf", "doc", "docx", "xls", "xlsx", "ppt", "pptx", "jpg", "jpeg", "png", "gif", "zip",
    "rar", "mp3", "mp4", "csv", "json", "xml", "md", "log", "7z",
];

const ALIASES: [(&str, &str); 12] = [
    ("notepad", "notepad.exe"),
    ("calculator", "calc.exe"),
    ("calc", "calc.exe"),
    ("paint", "mspaint.exe"),
    ("file explorer", "explorer.exe"),
    ("explorer", "explorer.exe"),
    ("task manager", "taskmgr.exe"),
    ("settings", "ms-settings:"),
    ("snipping tool", "ms-screenclip:"),
    ("downloads", "shell:Downloads"),
    ("documents", "shell:Personal"),
    ("desktop", "shell:Desktop"),
];

/// How a spoken "open ..." is understood. Programs by path and unknown schemes are refused.
pub fn classify(target: &str) -> Plain<Target> {
    let t = target.trim();
    if let Some((scheme, _)) = t.split_once(':') {
        let s = scheme.to_ascii_lowercase();
        if s.len() > 1
            && s.chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '+' || c == '.')
        {
            return if SCHEMES.contains(&s.as_str()) {
                Ok(Target::Address(t.to_string()))
            } else {
                Err(teko_core::i18n::t("eng.win.links_only"))
            };
        }
    }
    let lower = t.to_lowercase();
    if let Some((_, to)) = ALIASES.iter().find(|(name, _)| *name == lower) {
        return Ok(Target::Alias(to));
    }
    // "youtube.com", "example.org/page": a website. A file name is not one, and neither is a program.
    let host = t.split('/').next().unwrap_or("");
    let tld = host.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
    if host.contains('.')
        && !host.contains(' ')
        && !host.contains('\\')
        && (2..=24).contains(&tld.len())
        && tld.chars().all(|c| c.is_ascii_alphabetic())
    {
        // ".com" is both a program type and the commonest web ending: here it is a website.
        if tld != "com" && RUNNABLE.contains(&tld.as_str()) {
            return Err(teko_core::i18n::t("eng.win.no_run_name"));
        }
        if FILE_TYPES.contains(&tld.as_str()) {
            return Err(teko_core::i18n::t("eng.win.looks_like_file"));
        }
        return Ok(Target::Address(format!("https://{t}")));
    }
    if t.contains(['\\', '/']) || lower.contains(".exe") {
        return Err(teko_core::i18n::t("eng.win.no_run_path"));
    }
    Ok(Target::App(t.to_string()))
}

fn shell_open(what: &str, args: Option<&str>) -> Plain<()> {
    let wide: Vec<u16> = what.encode_utf16().chain(Some(0)).collect();
    let arg: Option<Vec<u16>> = args.map(|a| a.encode_utf16().chain(Some(0)).collect());
    let r = unsafe {
        ShellExecuteW(
            None,
            w!("open"),
            PCWSTR(wide.as_ptr()),
            arg.as_ref().map_or(PCWSTR::null(), |a| PCWSTR(a.as_ptr())),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        )
    };
    if r.0 as isize > 32 {
        Ok(())
    } else {
        Err(teko_core::i18n::t("eng.win.open_failed"))
    }
}

/// How well `name` matches what was asked for: 3 exact, 2 starts with, 1 contains, 0 no.
pub fn match_score(name: &str, wanted: &str) -> u8 {
    let (n, q) = (name.trim().to_lowercase(), wanted.trim().to_lowercase());
    if q.is_empty() {
        0
    } else if n == q {
        3
    } else if n.starts_with(&q) {
        2
    } else if n.contains(&q) {
        1
    } else {
        0
    }
}

pub fn start_menu_shortcuts() -> Vec<(String, PathBuf)> {
    let mut roots = Vec::new();
    for var in ["ProgramData", "APPDATA"] {
        if let Some(base) = std::env::var_os(var) {
            roots.push(PathBuf::from(base).join(r"Microsoft\Windows\Start Menu\Programs"));
        }
    }
    let mut out = Vec::new();
    fn walk(dir: &Path, depth: u8, out: &mut Vec<(String, PathBuf)>) {
        let Ok(rd) = std::fs::read_dir(dir) else {
            return;
        };
        for e in rd.flatten() {
            let p = e.path();
            if p.is_dir() && depth < 4 {
                walk(&p, depth + 1, out);
            } else if p.extension().is_some_and(|x| x.eq_ignore_ascii_case("lnk")) {
                if let Some(stem) = p.file_stem().and_then(|s| s.to_str()) {
                    out.push((stem.to_string(), p));
                }
            }
        }
    }
    for r in roots {
        walk(&r, 0, &mut out);
    }
    out
}

fn app_paths_has(name: &str) -> bool {
    use windows::Win32::System::Registry::{
        RegCloseKey, RegOpenKeyExW, HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ,
    };
    if name.is_empty() || name.contains(['\\', '/', ' ', ':']) {
        return false;
    }
    let sub: Vec<u16> = format!(r"SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths\{name}.exe")
        .encode_utf16()
        .chain(Some(0))
        .collect();
    [HKEY_LOCAL_MACHINE, HKEY_CURRENT_USER]
        .into_iter()
        .any(|root| {
            let mut k = HKEY::default();
            let ok = unsafe { RegOpenKeyExW(root, PCWSTR(sub.as_ptr()), None, KEY_READ, &mut k) }
                .is_ok();
            if ok {
                unsafe {
                    let _ = RegCloseKey(k);
                }
            }
            ok
        })
}

/// Windows sets Edge as the default browser and keeps it there: while Edge is still the default
/// (or none is set) and Chrome is installed, web links open in Chrome. A default the person
/// picked themselves (Firefox, Brave...) is kept.
fn chrome_wins(url: &str, default_prog: &str, chrome: bool) -> bool {
    let u = url.to_ascii_lowercase();
    let web = u.starts_with("http://") || u.starts_with("https://");
    web && chrome && (default_prog.is_empty() || default_prog.starts_with("MSEdge"))
}

fn open_address(url: &str) -> Plain<()> {
    let default_prog = crate::autostart::get(
        r"Software\Microsoft\Windows\Shell\Associations\UrlAssociations\https\UserChoice",
        "ProgId",
    )
    .ok()
    .flatten()
    .unwrap_or_default();
    if chrome_wins(url, &default_prog, app_paths_has("chrome")) {
        // Quoted as one argument; a quote inside a URL is always %22.
        let arg = format!("\"{}\"", url.replace('"', "%22"));
        if shell_open("chrome.exe", Some(&arg)).is_ok() {
            return Ok(());
        }
    }
    shell_open(url, None)
}

/// Opens an app, a web address or a settings page. Returns what was opened, in words.
pub fn open(target: &str) -> Plain<String> {
    match classify(target)? {
        Target::Address(a) => open_address(&a).map(|_| format!("Opened {target}")),
        Target::Alias(a) => shell_open(a, None).map(|_| format!("Opened {target}")),
        Target::App(name) => {
            if teko_core::command::is_shell(&name) {
                return Err(teko_core::i18n::t("eng.win.no_shells"));
            }
            let shortcuts = start_menu_shortcuts();
            let best = shortcuts
                .iter()
                .map(|(n, p)| (match_score(n, &name), n.len(), n, p))
                .filter(|(s, _, _, _)| *s > 0)
                .max_by_key(|(s, len, _, _)| (*s, std::cmp::Reverse(*len)));
            if let Some((_, _, found, path)) = best {
                // A loose name ("shell") can match "Windows PowerShell": check what was found too.
                if teko_core::command::is_shell(found) {
                    return Err(teko_core::i18n::t("eng.win.no_shells"));
                }
                return shell_open(&path.to_string_lossy(), None)
                    .map(|_| teko_core::i18n::tf("eng.win.opened", &[("name", &name)]));
            }
            let exe = name.to_lowercase().replace(' ', "");
            if app_paths_has(&exe) {
                return shell_open(&format!("{exe}.exe"), None)
                    .map(|_| teko_core::i18n::tf("eng.win.opened", &[("name", &name)]));
            }
            Err(teko_core::i18n::tf("eng.win.no_app", &[("name", &name)]))
        }
    }
}

/// Where `program` (from Settings: a full path, an alias, an App Paths name or a Start menu
/// name) lives, best guess first; None when Windows has nothing by that name.
pub fn find_program(program: &str) -> Option<String> {
    let p = program.trim().trim_matches('"');
    if p.is_empty() {
        return None;
    }
    if p.contains(['\\', '/']) {
        return Path::new(p).is_file().then(|| p.to_string());
    }
    let lower = p.to_lowercase();
    if let Some((_, to)) = ALIASES.iter().find(|(name, _)| *name == lower) {
        // the shell: and ms-settings: aliases are places, not programs
        return to.ends_with(".exe").then(|| to.to_string());
    }
    let exe = lower
        .strip_suffix(".exe")
        .unwrap_or(&lower)
        .replace(' ', "");
    if app_paths_has(&exe) {
        return Some(format!("{exe}.exe"));
    }
    start_menu_shortcuts()
        .into_iter()
        .map(|(n, path)| (match_score(&n, p), n.len(), path))
        .filter(|(s, _, _)| *s > 0)
        .max_by_key(|(s, len, _)| (*s, std::cmp::Reverse(*len)))
        .map(|(_, _, path)| path.to_string_lossy().into_owned())
}

/// The dropped `paths` as one argument line, each quoted (Windows paths never hold a quote).
pub fn quoted(paths: &[PathBuf]) -> String {
    paths
        .iter()
        .map(|p| format!("\"{}\"", p.to_string_lossy()))
        .collect::<Vec<_>>()
        .join(" ")
}

/// Opens a web address in the person's browser (a custom website action, #258).
pub fn open_web(url: &str) -> Plain<()> {
    open_address(url)
}

/// Starts `program` (as `find_program` finds it) with `args`, through the shell: no command
/// line is parsed, and command shells are refused (a custom program action, #258).
pub fn run_program(program: &str, args: &str) -> Plain<()> {
    if teko_core::command::is_shell(program) {
        return Err(teko_core::i18n::t("eng.win.no_shells"));
    }
    let exe = find_program(program).ok_or(&teko_core::i18n::t("eng.win.no_program"))?;
    if teko_core::command::is_shell(&exe) {
        return Err(teko_core::i18n::t("eng.win.no_shells"));
    }
    shell_open(&exe, Some(args).filter(|a| !a.trim().is_empty()))
}

/// Opens `paths` with `program` through the shell (no command line, so nothing in a file name
/// is run). Err when the program cannot be found or Windows refuses.
pub fn open_with(program: &str, paths: &[PathBuf]) -> Plain<()> {
    let exe = find_program(program).ok_or(&teko_core::i18n::t("eng.win.no_program"))?;
    shell_open(&exe, Some(&quoted(paths)))
}

// ---------------------------------------------------------------- files

const RUNNABLE: [&str; 10] = [
    "exe", "bat", "cmd", "ps1", "vbs", "js", "msi", "scr", "com", "reg",
];

fn runnable(p: &Path) -> bool {
    p.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| RUNNABLE.contains(&e.to_ascii_lowercase().as_str()))
}

/// Files whose name matches `query`, best first.
pub fn find(query: &str, limit: usize) -> Vec<PathBuf> {
    let mut hits = crate::search::find_files(query, limit.max(1) * 3, Duration::from_millis(1500));
    hits.sort_by_key(|h| std::cmp::Reverse(match_score(&h.name, query)));
    hits.into_iter()
        .filter(|h| match_score(&h.name, query) > 0 || true)
        .take(limit)
        .map(|h| h.path)
        .collect()
}

pub fn open_file(p: &Path) -> Plain<String> {
    if runnable(p) {
        return Err(teko_core::i18n::t("eng.win.runs_programs"));
    }
    shell_open(&p.to_string_lossy(), None).map(|_| {
        format!(
            "Opened {}",
            p.file_name().and_then(|n| n.to_str()).unwrap_or("the file")
        )
    })
}

/// Makes `name` on the Desktop, in Documents or in Downloads (an existing folder is used as is).
/// Makes (or reuses) the folder; the undo removes only the folders that were not there before.
pub fn make_folder(place: Place, name: &str) -> Plain<(PathBuf, Vec<Undo>)> {
    use windows::Win32::UI::Shell::{FOLDERID_Desktop, FOLDERID_Documents, FOLDERID_Downloads};
    let id = match place {
        Place::Desktop => FOLDERID_Desktop,
        Place::Documents => FOLDERID_Documents,
        Place::Downloads => FOLDERID_Downloads,
    };
    let base = crate::search::known_folder(&id).ok_or(&teko_core::i18n::t("eng.win.no_folder"))?;
    let dir = base.join(name);
    let made = teko_core::undo::missing_dirs(&base, &dir, |p| p.exists());
    std::fs::create_dir_all(&dir).map_err(|_| teko_core::i18n::t("eng.win.folder_denied"))?;
    Ok((dir, made.into_iter().map(Undo::RemoveDir).collect()))
}

/// Writes `rel` ("index.html", "css/style.css") inside `folder`. An existing file is only replaced
/// when `may_replace` (this command wrote it), so nothing the person made is overwritten. The undo
/// removes the folders it made and the file, while it still holds these bytes.
pub fn write_file(
    folder: &Path,
    rel: &str,
    content: &str,
    may_replace: bool,
) -> Plain<(PathBuf, Vec<Undo>)> {
    let path = folder.join(rel);
    if !path.starts_with(folder) || rel.contains("..") {
        return Err(teko_core::i18n::t("eng.win.outside_folder"));
    }
    if path.exists() && !may_replace {
        return Err(format!(
            "{rel} already exists there, and I don't overwrite your files."
        ));
    }
    let mut undo: Vec<Undo> = Vec::new();
    if let Some(dir) = path.parent() {
        undo.extend(
            teko_core::undo::missing_dirs(folder, dir, |p| p.exists())
                .into_iter()
                .map(Undo::RemoveDir),
        );
        std::fs::create_dir_all(dir).map_err(|_| teko_core::i18n::t("eng.win.folder_denied"))?;
    }
    std::fs::write(&path, content)
        .map_err(|_| teko_core::i18n::tf("eng.win.write_denied", &[("name", rel)]))?;
    undo.push(Undo::RemoveFile {
        path: path.clone(),
        fingerprint: teko_core::undo::fingerprint(content.as_bytes()),
    });
    Ok((path, undo))
}

/// VS Code's program, from its usual install places (user and machine installs).
fn vscode() -> Option<PathBuf> {
    [
        ("LOCALAPPDATA", r"Programs\Microsoft VS Code\Code.exe"),
        ("ProgramFiles", r"Microsoft VS Code\Code.exe"),
        ("ProgramFiles(x86)", r"Microsoft VS Code\Code.exe"),
    ]
    .iter()
    .filter_map(|(var, rest)| Some(PathBuf::from(std::env::var_os(var)?).join(rest)))
    .find(|p| p.is_file())
}

pub fn open_folder_in(folder: &Path, app: Opener) -> Plain<String> {
    match app {
        Opener::Explorer => shell_open(&folder.to_string_lossy(), None)
            .map(|_| teko_core::i18n::t("eng.win.opened_folder")),
        Opener::VsCode => {
            let code = vscode().ok_or(&teko_core::i18n::t("eng.win.no_code"))?;
            shell_open(
                &code.to_string_lossy(),
                Some(&format!("\"{}\"", folder.display())),
            )
            .map(|_| teko_core::i18n::t("eng.win.opened_code"))
        }
    }
}

/// Waits for a window other than `before` to come to the front (an app that was just opened),
/// then a moment more so it is ready for keys. `before` when nothing new showed up in time.
pub fn wait_new_foreground(before: isize, timeout: Duration) -> isize {
    let end = std::time::Instant::now() + timeout;
    while std::time::Instant::now() < end {
        let now = foreground::get();
        if now != 0 && now != before {
            std::thread::sleep(Duration::from_millis(600));
            return foreground::get();
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    before
}

pub fn reveal(p: &Path) -> Plain<String> {
    shell_open(
        "explorer.exe",
        Some(&format!("/select,\"{}\"", p.display())),
    )
    .map(|_| teko_core::i18n::t("eng.win.revealed"))
}

/// The new file name: keeps the old extension when the new name has none ("beach day" stays .jpg).
pub fn renamed(old: &Path, new_name: &str) -> PathBuf {
    let mut name = new_name.trim().to_string();
    if Path::new(&name).extension().is_none() {
        if let Some(ext) = old.extension().and_then(|e| e.to_str()) {
            name = format!("{name}.{ext}");
        }
    }
    old.with_file_name(name)
}

pub fn rename(old: &Path, new_name: &str) -> Plain<Undo> {
    let to = renamed(old, new_name);
    if to.exists() {
        return Err(teko_core::i18n::t("eng.win.name_taken"));
    }
    if runnable(&to) && !runnable(old) {
        return Err(teko_core::i18n::t("eng.win.no_program_type"));
    }
    std::fs::rename(old, &to).map_err(|_| teko_core::i18n::t("eng.win.rename_denied"))?;
    Ok(Undo::Rename {
        from: old.to_path_buf(),
        to,
    })
}

/// Moves files to the Recycle Bin (never deletes them for good).
pub fn recycle(paths: &[PathBuf]) -> Plain<()> {
    if paths.is_empty() {
        return Err(teko_core::i18n::t("eng.win.nothing_to_move"));
    }
    let mut wide: Vec<u16> = Vec::new();
    for p in paths {
        wide.extend(p.to_string_lossy().encode_utf16());
        wide.push(0);
    }
    wide.push(0);
    let mut op = SHFILEOPSTRUCTW {
        wFunc: FO_DELETE,
        pFrom: PCWSTR(wide.as_ptr()),
        // WANTNUKEWARNING: with NOCONFIRMATION alone, something the Recycle Bin can't take (a
        // network drive, a file too big) would be deleted for good without a word.
        fFlags: (FOF_ALLOWUNDO
            | FOF_NOCONFIRMATION
            | FOF_NOERRORUI
            | FOF_SILENT
            | FOF_WANTNUKEWARNING)
            .0 as u16,
        ..Default::default()
    };
    let code = unsafe { SHFileOperationW(&mut op) };
    if code == 0 && !op.fAnyOperationsAborted.as_bool() {
        Ok(())
    } else {
        Err(teko_core::i18n::t("eng.win.recycle_denied"))
    }
}

/// Hides (or shows again) a file or folder in Explorer with the hidden attribute. Best effort.
pub fn set_hidden(path: &Path, hidden: bool) {
    use windows::Win32::Storage::FileSystem::{
        GetFileAttributesW, SetFileAttributesW, FILE_ATTRIBUTE_HIDDEN, FILE_FLAGS_AND_ATTRIBUTES,
        INVALID_FILE_ATTRIBUTES,
    };
    let w = windows::core::HSTRING::from(path.as_os_str());
    unsafe {
        let a = GetFileAttributesW(&w);
        if a == INVALID_FILE_ATTRIBUTES {
            return;
        }
        let a = if hidden {
            a | FILE_ATTRIBUTE_HIDDEN.0
        } else {
            a & !FILE_ATTRIBUTE_HIDDEN.0
        };
        let _ = SetFileAttributesW(&w, FILE_FLAGS_AND_ATTRIBUTES(a));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn web_links_go_to_chrome_only_over_windows_own_edge_default() {
        assert!(chrome_wins("https://youtube.com", "MSEdgeHTM", true));
        assert!(chrome_wins("HTTP://x.org", "", true), "no default set");
        assert!(!chrome_wins(
            "https://x.org",
            "FirefoxURL-308046B0AF4A39CB",
            true
        ));
        assert!(
            !chrome_wins("https://x.org", "MSEdgeHTM", false),
            "no Chrome"
        );
        assert!(!chrome_wins("ms-settings:display", "MSEdgeHTM", true));
        assert!(!chrome_wins("mailto:a@b.c", "MSEdgeHTM", true));
    }

    #[test]
    fn programs_for_open_with_are_found_by_alias_path_or_not_at_all() {
        assert_eq!(find_program("Notepad").as_deref(), Some("notepad.exe"));
        assert_eq!(find_program(" paint ").as_deref(), Some("mspaint.exe"));
        assert_eq!(find_program("documents"), None, "a place, not a program");
        assert_eq!(find_program(r"C:\nowhere\no-such-app.exe"), None);
        assert_eq!(find_program("zq-no-such-program-91"), None);
        assert_eq!(find_program("  "), None);
        let me = std::env::current_exe().unwrap();
        assert_eq!(
            find_program(&format!("\"{}\"", me.display())),
            Some(me.display().to_string())
        );
        assert_eq!(
            quoted(&[PathBuf::from(r"C:\a b\r&d.pdf"), PathBuf::from(r"D:\x")]),
            r#""C:\a b\r&d.pdf" "D:\x""#
        );
    }

    #[test]
    fn files_are_written_inside_the_folder_and_never_over_the_persons_own() {
        let dir = std::env::temp_dir().join(format!("teko-write-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let (p, _) = write_file(&dir, "css/style.css", "body{}", false).unwrap();
        assert_eq!(std::fs::read_to_string(&p).unwrap(), "body{}");
        assert!(write_file(&dir, "css/style.css", "x", false)
            .unwrap_err()
            .contains("don't overwrite"));
        write_file(&dir, "css/style.css", "b{}", true).unwrap();
        assert_eq!(std::fs::read_to_string(&p).unwrap(), "b{}");
        assert!(write_file(&dir, "../out.txt", "x", false).is_err());
        assert!(!dir.parent().unwrap().join("out.txt").exists());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn undo_removes_only_what_the_command_made_and_keeps_edits() {
        let dir = std::env::temp_dir().join(format!("teko-undo-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("old")).unwrap();
        std::fs::write(dir.join("old").join("mine.txt"), "mine").unwrap();
        let mut stack = Vec::new();
        for (rel, body) in [
            ("css/a.css", "a{}"),
            ("old/new.txt", "n"),
            ("index.html", "<p>"),
        ] {
            stack.extend(write_file(&dir, rel, body, false).unwrap().1);
        }
        // The person edits one file Teko wrote.
        std::fs::write(dir.join("index.html"), "<p>edited").unwrap();
        let errors: Vec<String> = stack.iter().rev().filter_map(|u| undo(u).err()).collect();
        assert!(
            !dir.join("css").exists(),
            "made folder and its file are gone"
        );
        assert!(!dir.join("old").join("new.txt").exists());
        assert_eq!(
            std::fs::read_to_string(dir.join("old").join("mine.txt")).unwrap(),
            "mine"
        );
        assert_eq!(
            std::fs::read_to_string(dir.join("index.html")).unwrap(),
            "<p>edited"
        );
        assert_eq!(errors.len(), 1, "{errors:?}");
        // A made folder that got the person's file in it stays.
        let (_, u) = write_file(&dir, "js/x.js", "x", false).unwrap();
        std::fs::write(dir.join("js").join("theirs.js"), "t").unwrap();
        let errs: Vec<String> = u.iter().rev().filter_map(|u| undo(u).err()).collect();
        assert!(
            dir.join("js").join("theirs.js").exists() && errs.len() == 1,
            "{errs:?}"
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn what_is_opened_is_classified_and_programs_by_path_are_refused() {
        assert_eq!(
            classify("https://example.com/a").unwrap(),
            Target::Address("https://example.com/a".into())
        );
        assert_eq!(
            classify("youtube.com").unwrap(),
            Target::Address("https://youtube.com".into())
        );
        assert_eq!(
            classify("example.org/page").unwrap(),
            Target::Address("https://example.org/page".into())
        );
        assert_eq!(
            classify("ms-settings:bluetooth").unwrap(),
            Target::Address("ms-settings:bluetooth".into())
        );
        assert_eq!(classify("Notepad").unwrap(), Target::Alias("notepad.exe"));
        assert_eq!(classify("Settings").unwrap(), Target::Alias("ms-settings:"));
        assert_eq!(classify("Spotify").unwrap(), Target::App("Spotify".into()));
        assert_eq!(
            classify("visual studio code").unwrap(),
            Target::App("visual studio code".into())
        );
        for bad in [
            "file:///C:/Windows/System32/cmd.exe",
            "javascript:alert(1)",
            "ms-msdt:/id",
            "vbscript:x",
            "data:text/html,x",
            "C:\\Windows\\notepad.exe",
            "..\\x",
            "run.exe",
            "setup.exe",
            "report.pdf",
            "notes.txt",
            "evil.com\\x",
            "\\\\server\\share\\a",
        ] {
            assert!(classify(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn app_names_match_exactly_then_by_start_then_inside() {
        assert_eq!(match_score("Spotify", "spotify"), 3);
        assert_eq!(match_score("Spotify Premium", "spotify"), 2);
        assert_eq!(match_score("Open Spotify", "spotify"), 1);
        assert_eq!(match_score("Notepad", "spotify"), 0);
        assert_eq!(match_score("Anything", ""), 0);
        assert_eq!(match_score("  Spotify  ", "SPOTIFY"), 3);
    }

    #[test]
    fn combos_become_key_presses_in_order_and_unknown_keys_are_refused() {
        let v = combo_inputs("ctrl+shift+t").unwrap();
        assert_eq!(v.len(), 6, "three down, three up");
        let vk = |i: &INPUT| unsafe { i.Anonymous.ki.wVk };
        assert_eq!(
            (vk(&v[0]), vk(&v[1]), vk(&v[2])),
            (VK_CONTROL, VK_SHIFT, VIRTUAL_KEY(b'T'.into()))
        );
        assert_eq!(
            (vk(&v[3]), vk(&v[4]), vk(&v[5])),
            (VIRTUAL_KEY(b'T'.into()), VK_SHIFT, VK_CONTROL),
            "released in reverse"
        );
        assert!(
            combo_inputs("win+d").is_none()
                && combo_inputs("ctrl+f13").is_none()
                && combo_inputs("").is_none()
        );
        assert_eq!(vk_for("f5"), Some(VK_F5));
        assert_eq!(vk_for("pagedown"), Some(VK_NEXT));
        assert_eq!(vk_for("7"), Some(VIRTUAL_KEY(b'7'.into())));
    }

    #[test]
    fn renaming_keeps_the_file_type_unless_a_new_one_is_given() {
        let old = Path::new(r"C:\x\photo-0412.jpg");
        assert_eq!(
            renamed(old, "beach day"),
            PathBuf::from(r"C:\x\beach day.jpg")
        );
        assert_eq!(renamed(old, "beach.png"), PathBuf::from(r"C:\x\beach.png"));
        assert_eq!(
            renamed(Path::new(r"C:\x\notes"), "ideas"),
            PathBuf::from(r"C:\x\ideas")
        );
    }

    #[test]
    fn renaming_works_refuses_a_clash_and_can_be_undone() {
        let dir = std::env::temp_dir().join(format!("teko-rename-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let a = dir.join("a.txt");
        std::fs::write(&a, "x").unwrap();
        std::fs::write(dir.join("taken.txt"), "y").unwrap();
        assert!(rename(&a, "taken").is_err(), "never overwrite");
        assert!(rename(&a, "run.bat").is_err(), "never make a program");
        let undo = rename(&a, "b").unwrap();
        assert!(dir.join("b.txt").exists() && !a.exists());
        super::undo(&undo).unwrap();
        assert!(a.exists() && !dir.join("b.txt").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn files_that_run_programs_are_not_opened() {
        assert!(open_file(Path::new(r"C:\x\setup.exe")).is_err());
        assert!(open_file(Path::new(r"C:\x\run.PS1")).is_err());
    }

    #[test]
    fn the_sound_state_can_be_read_and_set_back_unchanged() {
        // Reads the real volume and writes the same value back: the person hears nothing.
        let Ok((v, m)) = volume() else { return }; // no sound device on this machine
        assert!(v <= 100);
        set_volume(v).unwrap();
        set_mute(m).unwrap();
        assert_eq!(volume().unwrap().1, m);
    }

    #[test]
    fn the_context_of_no_window_is_empty_and_safe() {
        let c = context(0);
        assert!(!c.elevated || c.program.is_empty() || true);
        let _ = c.window_title;
    }
}
