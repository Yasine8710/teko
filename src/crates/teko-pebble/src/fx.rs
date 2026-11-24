//! The little effects of Pebble's life (hearts, notes, a butterfly, ...), drawn as one small
//! picture above Pebble. Pure: effects in, SVG out. The window shows it only while something
//! is playing, so a Pebble with nothing to say costs nothing here.

use teko_core::life::{FxKind, FxSpawn};

/// The picture covers x from -80 to 80 and y from -130 to 30, in design pixels from Pebble's centre.
pub const SIDE: f32 = 160.0;
pub const ORIGIN: (f32, f32) = (-80.0, -130.0);

#[derive(Clone, Copy, Debug)]
pub struct Active {
    pub spawn: FxSpawn,
    /// When it was handed over (ms on the life clock); it starts `delay_ms` later.
    pub t0: u64,
}

impl Active {
    /// How far through it is: None before it starts and after it ends.
    pub fn progress(&self, now: u64) -> Option<f32> {
        let start = self.t0 + u64::from(self.spawn.delay_ms);
        let p = now.checked_sub(start)? as f32 / self.spawn.life_ms as f32;
        (p < 1.0).then_some(p)
    }

    pub fn finished(&self, now: u64) -> bool {
        now >= self.t0 + u64::from(self.spawn.delay_ms) + u64::from(self.spawn.life_ms)
    }
}

/// Fades in quickly, out slowly.
fn env(p: f32) -> f32 {
    (p / 0.15).min(1.0) * ((1.0 - p) / 0.25).min(1.0)
}

