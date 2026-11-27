//! Voice commands: what the AI may ask Pebble to do, checked before anything runs.
//!
//! The AI answers with function calls; every call is untrusted text. This module turns them into
//! a [`Plan`] of typed [`Step`]s (or says why not), decides which steps need the person's OK,
//! and refuses what must never be done. No Windows calls here: the window code runs the steps.

use serde_json::{json, Value};

/// A request with more steps than this is refused as probably confused.
pub const MAX_STEPS: usize = 12;
/// The longest text Pebble will type for the person in one step.
pub const MAX_TYPE_CHARS: usize = 500;
const MAX_TIMER_SECS: u32 = 24 * 3600;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MuteMode {
    On,
    Off,
    Toggle,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WindowAction {
    Minimize,
    Maximize,
    Restore,
    Close,
    SnapLeft,
    SnapRight,
    ShowDesktop,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MediaAction {
    PlayPause,
    Next,
    Previous,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileAction {
    Open,
    Reveal,
    Rename,
    Recycle,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Step {
    /// What the AI understood the person said; shown, never acted on.
    Heard(String),
    VolumeSet(u8),
    VolumeChange(i8),
    Mute(MuteMode),
    Open(String),
    Window(WindowAction),
    Media(MediaAction),
    TypeText(String),
    Press(String),
    Keys(String),
    Files {
        query: String,
        action: FileAction,
        new_name: Option<String>,
    },
    Timer {
        seconds: u32,
        label: String,
    },
    Lock,
    /// Show the person the way to `goal` on their screen (the Guide feature).
    Guide(String),
    /// Let the person mark something on screen, then ask about it (Highlight and ask).
    Highlight,
    Refuse(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Risk {
    /// Runs without asking: easy to undo or harmless.
    Safe,
    /// Cannot be undone or reaches other people: the person must say yes first.
    Ask,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PlanError {
    Empty,
    TooManySteps,
    /// The AI called a function that does not exist, or with arguments that do not fit.
    Invalid(String),
}

/// One function call as the AI sent it.
#[derive(Clone, Debug)]
pub struct Call {
    pub name: String,
    pub args: Value,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Plan {
    pub steps: Vec<Step>,
}

/// Words in a button or menu name that mean the click cannot be taken back or reaches someone.
const RISKY_WORDS: [&str; 22] = [
    "send",
    "submit",
    "pay",
    "purchase",
    "buy",
    "order",
    "delete",
    "remove",
    "confirm",
    "install",
    "uninstall",
    "sign out",
    "log out",
    "logout",
    "transfer",
    "checkout",
    "unsubscribe",
    "format",
    "erase",
    "reset",
    "empty",
    "publish",
];

/// Page or window titles that mean money or credentials are involved: nothing is typed or pressed there.
const PROTECTED_TITLES: [&str; 14] = [
    "bank",
    "paypal",
    "checkout",
    "payment",
    "stripe",
    "credit card",
    "card number",
    "iban",
    "cvv",
    "wallet",
    "password",
    "sign in",
    "log in",
    "login",
];

/// Programs where typing is the same as running something: never typed into or pressed.
const SHELLS: [&str; 11] = [
    "cmd.exe",
    "powershell.exe",
    "pwsh.exe",
    "windowsterminal.exe",
    "wt.exe",
    "conhost.exe",
    "bash.exe",
    "wsl.exe",
    "mintty.exe",
    "regedit.exe",
    "mmc.exe",
];

/// File types that run code. Pebble never opens one by a path the AI made up.
const RUNNABLE: [&str; 10] = [
    "exe", "bat", "cmd", "ps1", "vbs", "js", "msi", "scr", "com", "reg",
];

fn text_arg(a: &Value, key: &str, max: usize) -> Result<String, PlanError> {
    let t = a[key].as_str().map(str::trim).unwrap_or_default();
    if t.is_empty()
        || t.chars().count() > max
        || t.chars().any(|c| c.is_control() && c != '\n' && c != '\t')
    {
        return Err(PlanError::Invalid(format!(
            "`{key}` is missing or not usable"
        )));
    }
    Ok(t.to_string())
}

fn invalid<T>(what: &str) -> Result<T, PlanError> {
    Err(PlanError::Invalid(what.into()))
}

impl Step {
    fn from_call(c: &Call) -> Result<Step, PlanError> {
        let a = &c.args;
        Ok(match c.name.as_str() {
            "heard" => Step::Heard(text_arg(a, "text", 300)?),
            "volume" => match (a["set"].as_i64(), a["change"].as_i64()) {
                (Some(v), None) if (0..=100).contains(&v) => Step::VolumeSet(v as u8),
                (None, Some(d)) if (-100..=100).contains(&d) && d != 0 => {
                    Step::VolumeChange(d as i8)
                }
                _ => return invalid("volume needs `set` 0-100 or a non-zero `change`"),
            },
            "mute" => Step::Mute(match a["mode"].as_str() {
                Some("on") => MuteMode::On,
                Some("off") => MuteMode::Off,
                Some("toggle") => MuteMode::Toggle,
                _ => return invalid("mute mode"),
            }),
            "open" => {
                let t = text_arg(a, "target", 300)?;
                let ext = t.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
                if t.contains(['\\', '/']) && !t.contains("://") && RUNNABLE.contains(&ext.as_str())
                {
                    return invalid("Pebble does not run programs by path");
                }
                Step::Open(t)
            }
            "window" => Step::Window(match a["action"].as_str() {
                Some("minimize") => WindowAction::Minimize,
                Some("maximize") => WindowAction::Maximize,
                Some("restore") => WindowAction::Restore,
                Some("close") => WindowAction::Close,
                Some("snap_left") => WindowAction::SnapLeft,
                Some("snap_right") => WindowAction::SnapRight,
                Some("show_desktop") => WindowAction::ShowDesktop,
                _ => return invalid("window action"),
            }),
            "media" => Step::Media(match a["action"].as_str() {
                Some("play_pause") => MediaAction::PlayPause,
                Some("next") => MediaAction::Next,
                Some("previous") => MediaAction::Previous,
                _ => return invalid("media action"),
            }),
            "type_text" => Step::TypeText(text_arg(a, "text", MAX_TYPE_CHARS)?),
            "press" => Step::Press(text_arg(a, "name", 120)?),
            "keys" => Step::Keys(
                normalize_combo(a["combo"].as_str().unwrap_or_default()).ok_or_else(|| {
                    PlanError::Invalid("that key combination is not allowed".into())
                })?,
            ),
            "files" => {
                let action = match a["action"].as_str().unwrap_or("open") {
                    "open" => FileAction::Open,
                    "reveal" => FileAction::Reveal,
                    "rename" => FileAction::Rename,
                    "recycle" => FileAction::Recycle,
                    _ => return invalid("file action"),
                };
                let new_name = if action == FileAction::Rename {
                    let n = text_arg(a, "new_name", 150)?;
                    if n.contains(['\\', '/', ':', '*', '?', '"', '<', '>', '|'])
                        || n == "."
                        || n == ".."
                    {
                        return invalid("that is not a file name");
                    }
                    Some(n)
                } else {
                    None
                };
                Step::Files {
                    query: text_arg(a, "query", 120)?,
                    action,
                    new_name,
                }
            }
            "timer" => {
                let s = a["seconds"]
                    .as_u64()
                    .filter(|s| (1..=u64::from(MAX_TIMER_SECS)).contains(s));
                Step::Timer {
                    seconds: s.ok_or_else(|| PlanError::Invalid("timer seconds".into()))? as u32,
                    label: a["label"]
                        .as_str()
                        .unwrap_or("")
                        .trim()
                        .chars()
                        .take(60)
                        .collect(),
                }
            }
            "lock" => Step::Lock,
            "highlight" => Step::Highlight,
            "guide" => Step::Guide(text_arg(a, "goal", 200)?),
            "refuse" => Step::Refuse(text_arg(a, "reason", 300)?),
            other => return Err(PlanError::Invalid(format!("unknown function {other}"))),
        })
    }

    /// Does this step need the person's OK, and why.
    pub fn risk(&self) -> Risk {
        match self {
            Step::Files {
                action: FileAction::Recycle,
                ..
            } => Risk::Ask,
            Step::Window(WindowAction::Close) => Risk::Ask,
            Step::Press(name) => {
                let n = name.to_lowercase();
                if RISKY_WORDS.iter().any(|w| {
                    n.split(|c: char| !c.is_alphanumeric() && c != ' ')
                        .any(|part| part.contains(w))
                }) {
                    Risk::Ask
                } else {
                    Risk::Safe
                }
            }
            // Typed text goes wherever the cursor is, possibly to another person.
            Step::TypeText(t) if t.chars().count() > 200 => Risk::Ask,
            Step::Keys(k) if k.ends_with("enter") || k.contains("delete") => Risk::Ask,
            _ => Risk::Safe,
        }
    }

    /// Plain words for the steps list.
    pub fn describe(&self) -> String {
        match self {
            Step::Heard(t) => format!("“{t}”"),
            Step::VolumeSet(v) => format!("Volume to {v}%"),
            Step::VolumeChange(d) => format!(
                "Volume {} {}%",
                if *d > 0 { "up" } else { "down" },
                d.unsigned_abs()
            ),
            Step::Mute(MuteMode::On) => "Mute".into(),
            Step::Mute(MuteMode::Off) => "Unmute".into(),
            Step::Mute(MuteMode::Toggle) => "Mute or unmute".into(),
            Step::Open(t) => format!("Open {t}"),
            Step::Window(a) => match a {
                WindowAction::Minimize => "Minimise the window",
                WindowAction::Maximize => "Maximise the window",
                WindowAction::Restore => "Restore the window",
                WindowAction::Close => "Close the window",
                WindowAction::SnapLeft => "Snap the window left",
                WindowAction::SnapRight => "Snap the window right",
                WindowAction::ShowDesktop => "Show the desktop",
            }
            .into(),
            Step::Media(a) => match a {
                MediaAction::PlayPause => "Play or pause",
                MediaAction::Next => "Next track",
                MediaAction::Previous => "Previous track",
            }
            .into(),
            Step::TypeText(t) => format!("Type “{}”", t.chars().take(40).collect::<String>()),
            Step::Press(n) => format!("Press “{n}”"),
            Step::Keys(k) => format!("Press {k}"),
            Step::Files {
                query,
                action,
                new_name,
            } => match action {
                FileAction::Open => format!("Open the file “{query}”"),
                FileAction::Reveal => format!("Show “{query}” in its folder"),
                FileAction::Rename => {
                    format!("Rename “{query}” to {}", new_name.as_deref().unwrap_or(""))
                }
                FileAction::Recycle => format!("Move “{query}” to the Recycle Bin"),
            },
            Step::Timer { seconds, label } => format!(
                "Timer {}{}",
                human_duration(*seconds),
                if label.is_empty() {
                    String::new()
                } else {
                    format!(" for {label}")
                }
            ),
            Step::Lock => "Lock the PC".into(),
            Step::Highlight => "Mark something on screen".into(),
            Step::Guide(goal) => format!("Show you how: {goal}"),
            Step::Refuse(_) => "Can’t do that".into(),
        }
    }
}

fn human_duration(s: u32) -> String {
    match s {
        s if s < 90 => format!("{s} s"),
        s if s < 5400 => format!("{} min", (s + 30) / 60),
        s => format!("{:.1} h", f64::from(s) / 3600.0),
    }
}

const KEYS: [&str; 14] = [
    "enter",
    "tab",
    "escape",
    "backspace",
    "delete",
    "space",
    "up",
    "down",
    "left",
    "right",
    "home",
    "end",
    "pageup",
    "pagedown",
];
const MODS: [&str; 3] = ["ctrl", "alt", "shift"];

/// A combination like "ctrl+s" in canonical form, or None when it is not allowed: Alt+F4 and every
/// Windows-key combination are refused, and so is anything that is not a plain key.
pub fn normalize_combo(raw: &str) -> Option<String> {
    let parts: Vec<String> = raw
        .to_lowercase()
        .split('+')
        .map(|p| p.trim().to_string())
        .collect();
    let (key, mods) = parts.split_last()?;
    if parts.iter().any(String::is_empty) || mods.iter().any(|m| !MODS.contains(&m.as_str())) {
        return None;
    }
    let mut seen = std::collections::HashSet::new();
    if !mods.iter().all(|m| seen.insert(m.clone())) {
        return None;
    }
    let function_key = key
        .strip_prefix('f')
        .and_then(|n| n.parse::<u8>().ok())
        .is_some_and(|n| (1..=12).contains(&n));
    let single = key.chars().count() == 1 && key.chars().all(|c| c.is_ascii_alphanumeric());
    if !(KEYS.contains(&key.as_str()) || function_key || single) {
        return None;
    }
    if mods.contains(&"alt".to_string()) && key == "f4" {
        return None;
    }
    let combo = mods
        .iter()
        .cloned()
        .chain(std::iter::once(key.clone()))
        .collect::<Vec<_>>()
        .join("+");
    // Chords Windows keeps for itself (security screen, Task Manager): never sent by a program.
    if ["ctrl+alt+delete", "ctrl+shift+escape", "ctrl+alt+escape"].contains(&combo.as_str()) {
        return None;
    }
    Some(combo)
}

impl Plan {
    /// Turns the AI's function calls into a plan, or says why they cannot be one.
    pub fn from_calls(calls: &[Call]) -> Result<Plan, PlanError> {
        if calls.is_empty() {
            return Err(PlanError::Empty);
        }
        if calls.len() > MAX_STEPS + 1 {
            return Err(PlanError::TooManySteps);
        }
        let steps = calls
            .iter()
            .map(Step::from_call)
            .collect::<Result<Vec<_>, _>>()?;
        let acting = steps
            .iter()
            .filter(|s| !matches!(s, Step::Heard(_)))
            .count();
        if acting == 0 {
            return Err(PlanError::Empty);
        }
        if acting > MAX_STEPS {
            return Err(PlanError::TooManySteps);
        }
        // A step the same as the one before it, three times, is a stuck model.
        if steps
            .windows(3)
            .any(|w| w[0] == w[1] && w[1] == w[2] && !matches!(w[0], Step::Heard(_)))
        {
            return Err(PlanError::Invalid(
                "the same step three times in a row".into(),
            ));
        }
        Ok(Plan { steps })
    }

    pub fn heard(&self) -> Option<&str> {
        self.steps.iter().find_map(|s| {
            if let Step::Heard(t) = s {
                Some(t.as_str())
            } else {
                None
            }
        })
    }

    /// The steps that act (without the heard line).
    pub fn actions(&self) -> impl Iterator<Item = &Step> {
        self.steps.iter().filter(|s| !matches!(s, Step::Heard(_)))
    }

    /// If the AI refused, its reason.
    pub fn refusal(&self) -> Option<&str> {
        self.steps.iter().find_map(|s| {
            if let Step::Refuse(r) = s {
                Some(r.as_str())
            } else {
                None
            }
        })
    }

    /// The steps that need a yes, in order; empty when the whole plan can just run.
    pub fn needs_ok(&self) -> Vec<&Step> {
        self.actions().filter(|s| s.risk() == Risk::Ask).collect()
    }
}

/// Where the command would act, for the refusal rules.
#[derive(Clone, Debug, Default)]
pub struct Context {
    pub window_title: String,
    pub program: String,
    pub elevated: bool,
    pub focused_is_password: bool,
}

/// Why a step must not run here, in plain words; None when it may.
pub fn refusal_for(step: &Step, ctx: &Context) -> Option<String> {
    let touches_screen = matches!(step, Step::TypeText(_) | Step::Press(_) | Step::Keys(_));
    if touches_screen {
        if ctx.focused_is_password {
            return Some("I don't type into or press things on password fields.".into());
        }
        if ctx.elevated {
            return Some(
                "That window runs as administrator, and Windows doesn't let me act in it.".into(),
            );
        }
        let program = ctx.program.to_lowercase();
        if SHELLS.contains(&program.as_str()) {
            return Some("That is a command line or system tool. Typing there is the same as running programs, so I don't.".into());
        }
        let title = ctx.window_title.to_lowercase();
        if PROTECTED_TITLES.iter().any(|w| title.contains(w)) {
            return Some(
                "That looks like a payment, bank or sign-in page. I don't touch those; you do."
                    .into(),
            );
        }
    }
    None
}

/// One thing the person is asked to approve, in plain words.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ask {
    pub step: usize,
    pub title: String,
    pub detail: String,
}

/// A plan that has been checked against the screen and the file system, ready to run.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Prepared {
    pub plan: Plan,
    /// For each step: the files it works on (only `Files` steps have any), as full paths.
    pub files: Vec<Vec<String>>,
    /// Empty: just run. Otherwise show these together, once, and wait for a yes.
    pub ask: Vec<Ask>,
}

const MAX_FILES: usize = 10;

fn file_name(path: &str) -> &str {
    path.rsplit(['\\', '/']).next().unwrap_or(path)
}

fn stem(path: &str) -> String {
    let n = file_name(path);
    n.rsplit_once('.').map_or(n, |(a, _)| a).to_lowercase()
}

/// Checks a plan before anything runs: the AI's own refusal, the rules for where it would act,
/// and which files each file step means (`find` gives the best match first). Err is the reason
/// to say out loud; nothing has been done.
pub fn prepare(
    plan: Plan,
    ctx: &Context,
    find: &dyn Fn(&str) -> Vec<String>,
) -> Result<Prepared, String> {
    if let Some(reason) = plan.refusal() {
        return Err(reason.to_string());
    }
    let mut files = vec![Vec::new(); plan.steps.len()];
    let mut ask = Vec::new();
    for (i, step) in plan.steps.iter().enumerate() {
        if let Some(why) = refusal_for(step, ctx) {
            return Err(why);
        }
        let Step::Files { query, action, .. } = step else {
            if step.risk() == Risk::Ask {
                ask.push(Ask {
                    step: i,
                    title: step.describe(),
                    detail: risk_detail(step),
                });
            }
            continue;
        };
        let hits = find(query);
        if hits.is_empty() {
            return Err(format!(
                "I couldn't find a file called \u{201c}{query}\u{201d}."
            ));
        }
        let chosen: Vec<String> = match action {
            FileAction::Open | FileAction::Reveal => vec![hits[0].clone()],
            FileAction::Rename => {
                let exact: Vec<&String> = hits
                    .iter()
                    .filter(|h| stem(h) == query.to_lowercase())
                    .collect();
                match (hits.len(), exact.len()) {
                    (1, _) => vec![hits[0].clone()],
                    (_, 1) => vec![exact[0].clone()],
                    _ => {
                        let names: Vec<&str> = hits.iter().take(4).map(|h| file_name(h)).collect();
                        return Err(format!(
                            "Several files match \u{201c}{query}\u{201d}: {}. Tell me which one.",
                            names.join(", ")
                        ));
                    }
                }
            }
            FileAction::Recycle => {
                if hits.len() > MAX_FILES {
                    return Err(format!(
                        "{} files match \u{201c}{query}\u{201d}. Be more specific and I'll do it.",
                        hits.len()
                    ));
                }
                hits
            }
        };
        if step.risk() == Risk::Ask {
            let names: Vec<&str> = chosen.iter().map(|p| file_name(p)).collect();
            let how_many = if names.len() == 1 {
                "1 file".to_string()
            } else {
                format!("{} files", names.len())
            };
            ask.push(Ask {
                step: i,
                title: format!("Move {how_many} to the Recycle Bin?"),
                detail: format!(
                    "{}. They go to the Recycle Bin; you can bring them back from there.",
                    names.join(", ")
                ),
            });
        }
        files[i] = chosen;
    }
    Ok(Prepared { plan, files, ask })
}

fn risk_detail(step: &Step) -> String {
    match step {
        Step::Window(WindowAction::Close) => {
            "Anything not saved in that window may be lost.".into()
        }
        Step::Press(n) => format!(
            "\u{201c}{n}\u{201d} may send, delete or confirm something that can't be taken back."
        ),
        Step::TypeText(t) => format!(
            "Types {} characters wherever the cursor is.",
            t.chars().count()
        ),
        Step::Keys(k) => format!("Presses {k} in the current window."),
        _ => "This can't be undone.".into(),
    }
}

/// The function declarations for the AI (Gemini's format), so the schema lives next to the checks.
pub fn declarations() -> Value {
    let s = |d: &str| json!({"type": "string", "description": d});
    json!([{ "functionDeclarations": [
        {"name": "heard", "description": "ALWAYS call this first: the request as the person said it, in their words.", "parameters": {"type": "object", "properties": {"text": s("what was said")}, "required": ["text"]}},
        {"name": "volume", "description": "Set the system volume to a percent (0-100), or change it by a signed amount.", "parameters": {"type": "object", "properties": {"set": {"type": "integer"}, "change": {"type": "integer"}}}},
        {"name": "mute", "description": "Mute, unmute or toggle the sound.", "parameters": {"type": "object", "properties": {"mode": {"type": "string", "enum": ["on", "off", "toggle"]}}, "required": ["mode"]}},
        {"name": "open", "description": "Open an app, a website (full address), or a Windows settings page (ms-settings:...) by name.", "parameters": {"type": "object", "properties": {"target": s("app name or address")}, "required": ["target"]}},
        {"name": "window", "description": "Act on the focused window.", "parameters": {"type": "object", "properties": {"action": {"type": "string", "enum": ["minimize", "maximize", "restore", "close", "snap_left", "snap_right", "show_desktop"]}}, "required": ["action"]}},
        {"name": "media", "description": "Media keys.", "parameters": {"type": "object", "properties": {"action": {"type": "string", "enum": ["play_pause", "next", "previous"]}}, "required": ["action"]}},
        {"name": "type_text", "description": "Type text into the focused field.", "parameters": {"type": "object", "properties": {"text": s("the text")}, "required": ["text"]}},
        {"name": "press", "description": "Press a button, menu item, tab or link in the focused window by its visible name.", "parameters": {"type": "object", "properties": {"name": s("the visible name")}, "required": ["name"]}},
        {"name": "keys", "description": "Press a key combination such as ctrl+s. Never windows-key combinations or alt+f4.", "parameters": {"type": "object", "properties": {"combo": s("e.g. ctrl+s")}, "required": ["combo"]}},
        {"name": "files", "description": "Work with a file found by name on this PC: open it, show it in its folder, rename it, or move it to the Recycle Bin. Never invent paths.", "parameters": {"type": "object", "properties": {"query": s("part of the file name"), "action": {"type": "string", "enum": ["open", "reveal", "rename", "recycle"]}, "new_name": s("only for rename")}, "required": ["query", "action"]}},
        {"name": "timer", "description": "Start a timer.", "parameters": {"type": "object", "properties": {"seconds": {"type": "integer"}, "label": s("what it is for")}, "required": ["seconds"]}},
        {"name": "lock", "description": "Lock the PC.", "parameters": {"type": "object", "properties": {}}},
        {"name": "highlight", "description": "Let the person mark something on their screen with the pointer and then say or pick what to do with it (\"highlight this\", \"let me show you something\", \"mark this on my screen\").", "parameters": {"type": "object", "properties": {}}},
        {"name": "guide", "description": "Use when the person asks HOW to do something, WHERE something is, or asks to be shown, guided or taught a program or setting (\"show me how to\", \"where do I find\", \"teach me\", \"guide me\"). Teko then points at the controls on their screen step by step. Do not use it when they only want something done for them.", "parameters": {"type": "object", "properties": {"goal": s("what they want to learn to do, in their words")}, "required": ["goal"]}},
        {"name": "refuse", "description": "Use when the request is unsafe or impossible: payments, banking, passwords, administrator windows, running programs by path.", "parameters": {"type": "object", "properties": {"reason": s("one plain sentence for the person")}, "required": ["reason"]}}
    ]}])
}

/// The instruction that goes with the function list.
pub const SYSTEM: &str = "You control a Windows PC for the person who is speaking to you. Answer ONLY with function calls, in the order they must run. \
Always call `heard` first. Work out EVERY separate thing the person asked for and make one call for each; a request with two parts needs two calls. \
When the person asks how to do something, where something is, or to be shown or taught, call `guide` with their goal instead of doing it. Prefer the simplest function: `open` for apps, sites and settings pages, `volume`/`mute`/`media`/`window` for those, `files` for anything about a file, `press` for a button in the current window. \
Never invent file paths, passwords or addresses you do not know. If the request is unsafe or impossible, call `refuse` with a short plain reason.";

#[cfg(test)]
mod tests {
    use super::*;

    fn call(name: &str, args: Value) -> Call {
        Call {
            name: name.into(),
            args,
        }
    }
    fn heard() -> Call {
        call("heard", json!({"text": "do it"}))
    }

    #[test]
    fn highlight_this_becomes_one_safe_step() {
        let p = Plan::from_calls(&[heard(), call("highlight", json!({}))]).unwrap();
        assert_eq!(
            p.actions().cloned().collect::<Vec<_>>(),
            vec![Step::Highlight]
        );
        assert!(p.needs_ok().is_empty());
        assert_eq!(Step::Highlight.describe(), "Mark something on screen");
    }

    #[test]
    fn a_how_to_request_becomes_one_safe_guide_step() {
        let p = Plan::from_calls(&[
            heard(),
            call("guide", json!({"goal": "  change the wallpaper "})),
        ])
        .unwrap();
        let steps = p.actions().cloned().collect::<Vec<_>>();
        assert_eq!(steps, vec![Step::Guide("change the wallpaper".into())]);
        assert_eq!(steps[0].describe(), "Show you how: change the wallpaper");
        assert!(
            p.needs_ok().is_empty(),
            "pointing at things never needs an approval"
        );
        assert!(matches!(
            Plan::from_calls(&[call("guide", json!({}))]),
            Err(PlanError::Invalid(_))
        ));
        assert!(SYSTEM.contains("`guide`"));
    }

    #[test]
    fn a_two_part_request_becomes_two_steps_after_what_was_heard() {
        let p = Plan::from_calls(&[
            heard(),
            call("volume", json!({"set": 30})),
            call("open", json!({"target": "Spotify"})),
        ])
        .unwrap();
        assert_eq!(p.heard(), Some("do it"));
        assert_eq!(
            p.actions().cloned().collect::<Vec<_>>(),
            vec![Step::VolumeSet(30), Step::Open("Spotify".into())]
        );
        assert!(p.needs_ok().is_empty() && p.refusal().is_none());
    }

    #[test]
    fn nothing_but_heard_is_not_a_plan_and_neither_is_nothing() {
        assert_eq!(Plan::from_calls(&[]).unwrap_err(), PlanError::Empty);
        assert_eq!(Plan::from_calls(&[heard()]).unwrap_err(), PlanError::Empty);
    }

    #[test]
    fn the_ai_is_untrusted_every_argument_is_checked() {
        let bad = [
            call("volume", json!({"set": 101})),
            call("volume", json!({"set": -1})),
            call("volume", json!({"set": 30, "change": 5})),
            call("volume", json!({})),
            call("volume", json!({"change": 0})),
            call("volume", json!({"set": "loud"})),
            call("mute", json!({"mode": "maybe"})),
            call("open", json!({})),
            call("open", json!({"target": "   "})),
            call(
                "open",
                json!({"target": "C:\\Users\\me\\Downloads\\setup.exe"}),
            ),
            call("open", json!({"target": "..\\run.bat"})),
            call("window", json!({"action": "explode"})),
            call("keys", json!({"combo": "alt+f4"})),
            call("keys", json!({"combo": "win+r"})),
            call("keys", json!({"combo": "ctrl+alt+delete"})),
            call("keys", json!({"combo": ""})),
            call("files", json!({"query": "x", "action": "rename"})),
            call(
                "files",
                json!({"query": "x", "action": "rename", "new_name": "..\\evil"}),
            ),
            call(
                "files",
                json!({"query": "x", "action": "rename", "new_name": ".."}),
            ),
            call("files", json!({"query": "x", "action": "format"})),
            call("timer", json!({"seconds": 0})),
            call("timer", json!({"seconds": 999999})),
            call("press", json!({"name": "a".repeat(200)})),
            call("type_text", json!({"text": "x".repeat(501)})),
            call("rm_rf", json!({})),
            call("heard", json!({"text": "ok\u{0007}"})),
        ];
        for c in bad {
            assert!(
                matches!(
                    Plan::from_calls(std::slice::from_ref(&c)),
                    Err(PlanError::Invalid(_))
                ),
                "{} {}",
                c.name,
                c.args
            );
        }
        assert!(Plan::from_calls(&[call("volume", json!({"set": 0}))]).is_ok());
        assert!(Plan::from_calls(&[call("volume", json!({"set": 100}))]).is_ok());
        assert!(
            Plan::from_calls(&[call("open", json!({"target": "https://example.com/a.exe"}))])
                .is_ok(),
            "an address is not a program path"
        );
    }

    #[test]
    fn too_many_steps_or_a_stuck_repeat_is_refused() {
        let many: Vec<Call> = (0..13).map(|i| call("volume", json!({"set": i}))).collect();
        assert_eq!(
            Plan::from_calls(&many).unwrap_err(),
            PlanError::TooManySteps
        );
        let twelve: Vec<Call> = (0..12).map(|i| call("volume", json!({"set": i}))).collect();
        assert!(Plan::from_calls(&twelve).is_ok());
        let stuck = vec![call("press", json!({"name": "Next"})); 3];
        assert!(matches!(
            Plan::from_calls(&stuck),
            Err(PlanError::Invalid(_))
        ));
        let twice = vec![call("press", json!({"name": "Next"})); 2];
        assert!(Plan::from_calls(&twice).is_ok());
    }

    #[test]
    fn key_combinations_are_canonical_and_the_dangerous_ones_are_refused() {
        assert_eq!(normalize_combo("Ctrl+S").as_deref(), Some("ctrl+s"));
        assert_eq!(
            normalize_combo(" ctrl + shift + t ").as_deref(),
            Some("ctrl+shift+t")
        );
        assert_eq!(normalize_combo("F5").as_deref(), Some("f5"));
        assert_eq!(normalize_combo("enter").as_deref(), Some("enter"));
        for bad in [
            "alt+f4",
            "win+d",
            "win",
            "ctrl+win+l",
            "ctrl+ctrl+s",
            "ctrl+",
            "+s",
            "ctrl+shift",
            "f13",
            "ctrl+escape+s",
            "ctrl+ab",
            "ctrl+%",
        ] {
            assert_eq!(normalize_combo(bad), None, "{bad}");
        }
    }

    #[test]
    fn what_cannot_be_undone_needs_a_yes_and_the_rest_does_not() {
        let plan = Plan::from_calls(&[
            heard(),
            call("volume", json!({"set": 20})),
            call("files", json!({"query": "setup", "action": "recycle"})),
            call("window", json!({"action": "close"})),
            call("press", json!({"name": "Send"})),
            call("press", json!({"name": "Save"})),
            call("press", json!({"name": "Delete account"})),
            call("keys", json!({"combo": "ctrl+enter"})),
            call("keys", json!({"combo": "ctrl+s"})),
            call(
                "files",
                json!({"query": "setup", "action": "rename", "new_name": "setup-old"}),
            ),
        ])
        .unwrap();
        let ask: Vec<String> = plan.needs_ok().iter().map(|s| s.describe()).collect();
        assert_eq!(
            ask,
            vec![
                "Move “setup” to the Recycle Bin",
                "Close the window",
                "Press “Send”",
                "Press “Delete account”",
                "Press ctrl+enter"
            ]
        );
        assert_eq!(
            Step::Press("Resend code".into()).risk(),
            Risk::Ask,
            "a word inside a longer name still counts"
        );
        assert_eq!(
            Step::Press("Sendai map".into()).risk(),
            Risk::Ask,
            "erring toward asking"
        );
        assert_eq!(Step::Press("Settings".into()).risk(), Risk::Safe);
    }

    #[test]
    fn nothing_is_typed_or_pressed_on_passwords_admin_windows_or_money_pages() {
        let ok = Context {
            window_title: "Report.docx - Word".into(),
            program: "winword.exe".into(),
            ..Default::default()
        };
        let steps = [
            Step::TypeText("hi".into()),
            Step::Press("Save".into()),
            Step::Keys("ctrl+s".into()),
        ];
        for s in &steps {
            assert_eq!(refusal_for(s, &ok), None);
        }
        let password = Context {
            focused_is_password: true,
            ..ok.clone()
        };
        let admin = Context {
            elevated: true,
            ..ok.clone()
        };
        let bank = Context {
            window_title: "My Bank - Transfer money - Chrome".into(),
            ..ok.clone()
        };
        let login = Context {
            window_title: "Sign in to your account".into(),
            ..ok.clone()
        };
        for c in [&password, &admin, &bank, &login] {
            for s in &steps {
                assert!(refusal_for(s, c).is_some(), "{c:?} {s:?}");
            }
        }
        let shell = Context {
            program: "PowerShell.exe".into(),
            ..ok.clone()
        };
        for s in &steps {
            assert!(
                refusal_for(s, &shell).unwrap().contains("command line"),
                "{s:?}"
            );
        }
        assert_eq!(refusal_for(&Step::Open("notepad".into()), &shell), None);
        // opening things and sound do not touch the page
        assert_eq!(refusal_for(&Step::VolumeSet(10), &bank), None);
        assert_eq!(refusal_for(&Step::Open("Spotify".into()), &bank), None);
        assert!(refusal_for(&Step::Press("x".into()), &password)
            .unwrap()
            .contains("password"));
    }

    #[test]
    fn the_ai_can_refuse_and_say_why() {
        let p = Plan::from_calls(&[
            heard(),
            call("refuse", json!({"reason": "I don't pay bills."})),
        ])
        .unwrap();
        assert_eq!(p.refusal(), Some("I don't pay bills."));
    }

    #[test]
    fn every_step_has_a_plain_description() {
        let all = [
            Step::VolumeSet(30),
            Step::VolumeChange(-10),
            Step::Mute(MuteMode::Toggle),
            Step::Open("notepad".into()),
            Step::Window(WindowAction::SnapLeft),
            Step::Media(MediaAction::Next),
            Step::TypeText("hello".into()),
            Step::Press("OK".into()),
            Step::Keys("ctrl+s".into()),
            Step::Files {
                query: "a".into(),
                action: FileAction::Reveal,
                new_name: None,
            },
            Step::Timer {
                seconds: 300,
                label: "tea".into(),
            },
            Step::Lock,
        ];
        for s in all {
            let d = s.describe();
            assert!(
                !d.is_empty() && !d.contains("Step::") && !d.contains("{"),
                "{d}"
            );
        }
        assert_eq!(Step::VolumeChange(-10).describe(), "Volume down 10%");
        assert_eq!(
            Step::Timer {
                seconds: 300,
                label: "tea".into()
            }
            .describe(),
            "Timer 5 min for tea"
        );
        assert_eq!(
            Step::Timer {
                seconds: 45,
                label: String::new()
            }
            .describe(),
            "Timer 45 s"
        );
    }

    #[test]
    fn the_declarations_match_what_the_checker_accepts() {
        let decl = declarations();
        let names: Vec<String> = decl[0]["functionDeclarations"]
            .as_array()
            .unwrap()
            .iter()
            .map(|f| f["name"].as_str().unwrap().to_string())
            .collect();
        assert_eq!(
            names,
            [
                "heard",
                "volume",
                "mute",
                "open",
                "window",
                "media",
                "type_text",
                "press",
                "keys",
                "files",
                "timer",
                "lock",
                "highlight",
                "guide",
                "refuse"
            ]
        );
        // every declared name is a function the checker knows (a call with no arguments is invalid, never unknown)
        for n in &names {
            let r = Plan::from_calls(&[call(n, json!({}))]);
            assert!(
                !matches!(&r, Err(PlanError::Invalid(m)) if m.starts_with("unknown function")),
                "{n}"
            );
        }
        assert!(SYSTEM.contains("heard") && SYSTEM.contains("EVERY"));
    }

    fn ctx() -> Context {
        Context {
            window_title: "Downloads".into(),
            program: "explorer.exe".into(),
            ..Default::default()
        }
    }
    fn files_of(names: &'static [&'static str]) -> impl Fn(&str) -> Vec<String> {
        move |_| {
            names
                .iter()
                .map(|n| format!(r"C:\Users\me\Downloads\{n}"))
                .collect()
        }
    }

    #[test]
    fn a_delete_command_names_the_exact_files_in_one_approval() {
        let plan = Plan::from_calls(&[
            heard(),
            call("files", json!({"query": "setup", "action": "recycle"})),
            call("volume", json!({"set": 10})),
        ])
        .unwrap();
        let p = prepare(
            plan,
            &ctx(),
            &files_of(&["setup-old.exe", "archive-2023.zip"]),
        )
        .unwrap();
        assert_eq!(p.ask.len(), 1);
        assert_eq!(p.ask[0].title, "Move 2 files to the Recycle Bin?");
        assert!(
            p.ask[0].detail.contains("setup-old.exe, archive-2023.zip")
                && p.ask[0].detail.contains("Recycle Bin")
        );
        assert_eq!(p.files[1].len(), 2);
        assert!(p.files[2].is_empty(), "other steps have no files");
    }

    #[test]
    fn too_many_matches_or_none_is_a_plain_refusal_and_nothing_runs() {
        let plan = |a: &str| {
            Plan::from_calls(&[call("files", json!({"query": "x", "action": a}))]).unwrap()
        };
        let many: Vec<String> = (0..11).map(|i| format!("f{i}.txt")).collect();
        let r = prepare(plan("recycle"), &ctx(), &|_| many.clone());
        assert!(r.unwrap_err().contains("11 files match"));
        assert!(prepare(plan("open"), &ctx(), &|_| vec![])
            .unwrap_err()
            .contains("couldn't find a file called"));
    }

    #[test]
    fn rename_needs_one_clear_file() {
        let rename = |q: &str| {
            Plan::from_calls(&[call(
                "files",
                json!({"query": q, "action": "rename", "new_name": "beach"}),
            )])
            .unwrap()
        };
        assert_eq!(
            prepare(rename("photo"), &ctx(), &files_of(&["photo.jpg"]))
                .unwrap()
                .files[0],
            vec![r"C:\Users\me\Downloads\photo.jpg".to_string()]
        );
        let two = files_of(&["photo.jpg", "photo-2.jpg"]);
        assert_eq!(
            prepare(rename("photo"), &ctx(), &two).unwrap().files[0],
            vec![r"C:\Users\me\Downloads\photo.jpg".to_string()],
            "one exact name wins"
        );
        let err = prepare(rename("pho"), &ctx(), &two).unwrap_err();
        assert!(
            err.contains("Several files match") && err.contains("photo.jpg, photo-2.jpg"),
            "{err}"
        );
    }

    #[test]
    fn opening_a_file_takes_the_best_match_and_needs_no_approval() {
        let plan = Plan::from_calls(&[call("files", json!({"query": "report", "action": "open"}))])
            .unwrap();
        let p = prepare(
            plan,
            &ctx(),
            &files_of(&["report-final.docx", "report-old.docx"]),
        )
        .unwrap();
        assert!(p.ask.is_empty());
        assert_eq!(
            p.files[0],
            vec![r"C:\Users\me\Downloads\report-final.docx".to_string()]
        );
    }

    #[test]
    fn the_ais_own_refusal_and_the_screen_rules_stop_the_whole_plan() {
        let refused = Plan::from_calls(&[
            heard(),
            call("refuse", json!({"reason": "I don't pay bills."})),
        ])
        .unwrap();
        assert_eq!(
            prepare(refused, &ctx(), &|_| vec![]).unwrap_err(),
            "I don't pay bills."
        );
        let on_bank = Context {
            window_title: "My Bank - Chrome".into(),
            ..ctx()
        };
        let plan = Plan::from_calls(&[
            call("volume", json!({"set": 10})),
            call("press", json!({"name": "Pay"})),
        ])
        .unwrap();
        assert!(
            prepare(plan, &on_bank, &|_| vec![])
                .unwrap_err()
                .contains("payment, bank"),
            "even the harmless step does not run"
        );
    }

    #[test]
    fn risky_presses_and_closing_windows_ask_with_a_reason() {
        let plan = Plan::from_calls(&[
            call("press", json!({"name": "Send"})),
            call("window", json!({"action": "close"})),
        ])
        .unwrap();
        let p = prepare(plan, &ctx(), &|_| vec![]).unwrap();
        assert_eq!(p.ask.iter().map(|a| a.step).collect::<Vec<_>>(), vec![0, 1]);
        assert!(
            p.ask[0].detail.contains("can't be taken back")
                && p.ask[1].detail.contains("not saved")
        );
        let safe = Plan::from_calls(&[
            call("volume", json!({"set": 5})),
            call("open", json!({"target": "notepad"})),
        ])
        .unwrap();
        assert!(
            prepare(safe, &ctx(), &|_| vec![]).unwrap().ask.is_empty(),
            "a plan with nothing risky just runs"
        );
    }
}
