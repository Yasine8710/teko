//! Guide: Teko shows the way through a program. The window in front is read as a short list of
//! named controls (names and places only, never values), the AI picks the next steps from that
//! list, and Teko points at them. This module is the pure part: which controls are worth listing,
//! the prompt, and a safe reading of the AI's reply.

use serde_json::Value;

/// Most controls sent to the AI.
pub const MAX_ELEMENTS: usize = 150;
/// Most steps taken from one reply.
pub const MAX_STEPS: usize = 3;
/// Most rounds (ask, show, watch) before Teko stops.
pub const MAX_ROUNDS: usize = 20;
/// Longest control name kept (characters).
const MAX_NAME: usize = 80;
/// Longest step text kept (characters).
const MAX_SAY: usize = 220;
/// Smaller than this (pixels) a control cannot be pointed at.
const MIN_SIZE: i32 = 8;

/// A control as Windows reports it (screen pixels).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Raw {
    pub name: String,
    pub kind: String,
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    pub password: bool,
    pub enabled: bool,
}

/// A control Teko may point at. `id` is what the AI answers with.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
pub struct Element {
    pub id: u32,
    pub name: String,
    pub kind: String,
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

/// Kinds worth pointing at. Text labels, images and groups are noise.
const KINDS: [&str; 12] = [
    "Button",
    "MenuItem",
    "TabItem",
    "ListItem",
    "Hyperlink",
    "CheckBox",
    "RadioButton",
    "ComboBox",
    "Edit",
    "TreeItem",
    "SplitButton",
    "Menu",
];

/// The controls to list: named, enabled, big enough, not password fields, no duplicates, capped.
/// A text box is listed by its name only; what is typed in it never leaves the PC.
pub fn select(raw: &[Raw]) -> Vec<Element> {
    let mut out: Vec<Element> = Vec::new();
    for r in raw {
        let name = r.name.split_whitespace().collect::<Vec<_>>().join(" ");
        if name.is_empty()
            || r.password
            || !r.enabled
            || r.w < MIN_SIZE
            || r.h < MIN_SIZE
            || !KINDS.contains(&r.kind.as_str())
        {
            continue;
        }
        let name: String = name.chars().take(MAX_NAME).collect();
        if out
            .iter()
            .any(|e| e.name == name && e.x == r.x && e.y == r.y && e.w == r.w)
        {
            continue;
        }
        out.push(Element {
            id: out.len() as u32 + 1,
            name,
            kind: r.kind.clone(),
            x: r.x,
            y: r.y,
            w: r.w,
            h: r.h,
        });
        if out.len() >= MAX_ELEMENTS {
            break;
        }
    }
    out
}

pub const SYSTEM: &str = "You guide a person through a program on their Windows PC by pointing at controls on their screen. \
You are given the goal and a numbered list of the controls visible right now (kind, name). Answer with ONLY one JSON object: \
{\"done\": true|false, \"steps\": [{\"say\": \"one short friendly instruction\", \"target\": <control number or null>}]}. \
Give only the next step, plus at most two more that need no control from the list. Point at a control by its number. Use null when the step has no control in the list \
(for example when the right control is not on screen yet: say where to look). Never invent numbers. Do not guess hidden menus: \
if the control you need is not listed, tell the person which control to open first. Set \"done\" to true, with no steps, only when the goal is reached. \
Never ask for passwords or payments. Write the instructions in the person's language.";

/// The user message: the goal, what was already shown, and the controls now.
pub fn prompt(goal: &str, lang: &str, title: &str, shown: &[String], els: &[Element]) -> String {
    let mut s = format!("Language: {lang}\nGoal: {}\n", goal.trim());
    if !title.trim().is_empty() {
        let t: String = title.chars().take(60).collect();
        s.push_str(&format!("Window: {t}\n"));
    }
    if !shown.is_empty() {
        s.push_str("Already shown to the person, in order:\n");
        for (i, t) in shown.iter().enumerate() {
            s.push_str(&format!("{}. {t}\n", i + 1));
        }
    }
    s.push_str("Controls on screen now:\n");
    if els.is_empty() {
        s.push_str("(none can be read in this window)\n");
    }
    for e in els {
        s.push_str(&format!("{}. [{}] {}\n", e.id, e.kind, e.name));
    }
    s
}

/// How a guide runs: the person clicks each step, or Teko presses the safe ones while they watch.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// Ask the person each time.
    Ask,
    /// Teko points, the person clicks.
    Click,
    /// Teko presses, the person watches.
    Teko,
}