/// One effect at progress `p`, in canvas coordinates (Pebble's centre is at (80, 130)).
fn shape(kind: FxKind, s: &FxSpawn, p: f32) -> String {
    let (x, y) = (80.0 + s.x, 130.0 + s.y);
    let a = env(p);
    let wobble = |amp: f32, speed: f32| amp * (p * speed).sin();
    match kind {
        FxKind::Heart => {
            let sc = 0.7 + 0.5 * (p * 4.0).min(1.0);
            format!(
                r##"<path transform="translate({:.1} {:.1}) scale({sc:.2})" d="M0 7 C-11 -2 -6 -11 0 -6 C6 -11 11 -2 0 7Z" fill="#e0457b" opacity="{a:.2}"/>"##,
                x + wobble(6.0, 6.0),
                y - 48.0 * p
            )
        }
        FxKind::Note => format!(
            r##"<g transform="translate({:.1} {:.1})" opacity="{a:.2}" fill="none" stroke="#7d8bd6" stroke-width="2" stroke-linecap="round"><ellipse cx="0" cy="0" rx="4" ry="3" fill="#7d8bd6" transform="rotate(-20)"/><path d="M3.6 -1 V-14 q4 2 6 6"/></g>"##,
            x + wobble(9.0, 5.0),
            y - 44.0 * p
        ),
        FxKind::Spark => {
            let sc = (std::f32::consts::PI * p).sin() * 1.1;
            format!(
                r##"<path transform="translate({x:.1} {y:.1}) rotate({:.0}) scale({sc:.2})" d="M0 -7 L2 -2 L7 0 L2 2 L0 7 L-2 2 L-7 0 L-2 -2Z" fill="#f2c94c"/>"##,
                45.0 * p
            )
        }
        FxKind::Zz => {
            let rise = 26.0 * p;
            format!(
                r##"<g fill="none" stroke="#7e8cc9" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" opacity="{a:.2}"><path transform="translate({:.1} {:.1})" d="M0 0 h6 l-6 7 h6"/><path transform="translate({:.1} {:.1})" d="M0 0 h9 l-9 10 h9"/></g>"##,
                x,
                y - rise,
                x + 8.0,
                y - rise - 12.0
            )
        }
        FxKind::Bang => {
            let sc = 0.6 + 0.6 * (p * 5.0).min(1.0);
            format!(
                r##"<g transform="translate({x:.1} {y:.1}) scale({sc:.2})" fill="#d4476b" opacity="{a:.2}"><rect x="-2" y="-12" width="4" height="14" rx="2"/><circle cx="0" cy="7" r="2.4"/></g>"##
            )
        }
        FxKind::Dots => {
            let mut g = format!(r##"<g fill="#66718a" opacity="{a:.2}">"##);
            for i in 0..3 {
                if p > i as f32 * 0.18 {
                    g += &format!(
                        r#"<circle cx="{:.1}" cy="{y:.1}" r="2.6"/>"#,
                        x + i as f32 * 9.0
                    );
                }
            }
            g + "</g>"
        }
        FxKind::Sweat => format!(
            r##"<path transform="translate({x:.1} {:.1})" d="M0 -5 C4 0 4 5 0 5 C-4 5 -4 0 0 -5Z" fill="#7fb8ff" opacity="{:.2}"/>"##,
            y + 26.0 * p,
            1.0 - p
        ),
        FxKind::Droplets => {
            let mut g = format!(r##"<g fill="#9bb4ff" opacity="{:.2}">"##, 1.0 - p);
            for i in 0..3 {
                let f = 1.0 + i as f32 * 0.5;
                g += &format!(
                    r#"<circle cx="{:.1}" cy="{:.1}" r="2.2"/>"#,
                    80.0 - 36.0 - 26.0 * p * f,
                    130.0 - 4.0 + 14.0 * p * i as f32
                );
            }
            g + "</g>"
        }
        FxKind::Sun => {
            let mut g = format!(
                r##"<g transform="translate(40 45) rotate({:.0})" opacity="{a:.2}"><circle r="{:.1}" fill="#f6b93b"/>"##,
                60.0 * p,
                5.0 + 3.0 * p
            );
            for i in 0..8 {
                g += &format!(
                    r##"<rect x="-1" y="-15" width="2" height="5" rx="1" fill="#f6b93b" transform="rotate({})"/>"##,
                    i * 45
                );
            }
            g + "</g>"
        }
        FxKind::Waves => {
            let mut g = format!(
                r##"<g fill="none" stroke="#4f6df5" stroke-width="2" stroke-linecap="round" opacity="{a:.2}">"##
            );
            for i in 0..3 {
                let r = 12.0 + i as f32 * 8.0 + 6.0 * p;
                g += &format!(
                    r#"<path d="M{:.1} {:.1} A{r:.1} {r:.1} 0 0 1 {:.1} {:.1}"/>"#,
                    36.0 - r * 0.7,
                    62.0 - r * 0.7,
                    36.0 + r * 0.2,
                    62.0 - r
                );
            }
            g + "</g>"
        }
        FxKind::Bubble => {
            let pop = p > 0.86;
            let r = if pop {
                11.0 + (p - 0.86) * 90.0
            } else {
                2.0 + 9.0 * (p * 1.6).min(1.0)
            };
            let fade = if pop {
                (1.0 - (p - 0.86) / 0.14).max(0.0)
            } else {
                1.0
            };
            format!(
                r##"<circle cx="{:.1}" cy="{:.1}" r="{r:.1}" fill="#ffffff" fill-opacity="0.45" stroke="#9bb4ff" stroke-width="1.6" opacity="{fade:.2}"/>"##,
                x + 8.0 * p,
                y - 44.0 * p
            )
        }
        FxKind::Butterfly => {
            let bx = 80.0 + 60.0 * (p * std::f32::consts::PI * 2.4).sin();
            let by = 60.0 + 22.0 * (p * std::f32::consts::PI * 3.3 + 1.0).sin() - 14.0 * p;
            let flap = 0.35 + 0.65 * (p * 90.0).sin().abs();
            format!(
                r##"<g transform="translate({bx:.1} {by:.1})" opacity="{a:.2}"><path transform="scale({flap:.2} 1)" d="M0 0 C-5 -9 -13 -6 -8 0 C-12 7 -5 8 0 0Z M0 0 C5 -9 13 -6 8 0 C12 7 5 8 0 0Z" fill="#ff9ad5"/></g>"##
            )
        }
        FxKind::Flash => format!(
            r##"<circle cx="80" cy="70" r="{:.1}" fill="none" stroke="#9bb4ff" stroke-width="3" opacity="{:.2}"/>"##,
            8.0 + 46.0 * p,
            1.0 - p
        ),
        FxKind::Orbit => {
            let mut g = String::from(r##"<g fill="#f2c94c">"##);
            for i in 0..3 {
                let t = p * 9.0 + i as f32 * 2.09;
                g += &format!(
                    r##"<path transform="translate({:.1} {:.1}) scale(0.7)" d="M0 -7 L2 -2 L7 0 L2 2 L0 7 L-2 2 L-7 0 L-2 -2Z"/>"##,
                    80.0 + 20.0 * t.cos(),
                    62.0 + 6.0 * t.sin()
                );
            }
            g + "</g>"
        }
    }
}

/// All the effects playing at `now`, as one SVG; None when nothing is visible.
pub fn svg(active: &[Active], now: u64) -> Option<String> {
    let parts: Vec<String> = active
        .iter()
        .filter_map(|a| a.progress(now).map(|p| shape(a.spawn.kind, &a.spawn, p)))
        .collect();
    if parts.is_empty() {
        return None;
    }
    Some(format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {SIDE} {SIDE}" width="{SIDE}" height="{SIDE}">{}</svg>"#,
        parts.concat()
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::render_bgra;

    const KINDS: [FxKind; 14] = [
        FxKind::Heart,
        FxKind::Note,
        FxKind::Spark,
        FxKind::Zz,
        FxKind::Bang,
        FxKind::Dots,
        FxKind::Sweat,
        FxKind::Droplets,
        FxKind::Sun,
        FxKind::Waves,
        FxKind::Bubble,
        FxKind::Butterfly,
        FxKind::Flash,
        FxKind::Orbit,
    ];

    fn one(kind: FxKind) -> Active {
        Active {
            spawn: FxSpawn {
                kind,
                delay_ms: 0,
                life_ms: 1000,
                x: 10.0,
                y: -40.0,
            },
            t0: 0,
        }
    }

    #[test]
    fn every_effect_draws_something_valid_at_every_moment_of_its_life() {
        for kind in KINDS {
            for ms in [0u64, 100, 250, 500, 750, 900, 990] {
                let svg = svg(&[one(kind)], ms)
                    .unwrap_or_else(|| panic!("{kind:?} at {ms} ms has nothing"));
                let img = render_bgra(svg.as_bytes(), 160)
                    .unwrap_or_else(|e| panic!("{kind:?} at {ms}: {e}"));
                let seen = img.as_chunks::<4>().0.iter().filter(|p| p[3] > 8).count();
                assert!(
                    seen > 6 || ms == 0 || ms >= 990,
                    "{kind:?} at {ms} ms draws {seen} pixels"
                );
            }
        }
    }

    #[test]
    fn effects_start_after_their_delay_and_end_with_their_life() {
        let a = Active {
            spawn: FxSpawn {
                kind: FxKind::Heart,
                delay_ms: 260,
                life_ms: 1500,
                x: 0.0,
                y: -30.0,
            },
            t0: 1000,
        };
        assert!(svg(&[a], 1100).is_none(), "not yet");
        assert!(svg(&[a], 1300).is_some());
        assert!(svg(&[a], 2759).is_some());
        assert!(svg(&[a], 2761).is_none());
        assert!(a.finished(2761) && !a.finished(2700));
    }

    #[test]
    fn nothing_playing_is_no_picture() {
        assert!(svg(&[], 5).is_none());
    }

    #[test]
    fn effects_stay_inside_the_picture() {
        // Each effect's centre, over its life, lands inside the 160 px canvas.
        for kind in KINDS {
            for i in 0..=20 {
                let ms = i * 49;
                let svg = svg(&[one(kind)], ms);
                if let Some(svg) = svg {
                    let img = render_bgra(svg.as_bytes(), 160).unwrap();
                    let n = 160usize;
                    // nothing on the outermost pixel ring: effects do not get cut off
                    let edge = (0..n)
                        .flat_map(|k| [(k, 0), (k, n - 1), (0, k), (n - 1, k)])
                        .filter(|(x, y)| img[(y * n + x) * 4 + 3] > 40)
                        .count();
                    assert!(
                        edge < 4,
                        "{kind:?} at {ms} ms touches the edge ({edge} pixels)"
                    );
                }
            }
        }
    }

    /// Writes a contact sheet of every effect to $FX_SHEET (an HTML file) for a look with the eyes.
    #[test]
    #[ignore]
    fn dump_effect_sheet() {
        let Ok(path) = std::env::var("FX_SHEET") else {
            return;
        };
        let mut html = String::from("<body style='background:#eef1fb;font:12px sans-serif;display:flex;flex-wrap:wrap;gap:8px'>");
        for kind in KINDS {
            for ms in [250u64, 550, 850] {
                if let Some(svg) = svg(&[one(kind)], ms) {
                    html += &format!("<div style='background:#fff;padding:4px;border-radius:8px'>{svg}<br>{kind:?} {ms}ms</div>");
                }
            }
        }
        std::fs::write(path, html).unwrap();
    }
}
