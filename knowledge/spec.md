# Teko: design spec (v1.0)

Date: 2026-11-23. Status: approved in brainstorming, pending owner review of this file.

## 1. Product

Teko is a Windows 11 AI companion for everyday users. A small iridescent character, **Pebble**, lives on the desktop. Select text, press one shortcut, and Pebble flies to the cursor and fixes, rewrites, translates, explains or answers. It also chats, listens, reads the screen, finds files and can operate the PC with step-by-step approval.

- Feature baseline: orbit-rs (Yasine8710/orbit-rs, main dcbb654). orbit-rs is a **reference and bug list only**. No code is copied: Teko is written from scratch.
- Name: Teko. Checked 2026-11-23: no AI product uses it. Non-AI uses exist (Teko, a Vietnamese retail-tech company; the Teko people of French Guiana). A trademark search is needed before the public launch.
- Audience: everyday Windows users (students, office workers). Friendly, mascot-led, still polished.
- AI access: a guided free Gemini key at first run. Anthropic, OpenAI and Ollama are under Advanced. Teko has no backend.

## 2. Scope

### v1.0
| Area | Contents |
|---|---|
| Text actions | Fix, Rewrite, Translate, Explain, free Ask, on the selected text in any app. The result is previewed inside the text; Tab keeps it, Esc discards it. |
| Chat | Chat window, threads, local history with search, file and screenshot attachments, model picker. |
| Voice | Hold the shortcut to talk; optional read-aloud of answers. |
| Screen tools | Pick a region: OCR it, or ask about it. |
| Find | File search through Windows Search (SystemIndex), with a file-name walk as fallback. |
| Computer control | The agent proposes a plan; the user approves it and each step; Esc kills it; it refuses password fields and payment pages. |
| Platform | Tray, single instance, autostart option, updater, opt-in crash reports, installer, 5 UI languages (EN, FR, AR with RTL, ES, DE). |

### Not in v1.0
- Dynamic island or taskbar replacement: moved to v1.1, to be redesigned around Pebble.
- Windows code signing: the website explains the SmartScreen step.
- Hosted AI backend and accounts.
- Website and videos: separate project after v1.0.

## 3. Visual identity

- Direction: **Buddy**. Pebble is the interface: a character beside the cursor that answers in speech bubbles.
- Theme: **Pearl Night**. Background `#050608`, surface `#171c24`, line `#232a34`, text `#eef3fa`, muted `#8792a3`, accent ice `#9fd4ff`. Pebble body = pearl gradient `#ffd6f5 → #b9c6ff → #9ff0e4 → #fff3b8`, with a slow hue shift that runs only while Pebble is active.
- Mascot: **Pebble**, an asymmetric smooth stone, taller on one side, with eyes set off-centre that look toward the selection. Moods: idle, listening, thinking, happy, oops, sleeping.
- Type: Segoe UI Variable (native) in the app. The "teko" wordmark is lowercase, in a rounded geometric OFL font, outlined.
- Brainstorm mockups: `.superpowers/brainstorm/` (git-ignored). The chosen screens are `buddy-themes.html` (Pearl Night) and `mascot-shape.html` (B, Pebble).

## 4. Architecture

Rust workspace on Tauri 2. The UI pages run in WebView2. Pebble is drawn natively.

| Unit | Responsibility | Depends on |
|---|---|---|
| `teko-core` | Settings, history (SQLite), actions, prompts, i18n. No Windows API. | none |
| `teko-ai` | Providers (Gemini default, Anthropic, OpenAI, Ollama), streaming, mapping errors to plain messages. | core |
| `teko-win` | All `unsafe` Windows code: selection capture (UI Automation, clipboard fallback), SendInput, OCR (Windows.Media.Ocr), Windows Search, mic and speaker, Credential Manager. Dedicated threads; every call has a timeout. | core |
| `teko-pebble` | Native mascot window: a Pebble-sized layered window (UpdateLayeredWindow), repainted only on change; DirectComposition only if live tests show tearing, topmost, no activation. Still when idle. | core |
| `teko-agent` | Plan, approval for each step, execution, kill switch, refusal rules. | win, ai |
| `src-tauri` (app) | Tray, single instance, global shortcut, updater, crash hook, wiring. | all |
| `ui/` | Bubble, chat, settings, onboarding, Find, agent approval. Pearl Night tokens. Exactly one WebView2 environment. | none |

Core loop: shortcut → `teko-win` captures the selection → Pebble flies to the cursor → bubble offers actions → `teko-ai` streams → preview in the text → Tab makes `teko-win` replace the text, Esc discards the preview.

### Orbit lessons, required from day one
1. Every popup and Pebble window is created topmost. Orbit's ring stayed buried under fullscreen apps.
2. Copy and paste send no stray Alt key-up. In Notepad, Orbit triggered KeyTips and Ctrl+C was swallowed.
3. Teko never spawns PowerShell per action. Orbit's capture took 1-2 s because of it.
4. No layered full-size windows. Orbit showed an opaque band.
5. Idle motion has a CPU budget, not a ban: every window update costs about 0.5 ms of CPU, so Pebble's life is limited to 20 redraws and 10 moves a second, floats in about 3.5 one-pixel steps a second, pauses when a full-screen app, the lock screen, battery saver or ten quiet minutes hide or ignore it, and Calm (a blink every 20 to 40 s) costs nothing. Atoll's Pip cost about 4% CPU; Teko's Playful default is measured and stays near 0.4%.
6. Exactly one WebView2 environment. A second one doubled memory in orbit-rs.
7. No countdown or progress-drain lines anywhere (owner rule).
8. The default shortcut is checked for conflicts at startup, with a plain-words warning and a rebind option.
9. Updates come from a public releases repo. Orbit's updater got a 404 while its repo was private.
10. UI tests never send input to the owner's live desktop. They use a dedicated test window. Orbit keystrokes once leaked into a terminal.

