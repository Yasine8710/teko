//! Moods: the master SVG with its `eyes` group swapped, plus small extras (waves, dots, z's).
//! The files in data/brand/moods/ are generated from this and checked by a test.

use crate::mascot::{self, Mascot};
use crate::PEBBLE_SVG;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Mood {
    #[default]
    Idle,
    Listening,
    Thinking,
    Happy,
    Oops,
    Sleeping,
}

impl Mood {
    pub const ALL: [Mood; 6] = [
        Mood::Idle,
        Mood::Listening,
        Mood::Thinking,
        Mood::Happy,
        Mood::Oops,
        Mood::Sleeping,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Mood::Idle => "idle",
            Mood::Listening => "listening",
            Mood::Thinking => "thinking",
            Mood::Happy => "happy",
            Mood::Oops => "oops",
            Mood::Sleeping => "sleeping",
        }
    }
}

/// Max eye offset in SVG units (the viewBox is 100).
pub const LOOK_MAX: i8 = 3;

// Eye centres in the master: (50, 46) and (74, 46).
const ARC: &str = r##"stroke="#0b1b2c" stroke-width="3.2" fill="none" stroke-linecap="round""##;

fn eyes(mood: Mood, blink: bool) -> Vec<String> {
    if blink {
        return [45, 69]
            .map(|x| format!(r#"<path d="M{x} 46 h10" {ARC}/>"#))
            .to_vec();
    }
    match mood {
        Mood::Idle => [47, 71]
            .map(|x| format!(r#"<rect x="{x}" y="40" width="6" height="12" rx="3"/>"#))
            .to_vec(),
        Mood::Listening => vec![
            r#"<ellipse cx="50" cy="46" rx="5" ry="8"/>"#.into(),
            r#"<ellipse cx="74" cy="46" rx="5" ry="8"/>"#.into(),
            r##"<circle cx="51.5" cy="43" r="1.8" fill="#fff"/>"##.into(),
            r##"<circle cx="75.5" cy="43" r="1.8" fill="#fff"/>"##.into(),
        ],
        Mood::Thinking => [45, 69]
            .map(|x| format!(r#"<path d="M{x} 46 q5 -6 10 0" {ARC}/>"#))
            .to_vec(),
        Mood::Happy => vec![
            format!(r#"<path d="M45 47 q5 -7 10 0" {ARC}/>"#),
            format!(r#"<path d="M69 47 q5 -7 10 0" {ARC}/>"#),
            format!(r#"<path d="M57 57 q5 5 10 0" {ARC}/>"#),
        ],
        Mood::Oops => vec![
            r#"<circle cx="50" cy="46" r="4.5"/>"#.into(),
            r#"<circle cx="74" cy="46" r="4.5"/>"#.into(),
            r##"<circle cx="62" cy="59" r="2.4" fill="none" stroke="#0b1b2c" stroke-width="2"/>"##
                .into(),
        ],
        Mood::Sleeping => [45, 69]
            .map(|x| format!(r#"<path d="M{x} 46 q5 4 10 0" {ARC}/>"#))
            .to_vec(),
    }
}

/// Kept inside the 100x100 box (the mockup lets them overflow; our window clips).
fn extra(mood: Mood) -> Option<&'static str> {
    match mood {
        Mood::Listening => Some(
            r##"<g id="extra" stroke="#9fd4ff" stroke-width="2.5" fill="none" stroke-linecap="round" opacity=".9"><path d="M88 6 q6 7 0 14"/><path d="M94 2 q8 11 0 22" opacity=".55"/></g>"##,
        ),
        Mood::Thinking => Some(
            r##"<g id="extra" fill="#cfe0ff"><circle cx="82" cy="12" r="2.2"/><circle cx="89" cy="7" r="3" opacity=".75"/><circle cx="95.5" cy="4" r="3.5" opacity=".5"/></g>"##,
        ),
        Mood::Happy => Some(
            r##"<g id="extra" fill="#ff9ecf" opacity=".45"><ellipse cx="43" cy="56" rx="4" ry="2.5"/><ellipse cx="81" cy="56" rx="4" ry="2.5"/></g>"##,
        ),
        Mood::Oops => {
            Some(r##"<g id="extra" fill="#9fd4ff"><path d="M88 20 q4 6 0 8 q-4 -2 0 -8Z"/></g>"##)
        }
        Mood::Sleeping => Some(
            r##"<g id="extra" stroke="#cfe0ff" stroke-width="2" fill="none" stroke-linecap="round" stroke-linejoin="round"><path d="M82 6 h6 l-6 7 h6"/><path d="M92 14 h4 l-4 5 h4" opacity=".7"/></g>"##,
        ),
        Mood::Idle => None,
    }
}

/// `mascot` with `mood` eyes, shifted by `look` (clamped to LOOK_MAX), optionally blinking.
pub fn mood_svg(mascot: Mascot, mood: Mood, look: (i8, i8), blink: bool) -> String {
    if mascot != Mascot::Pebble {
        return mascot::mood_svg(mascot, mood, look, blink);
    }
    let master = std::str::from_utf8(PEBBLE_SVG).unwrap_or_default();
    let (Some(start), Some(end)) = (
        master.find(r#"  <g id="eyes""#),
        master
            .find(r#"<g id="eyes""#)
            .and_then(|i| master[i..].find("</g>").map(|j| i + j + "</g>\n".len())),
    ) else {
        return master.to_owned();
    };
    let (dx, dy) = (
        look.0.clamp(-LOOK_MAX, LOOK_MAX),
        look.1.clamp(-LOOK_MAX, LOOK_MAX),
    );
    let transform = if (dx, dy) == (0, 0) {
        String::new()
    } else {
        format!(r#" transform="translate({dx} {dy})""#)
    };
    let mut g = format!("  <g id=\"eyes\" fill=\"#0b1b2c\"{transform}>\n");
    for e in eyes(mood, blink) {
        g += &format!("    {e}\n");
    }
    g += "  </g>\n";
    if let Some(x) = extra(mood) {
        g += &format!("  {x}\n");
    }
    format!("{}{}{}", &master[..start], g, &master[end..])
}

/// The eye shapes for one of life's faces (Pebble at rest, nothing else going on).
fn face_eyes(face: teko_core::life::Face) -> String {
    use teko_core::life::Face;
    let stroke = r##"fill="none" stroke="#0b1b2c" stroke-width="3.2" stroke-linecap="round""##;
    match face {
        Face::Open => r#"<rect x="47" y="40" width="6" height="12" rx="3"/><rect x="71" y="40" width="6" height="12" rx="3"/>"#.into(),
        Face::Big => r##"<ellipse cx="50" cy="46" rx="5.5" ry="9"/><ellipse cx="74" cy="46" rx="5.5" ry="9"/><circle cx="51.8" cy="42.5" r="1.9" fill="#fff"/><circle cx="75.8" cy="42.5" r="1.9" fill="#fff"/>"##.into(),
        Face::Half => r#"<rect x="47" y="45" width="6" height="5" rx="2.5"/><rect x="71" y="45" width="6" height="5" rx="2.5"/>"#.into(),
        Face::Shut => format!(r#"<path d="M45 46 h10" {stroke}/><path d="M69 46 h10" {stroke}/>"#),
        Face::Happy => format!(r#"<path d="M45 48 q5 -8 10 0" {stroke}/><path d="M69 48 q5 -8 10 0" {stroke}/>"#),
        Face::Sad => format!(r#"<path d="M45 44 q5 7 10 0" {stroke}/><path d="M69 44 q5 7 10 0" {stroke}/><path d="M44 38 l9 3" {stroke}/><path d="M80 38 l-9 3" {stroke}/>"#),
        Face::Wink => format!(r#"<rect x="47" y="40" width="6" height="12" rx="3"/><path d="M69 48 q5 -8 10 0" {stroke}/>"#),
        Face::Heart => r##"<g fill="#e0457b"><path d="M50 52 C41 46 43 38 48 39 C50 39.5 50 41 50 41 C50 41 50 39.5 52 39 C57 38 59 46 50 52Z"/><path d="M74 52 C65 46 67 38 72 39 C74 39.5 74 41 74 41 C74 41 74 39.5 76 39 C81 38 83 46 74 52Z"/></g>"##.into(),
        Face::Star => r##"<g fill="#fff3b8" stroke="#0b1b2c" stroke-width="1.4"><path d="M50 38 l2.4 5.2 5.6 .6 -4.2 3.8 1.2 5.6 -5 -2.9 -5 2.9 1.2 -5.6 -4.2 -3.8 5.6 -.6z"/><path d="M74 38 l2.4 5.2 5.6 .6 -4.2 3.8 1.2 5.6 -5 -2.9 -5 2.9 1.2 -5.6 -4.2 -3.8 5.6 -.6z"/></g>"##.into(),
        Face::Dizzy => r##"<g fill="none" stroke="#0b1b2c" stroke-width="2.2" stroke-linecap="round"><path d="M50 46 m-1 0 a1.5 1.5 0 1 1 3 0 a3.5 3.5 0 1 1 -7 0 a5.5 5.5 0 1 1 11 0"/><path d="M74 46 m-1 0 a1.5 1.5 0 1 1 3 0 a3.5 3.5 0 1 1 -7 0 a5.5 5.5 0 1 1 11 0"/></g>"##.into(),
    }
}

/// `mascot` at rest with one of life's faces. Only the round-eyed faces follow `look`.
pub fn face_svg(mascot: Mascot, face: teko_core::life::Face, look: (i8, i8)) -> String {
    use teko_core::life::Face;
    if mascot != Mascot::Pebble {
        return mascot::face_svg(mascot, face, look);
    }
    if face == Face::Open {
        return mood_svg(mascot, Mood::Idle, look, false);
    }
    let master = std::str::from_utf8(PEBBLE_SVG).unwrap_or_default();
    let (Some(start), Some(end)) = (
        master.find(r#"  <g id="eyes""#),
        master
            .find(r#"<g id="eyes""#)
            .and_then(|i| master[i..].find("</g>").map(|j| i + j + "</g>\n".len())),
    ) else {
        return master.to_owned();
    };
    let looks = matches!(face, Face::Big | Face::Half);
    let (dx, dy) = (
        look.0.clamp(-LOOK_MAX, LOOK_MAX),
        look.1.clamp(-LOOK_MAX, LOOK_MAX),
    );
    let transform = if looks && (dx, dy) != (0, 0) {
        format!(r#" transform="translate({dx} {dy})""#)
    } else {
        String::new()
    };
    let g = format!(
        "  <g id=\"eyes\" fill=\"#0b1b2c\"{transform}>\n    {}\n  </g>\n",
        face_eyes(face)
    );
    format!("{}{}{}", &master[..start], g, &master[end..])
}

/// Eye offset that looks from Pebble's eyes at `eye` (screen px) toward `target` (screen px).
pub fn look_toward(eye: (i32, i32), target: (i32, i32)) -> (i8, i8) {
    let (dx, dy) = ((target.0 - eye.0) as f32, (target.1 - eye.1) as f32);
    let len = (dx * dx + dy * dy).sqrt();
    if len < 1.0 {
        return (0, 0);
    }
    // Full offset once the target is 40 px away; closer targets get a smaller glance.
    let k = LOOK_MAX as f32 * (len / 40.0).min(1.0) / len;
    ((dx * k).round() as i8, (dy * k).round() as i8)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::render_bgra;
    use std::path::PathBuf;

    fn moods_dir() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../data/brand/moods")
    }

    #[test]
    fn idle_without_look_is_the_master() {
        assert_eq!(
            mood_svg(Mascot::Pebble, Mood::Idle, (0, 0), false).as_bytes(),
            PEBBLE_SVG
        );
    }

    /// Set TEKO_BLESS=1 to regenerate data/brand/moods after changing the master or a mood.
    #[test]
    fn mood_files_match_the_master() {
        let bless = std::env::var_os("TEKO_BLESS").is_some();
        for m in Mood::ALL {
            let want = mood_svg(Mascot::Pebble, m, (0, 0), false);
            let p = moods_dir().join(format!("{}.svg", m.name()));
            if bless {
                std::fs::create_dir_all(moods_dir()).unwrap();
                std::fs::write(&p, &want).unwrap();
            }
            let got = std::fs::read_to_string(&p).unwrap_or_default();
            assert_eq!(got, want, "{p:?} is stale; rerun with TEKO_BLESS=1");
        }
    }

    #[test]
    fn every_mood_renders_and_differs() {
        let imgs: Vec<_> = Mood::ALL
            .iter()
            .map(|m| {
                render_bgra(mood_svg(Mascot::Pebble, *m, (0, 0), false).as_bytes(), 64).unwrap()
            })
            .collect();
        for i in 0..imgs.len() {
            for j in i + 1..imgs.len() {
                assert_ne!(imgs[i], imgs[j], "{:?} == {:?}", Mood::ALL[i], Mood::ALL[j]);
            }
        }
    }

    #[test]
    fn look_and_blink_change_only_the_eyes_group() {
        let base = mood_svg(Mascot::Pebble, Mood::Idle, (0, 0), false);
        let looked = mood_svg(Mascot::Pebble, Mood::Idle, (9, -9), false);
        assert!(looked.contains(r#"transform="translate(3 -3)""#), "clamped");
        assert_ne!(mood_svg(Mascot::Pebble, Mood::Idle, (0, 0), true), base);
        assert!(looked.contains(r#"<g id="body">"#));
    }

    #[test]
    fn look_toward_points_at_the_target_and_is_bounded() {
        assert_eq!(look_toward((0, 0), (0, 0)), (0, 0));
        assert_eq!(look_toward((0, 0), (500, 0)), (3, 0));
        assert_eq!(look_toward((0, 0), (0, -500)), (0, -3));
        let (x, y) = look_toward((100, 100), (-400, 600));
        assert!(x < 0 && y > 0 && x >= -LOOK_MAX && y <= LOOK_MAX);
        assert_eq!(
            look_toward((0, 0), (10, 0)),
            (1, 0),
            "near target, small glance"
        );
    }

    #[test]
    fn every_life_face_is_a_valid_picture_and_they_all_differ() {
        use teko_core::life::Face;
        let faces = [
            Face::Open,
            Face::Big,
            Face::Half,
            Face::Shut,
            Face::Happy,
            Face::Sad,
            Face::Wink,
            Face::Heart,
            Face::Star,
            Face::Dizzy,
        ];
        let mut seen = std::collections::HashSet::new();
        for f in faces {
            let svg = face_svg(Mascot::Pebble, f, (0, 0));
            let img = crate::render::render_bgra(svg.as_bytes(), 96)
                .unwrap_or_else(|e| panic!("{f:?}: {e}"));
            assert!(seen.insert(img), "{f:?} looks like another face");
        }
    }

    #[test]
    fn only_round_eyed_faces_follow_the_look() {
        use teko_core::life::Face;
        assert_ne!(
            face_svg(Mascot::Pebble, Face::Big, (2, 1)),
            face_svg(Mascot::Pebble, Face::Big, (0, 0))
        );
        assert_ne!(
            face_svg(Mascot::Pebble, Face::Open, (2, 1)),
            face_svg(Mascot::Pebble, Face::Open, (0, 0))
        );
        assert_eq!(
            face_svg(Mascot::Pebble, Face::Happy, (2, 1)),
            face_svg(Mascot::Pebble, Face::Happy, (0, 0))
        );
        assert_eq!(
            face_svg(Mascot::Pebble, Face::Open, (0, 0)).as_bytes(),
            PEBBLE_SVG
        );
    }
}
