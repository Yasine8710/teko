# Teko brand

Source files: `knowledge/brand/`. Rebuild: `cargo run -p teko-pebble --example brand -- ../knowledge/brand` (from `src/`), then `python scripts/brand.py`.

## Pebble, six moods
`pebble-idle|listening|thinking|happy|oops|sleeping.svg`, 100 x 100, pearl body (pink, lilac, mint, cream gradient), two eyes, one soft highlight. They are the same files the app draws (`teko-pebble`), so the website and the app never drift. Mood meaning: idle = resting, listening = ears of sound, thinking = eyes closed with dots, happy = smile and blush, oops = surprised, sleeping = closed eyes and zz.

## Wordmark and lock-up
- Lowercase `teko`, Nunito ExtraBold (SIL Open Font License 1.1, Google Fonts), converted to outlines. No font is needed to use the SVGs.
- `wordmark.svg` (ink #1b2336) for light backgrounds, `wordmark-night.svg` (ink #eef0fa) for dark.
- `lockup.svg` / `lockup-night.svg`: Pebble idle on the left, wordmark on the right, gap 22 on a 100 unit Pebble, letter height 64.
- Clear space: half the Pebble's height on every side. Minimum size: Pebble 24 px, wordmark 56 px wide. Never recolour the Pebble, never stretch, never put the light wordmark on a light background.
- The UI font is Figtree (SIL OFL 1.1, shipped in `src/ui/fonts`). The wordmark is the only place Nunito appears.

## Colour tokens (Pearl and Pearl Night)
Defined once in `src/ui/theme.css`; the website must reuse these names and values.

| Token | Pearl | Pearl Night | Use |
|---|---|---|---|
| bg | #eef1fb | #12141f | window ground |
| surface | #ffffff | #1b1f30 | cards, inputs |
| text | #1b2336 | #eef0fa | body text |
| muted | #5b6680 | #a3acc6 | secondary text |
| accent | #4a64ec | #8da2ff | one accent, buttons, focus |
| on-accent | #ffffff | #10142a | text on accent |
| oops | #c23c5f | #ff8aa8 | errors |
| happy | #2e9c82 | #5fd6b8 | success |
| pearl | #ffd6f5 #b9c6ff #9ff0e4 #fff3b8 | same | gradient behind Pebble and brand art |

Text contrast is at least 4.5:1 in both themes (checked by `tests/ui/test_theme.py`).

## Shape and motion
Pill controls (radius 999), cards radius 22, spring easing `cubic-bezier(0.34, 1.56, 0.64, 1)` for things that arrive, `cubic-bezier(0.2, 0.8, 0.2, 1)` for things that move. Pebble is never shown with a face other than its six moods in static brand use.
