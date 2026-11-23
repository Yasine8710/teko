# Teko v1 implementer brief

Every implementer reads this file first, then only the spec sections and issues named in their task. Spec: `knowledge/spec.md`. Issues: `gh issue view <n> -R Yasine8710/teko` (gh = `C:\Program Files\GitHub CLI\gh.exe`).

## Ground rules
- Branch `v1`. Cargo runs in `src/`. The gate `powershell -File scripts/check.ps1` (repo root) must print CHECK OK before every commit.
- One commit per issue, one line, past tense: `<Action>: <What> (<Metrics>). <Details>. Closes #N.` No co-author trailer.
- TDD for logic: write a failing test, then the code, then see it pass. Windows integration code is tested against windows you create (a WinForms/Win32 test window), **never** the owner's live desktop: no SendInput or clicks into other apps, no global hooks in tests.
- Write files with the Write/Edit tools or Python. Never PowerShell Set-Content (it adds a BOM).
- Crates.io is slow here: run `cargo fetch` with long timeouts and retry on timeout.
- Errors the user can see use plain words (spec section 6). Internal errors go to `log()`, which appends to `%APPDATA%\Teko\teko.log`.
- Orbit lessons (spec section 4) are hard rules: topmost popups, no stray Alt key-up, no PowerShell/process spawn per action, no layered full-screen windows (except the temporary region picker), no idle animation loops, **one** WebView2 environment (all Tauri windows share the app's default data dir), no countdown or drain lines, a shortcut conflict check, no input to the live desktop in tests.
- YAGNI: build what the issue asks. Leave a `shortcut:` comment for known limits.

## Layout and contracts

### Crates (`src/crates/`)
| Crate | Owns | Public API (keep the names stable) |
|---|---|---|
| `teko-core` | Pure logic: settings, dock math, actions/prompts, history store (rusqlite, bundled), diff for previews | `settings::{Settings, load, save, default_path}`, `actions::{Action, build_prompt}`, `history::Store`, `diff::word_diff` |
| `teko-ai` | Providers + streaming (tokio + reqwest with rustls) | `Provider` enum {Gemini, Anthropic, OpenAI, Ollama}; `async fn stream(cfg: &ProviderConfig, req: &ChatRequest, on_delta: impl FnMut(&str)) -> Result<String, AiError>`; `AiError::{BadKey, Quota, Offline, Cancelled, Other(String)}` with `user_message(lang)` |
| `teko-win` | Every `unsafe` Windows call except Pebble: selection capture, paste/replace, clipboard save/restore, foreground tracking, screenshot, OCR (Windows.Media.Ocr), Windows Search, UIA tree, SendInput, mic capture, TTS | One module per concern: `capture`, `paste`, `clipboard`, `input`, `screen`, `ocr`, `search`, `uia`, `audio`, `tts` |
| `teko-pebble` | Pebble window, moods, flight animation | `PebbleWindow`, `Mood`, `fly_to(x, y)`, `dock()` |
| `teko-agent` | Agent planning and execution with approval gates | `Plan`, `Step`, `Agent::plan()`, `Agent::run_step()`, refusal rules |

### App (`src/app`)
- Tauri 2 with plugins: single-instance, global-shortcut, updater (M5).
- `tauri.conf.json` sets `app.withGlobalTauri: true`. The UI is vanilla HTML/CSS/JS modules with **no bundler and no framework**.
- Commands live in `src/app/src/commands.rs`. Streaming output goes to the UI as events: `ai://delta {id, text}`, `ai://done {id, text}`, `ai://error {id, message}`.
- Windows (created on demand, then reused):
  - `bubble`: transparent, no decorations, always on top, skip taskbar. Sized to its content.
  - `chat`, `settings`, `onboarding`: normal frameless windows with a Pearl Night title bar.
  - `picker`: temporary full-screen region picker, destroyed after use.
  - `agent`: an approval panel.

### UI (`src/ui/`)
- `theme.css` holds the Pearl Night tokens. The visual reference is the "Pearl Night" card in `.superpowers/brainstorm/*/content/buddy-themes.html`. Tokens: bg `#050608`, surface `#171c24` / `#0f1318`, line `#232a34`, text `#eef3fa`, muted `#8792a3`, accent ice `#9fd4ff`, pearl gradient `#ffd6f5 #b9c6ff #9ff0e4 #fff3b8`.
  - Font: Segoe UI Variable.
  - Bubble radius `18px 18px 18px 6px`. Chips are pill-shaped.
  - Motion: springs and short fades only; no looping idle animation.
- `i18n.js` plus `i18n/{en,fr,ar,es,de}.json`. Arabic sets `dir="rtl"` on `<html>`. Every UI string goes through `t(key)`.
- Pages: `bubble.html`, `chat.html`, `settings.html`, `onboarding.html`, `picker.html`, `agent.html`. Shared code is `ui/lib/*.js`.
- UI tests: Playwright (Python, `msedge` channel) loads pages with a stubbed `window.__TAURI__`. Tests live in `tests/ui/` and screenshots go to `results/ui/`.

### Interaction contract (spec section 5)
- The global shortcut defaults to `Ctrl+Shift+Space`. Tap means released in under 250 ms; hold means 250 ms or more (push-to-talk).
- **Tap with a selection:**
  1. Remember the foreground window.
  2. Wait until Ctrl, Shift and Alt are physically released (up to 600 ms), then capture. Never inject Ctrl+C while Shift is held, because Ctrl+Shift+C opens devtools.
  3. Pebble flies next to the cursor and the bubble opens beside it with action keys F/R/T/E or type-to-Ask.
  4. Fix and Rewrite show a word diff preview in the bubble. **Tab** restores focus to the remembered window and pastes the result, with the clipboard saved and restored. **Esc** closes the bubble.
  5. If the paste fails, the answer is copied and the bubble says "Copied. Paste it with Ctrl+V".
- **Tap with no selection:** an Ask box, with **S** for screen region, **D** for Find and **C** for agent.
- Pebble moods: idle, listening, thinking, happy, oops, sleeping. Pebble returns to its dock when the bubble closes.
- Spec deviation (accepted): the "preview inside your text" is shown as a diff in the bubble anchored at the selection. Real in-text overlay would need per-app text geometry.

## Verification each task must report
- Gate output tail: the test count and CHECK OK.
- What was verified live without touching the desktop, and what was not verified (this goes to the owner checklist).
- The SHA and the issue number closed. The **controller** closes issues with gh after review, not the implementer.
