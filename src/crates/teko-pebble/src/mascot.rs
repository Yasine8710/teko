//! The mascots a person can pick. Pebble's art lives in code (mood.rs). The others are a master
//! SVG plus a parts file in data/brand/mascots/, written by scripts/gen_mascots.mjs: the body
//! never changes, only the `eyes` group and a small `extra` group, exactly like Pebble.

use crate::mood::{Mood, LOOK_MAX};
use std::collections::HashMap;
use std::sync::OnceLock;
use teko_core::life::Face;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Mascot {
    Pebble,
    Sprout,
    Nova,
    Mochi,
    #[default]
    Kumo,
}

impl Mascot {
    pub const ALL: [Mascot; 5] = [
        Mascot::Kumo,
        Mascot::Pebble,
        Mascot::Sprout,
        Mascot::Nova,
        Mascot::Mochi,
    ];

    /// The mascots offered in Settings for 1.0; the others are not checked live yet (#179).
    pub const SHOWN: [Mascot; 2] = [Mascot::Kumo, Mascot::Pebble];

    pub fn id(self) -> &'static str {
        match self {
            Mascot::Pebble => "pebble",
            Mascot::Sprout => "sprout",
            Mascot::Nova => "nova",
            Mascot::Mochi => "mochi",
            Mascot::Kumo => "kumo",
        }
    }

    /// An unknown or hidden id (a hand-edited or older settings file) is Kumo.
    pub fn from_id(id: &str) -> Mascot {
        Mascot::SHOWN
            .into_iter()
            .find(|m| m.id() == id)
            .unwrap_or_default()
    }

    /// Where the eyes are in the master, as percent of the picture: what `look_at` aims from.
    pub fn eye_pct(self) -> (f32, f32) {
        match self {
            Mascot::Pebble => (62.0, 46.0),
            m => m.art().eye,
        }
    }

    fn master(self) -> &'static str {
        match self {
            Mascot::Pebble => std::str::from_utf8(crate::PEBBLE_SVG).unwrap_or_default(),
            Mascot::Sprout => include_str!("../../../../data/brand/mascots/sprout.svg"),
            Mascot::Nova => include_str!("../../../../data/brand/mascots/nova.svg"),
            Mascot::Mochi => include_str!("../../../../data/brand/mascots/mochi.svg"),
            Mascot::Kumo => include_str!("../../../../data/brand/mascots/kumo.svg"),
        }
    }

    fn art(self) -> &'static Art {
        static ART: [OnceLock<Art>; 4] = [const { OnceLock::new() }; 4];
        let (slot, text) = match self {
            Mascot::Sprout => (
                0,
                include_str!("../../../../data/brand/mascots/sprout.parts"),
            ),
            Mascot::Nova => (1, include_str!("../../../../data/brand/mascots/nova.parts")),
            Mascot::Mochi => (
                2,
                include_str!("../../../../data/brand/mascots/mochi.parts"),
            ),
            Mascot::Kumo => (3, include_str!("../../../../data/brand/mascots/kumo.parts")),
            Mascot::Pebble => unreachable!("Pebble's art is code, see mood.rs"),
        };
        ART[slot].get_or_init(|| Art::parse(text))
    }
}

/// One parts file: `key<TAB>value` lines.
struct Art {
    fill: String,
    eye: (f32, f32),
    /// Look units per step of `LOOK_MAX`, and whether to snap to whole units (pixel art).
    look: (f32, bool),
    parts: HashMap<String, String>,
}

impl Art {
    fn parse(text: &str) -> Art {
        let parts: HashMap<String, String> = text
            .lines()
            .filter_map(|l| l.split_once('\t'))
            .map(|(k, v)| (k.to_owned(), v.to_owned()))
            .collect();
        let nums = |k: &str| -> Vec<f32> {
            parts
                .get(k)
                .map(|v| v.split(' ').filter_map(|n| n.parse().ok()).collect())
                .unwrap_or_default()
        };
        let (eye, look) = (nums("eye"), nums("look"));
        Art {
            fill: parts.get("fill").cloned().unwrap_or_default(),
            eye: (
                eye.first().copied().unwrap_or(62.0),
                eye.get(1).copied().unwrap_or(46.0),
            ),
            look: (
                look.first().copied().unwrap_or(1.0),
                look.get(1).copied().unwrap_or(0.0) != 0.0,
            ),
            parts,
        }
    }
}

fn face_key(face: Face) -> &'static str {
    match face {
        Face::Open => "eyes.idle",
        Face::Big => "face.big",
        Face::Half => "face.half",
        Face::Shut => "face.shut",
        Face::Happy => "face.happy",
        Face::Sad => "face.sad",
        Face::Wink => "face.wink",
        Face::Heart => "face.heart",
        Face::Star => "face.star",
        Face::Dizzy => "face.dizzy",
    }
}

