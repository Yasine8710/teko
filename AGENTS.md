# Teko: agent handoff

Read this first. It is the single place for "where are we, how do I work here, what bites". Rules for commits and edits are in [CLAUDE.md](CLAUDE.md). Product spec: [knowledge/spec.md](knowledge/spec.md). Plans: `knowledge/plans/` (one file per feature, newest date last). Live checks: [tests/live-checklist.md](tests/live-checklist.md).

Owner: Yassine (they/them). Wants short replies, previews before UI work, and every claim backed by command output.

## State (2026-12-01)
- Ask takes jobs (#100, branch `feat/ask-do-show`, worktree `.wt/askdo`, on main, version not bumped): Ask with nothing selected and a job in it (`command::is_job`) runs the voice command's plan from typed words (`agent::from_text`); `guide` gets `by` show/teko so "do it for me" skips the choice screen. Guide overlay is now option 3 "Kumo flies" (owner pick from a 5-option preview): no line or comet, the control lights as Kumo lands and Kumo looks at it; Do it for me frames the window and ripples each press. Plan `2026-12-01-ask-do-show.md`. Not run live.
- Version 0.22.0 on branch `feat/pebble-drop` (worktree `.wt/pebble-drop`, carries `feat/chat-kumo-sky`'s 3 commits, rebased on main 88689a0), installed on the owner's PC, merged by PR: Kumo drop (drag files onto Kumo: ring of actions, Ask Kumo picks, Shred with an undo window, Tidy up, Zip, Copy path, Extract text, Read aloud; Mist or Inhale catch, Settings > Kumo). Kumo's window is an OLE drop target (`teko_pebble::drop`); a drag shows `drop.html` around Kumo, which takes the drag via Tauri's drag-drop events. Plan `2026-12-01-kumo-drop.md`. Real-drag live rows unchecked.
- Version 0.21.0 on branch `feat/chat-kumo-sky` (worktree `.wt/chat-sky`): Alt+Q chat redesigned as Kumo Sky (owner picked it from previews, artifact https://claude.ai/artifact/CmPxWJa8kBoTC1VAqzd4oa). Fixed 760x700 card centred on every open, the mascot beside the close button (`chat_mascot` sends its SVG), drawer for chats, one round button (mic, send, stop). New attachments: PDFs go to the model as `Part::Document` (Gemini inline_data, Claude document, OpenAI file; Ollama refuses), Word/Excel/PowerPoint become text in `teko_core::office` (zip crate, deflate only), voice notes (`chat_rec_start/stop/cancel`, Gemini transcript sent as text, audio kept only in the window). Plan `2026-12-01-chat-kumo-sky.md`. Live rows unchecked.
- Backlog #75-#86 (2026-12-01, branch `feat/backlog-75-86`, worktree `.wt/backlog`, pushed to main, version still 0.20.0, not bumped): AI fallback to the next provider on busy/quota (#77), local speech to text with whisper.cpp v1.9.2 + base-q5_1 (#84, the binary was never run here), What's new card (#79, items in i18n `whatsnew.item*`), Send feedback (#80, opens an issue on `Yasine8710/teko-releases`, which does not exist yet: 404 until created), backup export/import (#83), undo for files/folders/servers the voice command made (#82), daily usage counter + warning (#78), Ctrl+Alt hold cheat sheet (#76), actions per program (#81), clipboard history in Finder (#85, off by default), accessibility pass (#86). Plan `2026-12-01-backlog-75-86.md`. Live rows unchecked. #75 (one launcher) cancelled by the owner: do not build it.
- Version 0.20.0 on branch `feat/readalong-live-dictation` (worktree `.wt/readalong`, from main 0.19.1), not merged: read-along card (Hop: a tiny mascot hops onto each word read aloud; `along.rs`, `ui/along.html`, `teko_core::along`) and live dictation (tap Ctrl+Alt+M, words typed while you speak, self-corrections and background voices dropped; `dictate.rs`). Plan `2026-11-30-read-along-live-dictation.md`. Live rows unchecked.
- Before that: version 0.19.1 on `origin/main`, branch `v1`, pushed with `git push origin v1:main`. Installed build on the owner's PC may lag: check `%LOCALAPPDATA%\Teko\teko.exe` version.
- Open issues: #24 (owner signs off every live-checklist row) and #28 (epic, closes with its children). Everything else is closed. Do not close #24 yourself.
- 0.16.0 (2026-11-27): voice command builds whole tasks (folder, write_file, open_folder VS Code/Explorer, serve on 127.0.0.1, typing follows the window that opened) and the listening-cancel freeze fix in Recorder Drop. Plan: voice-command.md update section. Live rows unchecked.
- Not committed (2026-11-30, `.wt/voice-live`): voice command live words. While the person speaks the card types what they say (`agent://partial`, one Gemini transcription request at a time on the audio so far, ~1.1 s behind), the window in front + UI language + Start menu app names go with the audio, one retry on flash when a plan is rejected, end of speech after 800 ms. Gemini Live was tried and gives no partials (plan `2026-11-30-voice-live.md`). Live rows unchecked.
- 0.18.1: Do it for me presses through the target window's UIA tree (the point lookup hit the overlay and never pressed), the first AI call runs during the choice screen, 0.9 s before each press.
- Last features: Guide modes (0.18.0: Show me or Do it for me: a choice screen after the request, or Settings > Voice > How Guide runs; Teko presses safe controls through UIA, never types, hands back risky ones; plan `2026-11-27-guide-mode.md`), Kumo (0.15.0: soft 3D cloud mascot, now the default and the app icon; UI text says Kumo, code and settings keys still say pebble), Highlight and ask take two (0.14.0: arrow + dot pointer, picture menu in the ring/arc/dial style with voice at the same time, start from the menu or voice command "highlight"), Guide (voice "show me how", 0.12.0, owner says it works but needs refinement), Highlight and ask (0.13.0, Ctrl+Alt+P), themes, memory, actions tab, history/about, dictation, Brook, Finder, mascots.
- 0.17.0 (2026-11-27): Brook runs on `prism-engine` (MIT, pinned 419d4c9) instead of the deleted `teko-fetch`; same Brook UI and commands. Plan: brook.md last section. Live rows "Prism engine" in the checklist are open. 0.17.1/0.17.2: resume keeps the saved percent while the engine asks the server, "Waiting for the server" when no connection answers; live-checked over CDP 2026-11-28 (16 parts, pause/resume, resume from file, SHA-256, no-range, 404). Some speed-test hosts (proof.ovh.net) stop answering after many connections.
- Not verified live: the voice command with a working microphone (owner's mic is muted in Windows), Guide on two monitors and at 125%/150% scale, Guide narration, Guide choice cards with real mouse clicks (overlay is non-focusable) and Do it for me on real apps, dictation and memory in daily use.
- Do it for me drives the real pointer (branch `feat/ask-takeover`, worktree `.wt/takeover`, 2026-12-02): glide + click + type + scroll, one AI look per screen with a window picture, Comet/Route map/Halo looks (`guide_style`), "press it?" card before send/submit/pay/delete, mouse move or Esc lets go. Plan section "Takeover" in `2026-12-01-ask-do-show.md`. Not run live; never run it against the owner's desktop from a test.
- Known Guide refinements wanted: Pebble can cover a neighbouring control, the tip card can overlap controls, tutorials that must open a program first are untested.

## Heads-up for everyone (2026-11-27, 0.15.0): the mascot is now Kumo
- The owner chose **Kumo**, a soft 3D cloud, as Teko's mascot and identity. It is the default mascot and the app icon (blue rounded tile).
- Every user-facing "Pebble" now says **Kumo** in all five `i18n/*.json` files, the tray menu (`main.rs`) and `agent.html`. New UI strings must say Kumo. Only the picker tile `mascot.pebble` keeps the old name, because Pebble is still one of the five mascots.
- Code, crates, files and settings keys keep the `pebble` names (`teko-pebble`, `pebble.rs`, `show_pebble`, `pebble_mascot`, `pebble_life`). Do not rename them: saved settings files depend on them.
- Default `pebble_mascot` is `"kumo"`; an unknown id falls back to Kumo. UI tests expect Kumo (`test_settings.py` tab names and mascot tiles, `test_chat.py` "Kumo is here").
- Art: `node scripts/gen_mascots.mjs` writes `data/brand/mascots/kumo.{svg,parts}` (it also rewrites the other mascots' parts with LF endings only; `git checkout --` those). App icons: `python scripts/export_brand.py` (Inkscape), then delete the `android/`, `ios/` and `icon.icns` it creates in `src/app/icons`.

## Layout (Rust workspace in `src/`, Tauri 2 app)
| Path | What |
|---|---|
| `src/crates/teko-core` | Pure logic, no Windows calls: settings, command plan (`command.rs`), guide (`guide.rs`), actions, memory, dictation, endpoint, i18n helpers. Test here first. |
| `src/crates/teko-ai` | Providers (Gemini, Anthropic, OpenAI, Ollama), streaming, function calling, voices. |
| `src/crates/teko-win` | Windows layer: audio, UIA (`uia.rs`), input, clipboard, screen, OCR, foreground. |
| `src/crates/teko-pebble` | The mascot window, animation, mood and activity state machine. |
| `src/app/src` | Tauri app: one file per feature (`agent.rs` voice command, `guide.rs`, `bubble.rs`, `chat.rs`, `brook.rs` (Brook runs on the `prism-engine` git crate, pinned in `app/Cargo.toml`, license in `THIRD_PARTY.md`), `finder.rs`, `dictate.rs`, `screen_tools.rs`, `read_aloud.rs`, ...). `main.rs` registers commands and windows. |
| `src/ui` | Plain HTML/CSS/JS windows (no framework). `theme.css` tokens, `i18n/*.json` (en, fr, es, de, ar), `lib/*.js` per window. |
| `tests/ui` | Playwright (Python) per window. `tests/live-checklist.md` is for the owner. |
| `knowledge/` | spec, plans, brand. `scripts/check.ps1` is the gate. |

Voice command pipeline: shortcut Ctrl+Alt+G -> `agent.rs` record + endpoint -> `ai::plan` (function calling, `command::declarations()`) -> `Plan::from_calls` -> approval for risky steps -> `run_step`. New voice abilities are a new `Step` variant plus a declaration in `command.rs`.

Shortcuts: Ctrl+Alt+Space ask, Ctrl+Alt+G voice command, Alt+Q chat (toggle), Ctrl+Alt+R read aloud, Ctrl+Alt+T translate, Ctrl+Alt+F Finder, Ctrl+Alt+M dictate (tap to start and stop, or hold), Ctrl+Alt+J Brook, Ctrl+Alt+P highlight and ask.

## Build, run, test (run in `src/` unless noted)
- Fast check: `cargo clippy --workspace --all-targets -- -D warnings` then `cargo test --workspace --no-fail-fast`.
- UI: `python tests/ui/test_<name>.py` from the repo root, one file at a time (13 files). Gate = `powershell -File scripts/check.ps1`, but run its steps separately if you redirect output (PowerShell 5.1 turns cargo stderr into errors).
- Quick exe: `cd src/app && npx --yes @tauri-apps/cli@2 build --no-bundle` (a plain `cargo build --release` does not embed the UI).
- Signing (needed for every installer build since auto-update): `$env:TAURI_SIGNING_PRIVATE_KEY = Get-Content "$HOME\.tauri\teko-updater.key" -Raw; $env:TAURI_SIGNING_PRIVATE_KEY_PASSWORD = ""`. Without it `build --bundles nsis` fails at the signing step. The key lives only on the owner's PC; lose it and installed copies can never update again. `--no-bundle` builds need no key.
- Release (owner-triggered only): build the installer, `python scripts/update_manifest.py <version> "<notes>"`, then a GitHub release `v<version>` on `Yasine8710/teko` with `Teko_<version>_x64-setup.exe`, its `.sig` and `latest.json`. Teko checks `releases/latest/download/latest.json` 60 s after start and every 6 h; it only works once the repo is public.
- Installer: bump the version in `src/Cargo.toml` and `src/app/tauri.conf.json`, `build --bundles nsis`, kill `teko.exe`, then `Start-Process <setup.exe> -ArgumentList "/S" -Wait` (killing it before the installer ends aborts the install), then start `%LOCALAPPDATA%\Teko\teko.exe`.
- Live test without touching the desktop: set `WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS=--remote-debugging-port=9333 --remote-allow-origins=*`, start `teko.exe`, start it a second time (opens Settings), then Playwright `connect_over_cdp("http://127.0.0.1:9333")` and call commands with `window.__TAURI__.core.invoke`. Windows created after you connect only show after you reconnect. `guide_start(goal)` starts a guide without voice.

## Hard rules and traps
- Never send input to the owner's live desktop. Never `git add -A`, `commit -a`, `reset`, `stash`, or delete another session's branch or worktree. Stage exact paths, run `git status` first. Another agent works in this repo.
- A sync `#[tauri::command]` runs on the main thread inside a WebView2 callback: building a window there hangs the app. Use `crate::lock::off_callback(...)` or build windows on a thread (see `screen_tools.rs`, `brook.rs`, `guide.rs`).
- Log calls (`log(&format!(..))`) must not name user content: the test `log_audit` fails on words like text, answer, reply, title, prompt, key in the call. No goals, names, transcripts or keys in `teko.log` (`%APPDATA%\Teko\teko.log`).
- UI tests: define tests above `main()` or they never run. The harness CSP forbids `wait_for_function` with strings and `add_style_tag`; use `wait_for(page, "js")` from `test_bubble.py`.
- teko-win desktop-focus tests (screen, uia, capture) fail now and then when the desktop is in use; rerun when idle.
- Edit files with the Edit tool or Python, never PowerShell `Set-Content` (BOM, UTF-8 damage). Heredocs with backslashes or quotes in Bash break Python snippets: write a script file instead.
- Light theme text must keep 4.5:1 contrast (`test_theme.py` checks it). Every new window links `theme.css` and `lib/theme.js` and gets added to `PAGES` in `test_theme.py`.
- Every new UI string goes in all five `i18n/*.json` files (`test_i18n.py` checks parity and placeholders).
- New settings field: add it to `crates/teko-core/src/settings.rs` (struct and Default), `tests/ui/test_settings.py` `DEFAULTS`, and the Settings page.
- Microphone silent or "I didn't hear": Windows mute. `audio.rs` detects it and says so; never unmute it for the owner.
- Commits: one line, past tense, `<Action>: <What> (<Metrics>). <Details>.` No co-author trailer. Run the gate before each commit.

## Branches and worktrees (do not delete)
`v1` is the working branch. Side worktrees exist under `.wt/` and `../teko-wt-screen` (branches `v1-find`, `v1-veil2`, `feat/teko-mascots`, `v1-screen`); they hold old experiments and belong to earlier sessions. Ask the owner before removing any.

## When you finish a piece of work
Update this file's State section, add live-check rows to `tests/live-checklist.md`, add or update the plan in `knowledge/plans/`, commit with exact paths, push `v1:main`.
