# Choice menu: Ring, Arc, Dial with Orbit's shortcuts

Status: waiting for owner approval. Previews: https://claude.ai/artifact/6NnvgVcLr31dCHGivatDBf (A Ring, B Arc, G Dial).

## Goal
Shortcut on selected text, Pebble flies in, a menu blooms around it, a pick is absorbed, the answer card grows out. Three styles ship (A Ring, B Arc, G Dial); the user picks one in Settings. Every key matches Orbit.

## Orbit's keys (read from ai-desktop-companion src/menu.ts, result-popup.ts, settings-schema.ts, manual-input)
| Where | Orbit | Teko today | Change |
|---|---|---|---|
| Main shortcut | Ctrl+Alt+Space | Ctrl+Shift+Space | default becomes Ctrl+Alt+Space; a saved old default migrates |
| Read aloud | Ctrl+Alt+R | Ctrl+Alt+R | none |
| Translate and read | Ctrl+Alt+T | Ctrl+Alt+T | none |
| Menu open | Up/Left previous, Down/Right next (wraps), Enter picks, 1-9 pick, Esc closes, closes by itself after 10 s | chip letters, Tab | use Orbit's; no 0, no letters |
| Answer box | Ctrl+Alt+C copy, Ctrl+Alt+V replace, Ctrl+Alt+D dismiss, Ctrl+Alt+S settings (error with a settings fix), Esc closes | Tab replace, Ctrl+Shift+C copy, Alt+S settings | use Orbit's |
| Typed question | Ctrl+Enter sends, Esc cancels | Enter sends | use Orbit's |
| Teko only | none | Alt+Q opens chat | keep |

Rule from Orbit kept: the digit order is frozen once you press any key, so 3 never changes meaning under you. Orbit's popup chords may not be used as the main shortcut (validation).

## Steps (each ends green: scripts/check.ps1)
1. teko-core: default shortcut + migration, popup chord constants and conflict check, `MenuStyle {ring, arc, dial}` setting, pure menu model (order from the actions registry, key map, wrap, freeze-after-touch). Rust tests.
2. UI: `lib/menu.js` with one state machine and three renderers; pick-by-pointer-direction for the ring and arc, wheel/arrows for the dial; reduced-motion fade. UI tests per style under the Tauri nonce policy.
3. Wire into the bubble window: the menu is the first step of a session, the answer card grows out of the same window. Window is sized tight to the menu so it blocks as little of the screen as possible.
4. Answer box and ask box get Orbit's chords; Esc stack as Orbit's escape-key.
5. Settings: Menu style (with a small live preview) and a read-only list of all shortcuts.
6. Verify: fake-AI-server tests of the full flow, real-app sandbox check, live-checklist section, then build 0.4.0 and install only on your word.

## Decisions I made (veto any)
- Tab stays as a silent extra for Replace (spec's core loop, no clash). Everything visible and documented is Orbit's.
- The 10th choice (Ask) is reached with the arrows or Enter, as in Orbit: digits stop at 9.
- Pointer pick is an addition (Orbit's ring ignores the mouse).

## Risks
- Ctrl+Alt is AltGr on AZERTY and some other layouts; Orbit has the same trait. Global hotkeys still fire, but inside a text box these chords may type a character.
- A bigger window than today's bubble can cover things; mitigated by tight sizing, confirmed live only on your PC.