/// The master with its `eyes` group replaced by `inner`, shifted by `look`, then `extra` added.
fn splice(m: Mascot, inner: &str, extra: Option<&str>, look: (i8, i8)) -> String {
    let master = m.master();
    let art = m.art();
    let (Some(start), Some(end)) = (
        master.find(r#"  <g id="eyes""#),
        master
            .find(r#"<g id="eyes""#)
            .and_then(|i| master[i..].find("</g>").map(|j| i + j + "</g>\n".len())),
    ) else {
        return master.to_owned();
    };
    let (dx, dy) = (
        f32::from(look.0.clamp(-LOOK_MAX, LOOK_MAX)) * art.look.0,
        f32::from(look.1.clamp(-LOOK_MAX, LOOK_MAX)) * art.look.0,
    );
    let (dx, dy) = if art.look.1 {
        (dx.round(), dy.round())
    } else {
        (dx, dy)
    };
    let transform = if dx == 0.0 && dy == 0.0 {
        String::new()
    } else {
        format!(r#" transform="translate({dx} {dy})""#)
    };
    let mut g = format!(
        "  <g id=\"eyes\" fill=\"{}\"{transform}>\n    {inner}\n  </g>\n",
        art.fill
    );
    if let Some(x) = extra {
        g += &format!("  {x}\n");
    }
    format!("{}{}{}", &master[..start], g, &master[end..])
}

/// A non-Pebble mascot with `mood` eyes, looking by `look`, optionally blinking.
pub(crate) fn mood_svg(m: Mascot, mood: Mood, look: (i8, i8), blink: bool) -> String {
    let art = m.art();
    let name = mood.name();
    let inner = if blink {
        art.parts
            .get(&format!("blink.{name}"))
            .or_else(|| art.parts.get("face.shut"))
    } else {
        art.parts.get(&format!("eyes.{name}"))
    };
    let Some(inner) = inner else {
        return m.master().to_owned();
    };
    let extra = art.parts.get(&format!("extra.{name}")).map(String::as_str);
    splice(m, inner, extra, look)
}

/// A non-Pebble mascot at rest with one of life's faces. Only the round-eyed faces follow `look`.
pub(crate) fn face_svg(m: Mascot, face: Face, look: (i8, i8)) -> String {
    let Some(inner) = m.art().parts.get(face_key(face)) else {
        return m.master().to_owned();
    };
    let look = if matches!(face, Face::Open | Face::Big | Face::Half) {
        look
    } else {
        (0, 0)
    };
    splice(m, inner, None, look)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mood::{face_svg, mood_svg};
    use crate::render::render_bgra;

    const FACES: [Face; 10] = [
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

    #[test]
    fn ids_round_trip_and_unknown_is_kumo() {
        for m in Mascot::SHOWN {
            assert_eq!(Mascot::from_id(m.id()), m);
        }
        assert_eq!(Mascot::from_id("sprout"), Mascot::Kumo, "hidden for 1.0");
        assert_eq!(Mascot::from_id("nope"), Mascot::Kumo);
        assert_eq!(Mascot::from_id(""), Mascot::Kumo);
    }

    #[test]
    fn every_master_is_its_idle_picture() {
        for m in Mascot::ALL {
            assert_eq!(mood_svg(m, Mood::Idle, (0, 0), false), m.master(), "{m:?}");
            assert_eq!(face_svg(m, Face::Open, (0, 0)), m.master(), "{m:?}");
        }
    }

    #[test]
    fn every_mood_and_face_renders_and_differs() {
        for m in Mascot::ALL {
            let moods: Vec<_> = Mood::ALL
                .iter()
                .map(|x| render_bgra(mood_svg(m, *x, (0, 0), false).as_bytes(), 64).unwrap())
                .collect();
            for i in 0..moods.len() {
                assert!(moods[i].iter().any(|b| *b != 0), "{m:?} blank");
                for j in i + 1..moods.len() {
                    assert_ne!(moods[i], moods[j], "{m:?} moods {i} and {j} look alike");
                }
            }
            let faces: Vec<_> = FACES
                .iter()
                .map(|f| render_bgra(face_svg(m, *f, (0, 0)).as_bytes(), 64).unwrap())
                .collect();
            for i in 0..faces.len() {
                for j in i + 1..faces.len() {
                    assert_ne!(faces[i], faces[j], "{m:?} faces {i} and {j} look alike");
                }
            }
        }
    }

    #[test]
    fn blink_and_look_change_only_the_eyes() {
        for m in Mascot::ALL {
            let base = mood_svg(m, Mood::Idle, (0, 0), false);
            assert_ne!(mood_svg(m, Mood::Idle, (0, 0), true), base, "{m:?} blink");
            assert_ne!(mood_svg(m, Mood::Idle, (3, 0), false), base, "{m:?} look");
            // Every mood keeps a blink picture, even the ones with closed eyes already.
            for x in Mood::ALL {
                let _ = render_bgra(mood_svg(m, x, (0, 0), true).as_bytes(), 32).unwrap();
            }
        }
    }

    #[test]
    fn pixel_look_moves_whole_cells() {
        let s = mood_svg(Mascot::Nova, Mood::Idle, (3, -3), false);
        assert!(s.contains("translate(1 -1)"), "{s}");
        // A glance of one step is less than half a cell: no move.
        assert_eq!(
            mood_svg(Mascot::Nova, Mood::Idle, (1, 0), false),
            Mascot::Nova.master()
        );
    }

    #[test]
    fn small_sizes_still_draw() {
        for m in Mascot::ALL {
            let b = render_bgra(mood_svg(m, Mood::Happy, (0, 0), false).as_bytes(), 16).unwrap();
            assert!(b.chunks(4).filter(|p| p[3] > 0).count() > 30, "{m:?}");
        }
    }
}