impl Mode {
    /// The `guide_mode` setting; anything unknown asks.
    pub fn from_setting(s: &str) -> Self {
        match s {
            "click" => Self::Click,
            "teko" => Self::Teko,
            _ => Self::Ask,
        }
    }
}

/// May Teko press this control itself? Never a text box (Teko does not type), never a button whose
/// click cannot be taken back (Send, Delete, Pay...), never anything in a bank or sign-in window.
pub fn teko_may_press(el: &Element, title: &str) -> bool {
    el.kind != "Edit"
        && !crate::command::risky_name(&el.name)
        && !crate::command::protected_title(title)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Step {
    pub say: String,
    /// The control to point at, when there is one.
    pub target: Option<u32>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reply {
    pub done: bool,
    pub steps: Vec<Step>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ParseError {
    /// No JSON object in the reply.
    NotJson,
    /// Not done, and nothing to show.
    NoSteps,
}

/// Reads the AI's reply. Tolerates code fences and chatter around the object. A target that is
/// not in the list becomes "no target" (the step is still shown as text); at most MAX_STEPS steps.
pub fn parse(reply: &str, els: &[Element]) -> Result<Reply, ParseError> {
    let start = reply.find('{').ok_or(ParseError::NotJson)?;
    let end = reply.rfind('}').ok_or(ParseError::NotJson)?;
    let v: Value = serde_json::from_str(&reply[start..=end]).map_err(|_| ParseError::NotJson)?;
    let done = v["done"].as_bool().unwrap_or(false);
    let mut steps = Vec::new();
    for s in v["steps"].as_array().map(Vec::as_slice).unwrap_or_default() {
        let say: String = s["say"]
            .as_str()
            .unwrap_or_default()
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .chars()
            .take(MAX_SAY)
            .collect();
        if say.is_empty() {
            continue;
        }
        let target = s["target"]
            .as_u64()
            .and_then(|n| u32::try_from(n).ok())
            .filter(|n| els.iter().any(|e| e.id == *n));
        steps.push(Step { say, target });
        if steps.len() >= MAX_STEPS {
            break;
        }
    }
    if steps.is_empty() && !done {
        return Err(ParseError::NoSteps);
    }
    Ok(Reply { done, steps })
}

#[cfg(test)]
mod tests {
    #[test]
    fn mode_reads_the_setting_and_unknown_asks() {
        use super::Mode;
        assert_eq!(Mode::from_setting("click"), Mode::Click);
        assert_eq!(Mode::from_setting("teko"), Mode::Teko);
        assert_eq!(Mode::from_setting("ask"), Mode::Ask);
        assert_eq!(Mode::from_setting(""), Mode::Ask);
    }

    #[test]
    fn teko_presses_only_safe_controls() {
        use super::{teko_may_press, Element};
        let el = |name: &str, kind: &str| Element {
            id: 1,
            name: name.into(),
            kind: kind.into(),
            x: 0,
            y: 0,
            w: 40,
            h: 20,
        };
        assert!(teko_may_press(
            &el("Personalization", "ListItem"),
            "Settings"
        ));
        assert!(teko_may_press(&el("Background", "Button"), "Settings"));
        assert!(
            !teko_may_press(&el("Search", "Edit"), "Settings"),
            "never types"
        );
        assert!(!teko_may_press(&el("Send", "Button"), "Mail"), "risky name");
        assert!(!teko_may_press(
            &el("Delete account", "Hyperlink"),
            "Settings"
        ));
        assert!(
            !teko_may_press(&el("Next", "Button"), "PayPal - Log in"),
            "protected window"
        );
    }

    use super::*;

    fn raw(name: &str, kind: &str, x: i32) -> Raw {
        Raw {
            name: name.into(),
            kind: kind.into(),
            x,
            y: 10,
            w: 100,
            h: 30,
            password: false,
            enabled: true,
        }
    }

    #[test]
    fn select_keeps_only_named_enabled_visible_controls() {
        let mut pw = raw("Password", "Edit", 0);
        pw.password = true;
        let mut off = raw("Save", "Button", 120);
        off.enabled = false;
        let mut tiny = raw("Dot", "Button", 240);
        tiny.w = 3;
        let list = select(&[
            raw("  Personal\n ization ", "ListItem", 0),
            raw("", "Button", 10),
            raw("Logo", "Image", 20),
            raw("Heading", "Text", 30),
            pw,
            off,
            tiny,
            raw("Personal ization", "ListItem", 0),
            raw("Background", "Button", 400),
        ]);
        let names: Vec<_> = list.iter().map(|e| (e.id, e.name.as_str())).collect();
        assert_eq!(names, vec![(1, "Personal ization"), (2, "Background")]);
    }

    #[test]
    fn select_is_capped_and_names_are_cut() {
        let many: Vec<Raw> = (0..400)
            .map(|i| raw(&format!("Item {i}"), "Button", i * 200))
            .collect();
        assert_eq!(select(&many).len(), MAX_ELEMENTS);
        let long = select(&[raw(&"x".repeat(500), "Button", 0)]);
        assert_eq!(long[0].name.chars().count(), 80);
    }

    #[test]
    fn prompt_lists_controls_goal_and_history_but_no_coordinates() {
        let els = select(&[raw("Background", "Button", 0)]);
        let p = prompt(
            "change wallpaper",
            "en",
            "Settings",
            &["Open Personalization".into()],
            &els,
        );
        assert!(p.contains("Goal: change wallpaper"));
        assert!(p.contains("1. Open Personalization"));
        assert!(p.contains("1. [Button] Background"));
        assert!(
            !p.contains("100") && !p.contains("x="),
            "only names go to the AI, not places"
        );
        assert!(prompt("g", "en", "", &[], &[]).contains("(none can be read"));
    }

    #[test]
    fn parse_reads_fenced_json_and_checks_targets() {
        let els = select(&[raw("A", "Button", 0), raw("B", "Button", 200)]);
        let r = parse(
            "Sure!\n```json\n{\"done\": false, \"steps\": [{\"say\": \"Click A\", \"target\": 1}, {\"say\": \"Then look around\", \"target\": 9}, {\"say\": \" \", \"target\": 2}]}\n```",
            &els,
        )
        .unwrap();
        assert!(!r.done);
        assert_eq!(
            r.steps,
            vec![
                Step {
                    say: "Click A".into(),
                    target: Some(1)
                },
                Step {
                    say: "Then look around".into(),
                    target: None
                },
            ],
            "unknown targets become text steps; empty steps are dropped"
        );
    }

    #[test]
    fn parse_caps_steps_and_handles_done_and_junk() {
        let els = select(&[raw("A", "Button", 0)]);
        let five = r#"{"steps":[{"say":"1"},{"say":"2"},{"say":"3"},{"say":"4"},{"say":"5"}]}"#;
        assert_eq!(parse(five, &els).unwrap().steps.len(), MAX_STEPS);
        assert_eq!(
            parse(r#"{"done": true, "steps": []}"#, &els),
            Ok(Reply {
                done: true,
                steps: vec![]
            })
        );
        assert_eq!(
            parse(r#"{"done": false, "steps": []}"#, &els),
            Err(ParseError::NoSteps)
        );
        assert_eq!(parse("I cannot help", &els), Err(ParseError::NotJson));
        assert_eq!(parse("{broken", &els), Err(ParseError::NotJson));
        let long = format!(r#"{{"steps":[{{"say":"{}"}}]}}"#, "y".repeat(900));
        assert_eq!(
            parse(&long, &els).unwrap().steps[0].say.chars().count(),
            220
        );
    }
}