## 5. UX

### Input
- One global shortcut, rebindable, default `Ctrl+Alt+Space` (Orbit's).
  - **Tap with a selection:** the bubble offers **F**ix, **R**ewrite, **T**ranslate, **E**xplain, or typing to Ask.
  - **Tap without a selection:** an Ask box with **S** Screen, **D** Find, **C** Do it for me (agent).
  - **Hold for 400 ms or more:** push-to-talk. Releasing the key sends; a hold let go before 800 ms opens the menu like a tap.
- Inside the bubble, single keys work as listed above. Tab = keep, Esc = discard or close.

### Results
- Text edits show as an inline preview over the original text. Tab replaces it, Esc restores it.
- Long answers appear in the bubble. "Continue in chat" carries the context to the chat window.
- If the replace fails, the answer is copied and Pebble says "Copied. Paste it with Ctrl+V".

### Pebble behaviour
- Docks in a corner the user chooses (default: bottom right, above the taskbar).
- Flies to the cursor only when summoned and returns when the bubble closes. It never steals focus.
- Still when idle, with an occasional gesture every 20-40 s (blink, glance). The shimmer runs only while active.
- Moods map to state: listening, thinking, happy (done), oops (error), sleeping (paused).

### First run (target 90 s)
1. Pebble says hi.
2. Language.
3. Gemini key: a button opens Google AI Studio, the user pastes the key, and Teko validates it with a live call.
4. Microphone permission (skippable).
5. A 3-step practice on a sample text inside the onboarding window.

### Settings
Five tabs: General, AI, Voice, Pebble, Privacy. Every option has one line of help. "Check my PC" runs a self-test of capture, OCR, mic, speaker, provider, search and update reachability.

## 6. Errors, privacy, updates

| Situation | Behaviour |
|---|---|
| Missing or invalid key | Pebble shows the oops mood: "Your AI key isn't working" with a [Fix key] button. |
| Rate limit or quota | One automatic retry after 5 s, then an offer to switch provider. |
| Offline | Immediate message. No waiting spinner. |
| Capture blocked by the app | Falls back to the clipboard, says so, and never sends an empty prompt. |
| Hung Windows call | Timeout; Teko stays responsive. |
| Clipboard | Saved before capture and restored after, covered by tests. |

- **Crash reports:** opt-in and local. A panic hook writes a minidump to `%APPDATA%\Teko\crashes\`. The next start asks "Send report?" and opens a pre-filled GitHub issue or email. Nothing leaves the PC without a click.
- **Privacy:** API keys live in Windows Credential Manager. History is local, with a one-click wipe. Screenshots go only to the chosen provider, and only on a user action. No analytics.
- **Updates:** the Tauri updater with a signed manifest from the releases of `Yasine8710/teko`, which the owner is making public (a separate releases repo was tried in 0.54.0-0.54.1 and deleted).

## 7. Budgets (measured on the owner's PC)

| Metric | Budget |
|---|---|
| Idle RAM | < 60 MB |
| Idle CPU | ~0% (no repaint when idle) |
| Shortcut → Pebble at the cursor | < 150 ms |
| Shortcut → first streamed token (Gemini Flash) | < 1.5 s |
| Installer size | < 15 MB |

## 8. Testing

- **Unit:** `teko-core`, and `teko-ai` against a mock streaming server.
- **Integration:** `teko-win` against a WinForms test target window, never the live desktop.
- **UI:** headless Playwright on the `ui/` pages, with screenshot baselines.
- **Local gate:** `scripts/check.ps1` runs fmt, clippy, tests and the budget checks. It must be green before every commit. There is no CI because the GitHub account is billing-locked.
- **Live checklist (`tests/live-checklist.md`):** the owner runs it on their PC and every row must pass before v1.0.0:
  - Capture and replace in Notepad, Word, Chrome, VS Code, Discord, and a fullscreen app.
  - Voice in and out.
  - OCR region.
  - Find in EN, FR and AR.
  - Agent: 3 tasks, plus an Esc stop mid-task.
  - Update from v1.0.0 to v1.0.1 from the public repo.
  - Crash report flow.
  - Onboarding on a clean Windows account.
  - 125% DPI, plus a second monitor if one is available.

## 9. Brand deliverables (`data/brand/`)
- Pebble master SVG: body, eyes, 6 moods.
- App icon: the Pebble silhouette on a `#050608` tile at 16, 24, 32, 48 and 256 px, plus a `.ico`, hand-checked at 16 px.
- Wordmark "teko", outlined, plus the lock-up with Pebble.
- Tokens in `knowledge/brand.md`, shared by the app and the future website.

## 10. Milestones (each ends with a demo the owner approves)
| M | Contents |
|---|---|
| M0 | Repo, brand masters and icon, Tauri shell with tray, Pebble window docking. |
| M1 | Core loop: shortcut, capture, bubble, Gemini streaming, inline preview, replace. Onboarding. |
| M2 | All actions, all providers, chat and history, settings, 5 languages. |
| M3 | Voice, read-aloud, screen tools. |
| M4 | Find, agent. |
| M5 | Crash reports, updater, installer, public releases repo, live checklist sign-off, v1.0.0. |

## 11. Repo layout
`src/` (Rust workspace + `ui/`), `knowledge/` (this spec, brand.md, decisions), `data/` (brand masters, fixtures), `tests/` (integration tests, live checklist), `results/` (budget runs, screenshots), `METADATA/`, `scripts/` (check.ps1, brand export), plus `README.md` and `CLAUDE.md`.
