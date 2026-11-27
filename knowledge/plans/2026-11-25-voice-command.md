# Voice command: say it, Pebble does it on the PC

Status: design preview shown; waiting for owner approval before any code. Preview: see the artifact linked in the chat.

## What the owner wants
One shortcut, Pebble listens, the person says what they want, Pebble does it. Orbit did this with a screenshot per step sent to the AI (5 to 10 s a step). Teko must be fast: a fraction of a second to a few seconds. No screenshot loop.

## Why Orbit was slow, and the replacement
Orbit: speech to text, then screenshot, vision model picks a click point, click, screenshot again, up to 25 times. Each round is a picture upload plus a model look (2 to 6 s). The picture is the costly part.
Teko: four lanes, the cheapest that works.
1. **Instant (no AI call).** A local grammar matches common commands and runs them with Windows itself: volume, mute, brightness, open an app, site or setting, lock, snap, minimise, maximise, close window, play/pause/next, timers, find a file. About 0.3 s after speech ends.
2. **One plan (one AI call).** Gemini takes the audio directly (no separate transcription) and answers with the whole list of steps as tool calls; Teko runs them in order locally. About 1 to 2.5 s. Measured so far: a Gemini speech request starts in about 2 s; planning is text-only and should be faster, to be measured.
3. **Read and press.** For things inside an app, Teko reads the window as text with UI Automation (every button, field and menu with its name, no picture), the AI picks the control, Windows presses it (Invoke, Toggle, SetValue), no mouse movement. Measured on this PC: Chrome 323 controls (123 labelled and clickable) in 0.36 s; Teko's own window 127 in 0.18 s. About 2 to 5 s for a task.
4. **Look (screenshot).** Only for apps that expose nothing, or when asked. Off by default.

## Tools (all native, Orbit lesson 3: no PowerShell per action)
Open app/URL/file/Settings page (ShellExecute, Start menu apps, ms-settings: links); windows (focus, snap, minimise, maximise, close, move to monitor); volume, mute, brightness, dark mode, lock, sleep, screenshot to clipboard; media keys; clipboard; type text and press keys (SendInput); files (Windows Search, move, rename, copy, Recycle Bin delete); UI Automation read and press; web search; timers. No arbitrary command line, no PowerShell.

## Safety (spec section on computer control, kept, but not one approval per step)
- Reversible things just run (volume, opening, window layout).
- Irreversible or outward things (delete, send, pay, install, security settings, anything that posts text to someone) show one card for the whole plan and wait for Enter.
- Esc stops at once and says what was already done.
- Undo for volume, window layout, moves, renames, Recycle Bin deletes.
- Never: password fields (detector exists), payment and banking pages, administrator windows (Windows blocks it anyway), hidden shells. Pebble says so out loud.
- Privacy: the audio and the window text go to the chosen AI provider for that command; nothing is logged with content (log audit rule).
- A per-command limit of 12 steps and a repeat guard.

## Honest limits
- "Anything on the PC" is not possible: apps that expose nothing to Windows (some games, drawing canvases) need lane 4; Windows blocks input into administrator windows; browsers and Electron apps expose less than native ones.
- Speed depends on the lane. Lane 1 is truly instant; lane 3 is seconds, not fractions of a second.
- AI planning needs the internet; lane 1 works offline. Only Gemini takes audio directly today, so other providers use Windows speech recognition first.

## Design (preview)
Shortcut (default Ctrl+Alt+G, editable) -> Pebble flies in, a pearl ribbon around it follows the voice, the words appear as you say them -> the plan appears as a few steps, each ticks done with a rising note (no countdown or draining lines, owner rule) -> one approval card only when needed (worried face, question sound) -> happy hop and chime, with Undo; refusal: shake, low double tone, plain reason.
New sounds: listen start, word tick, plan ready, step done (rising scale), needs OK, all done, oops, refused, undo.

## Steps (each ends green: scripts/check.ps1)
0. Measure: planning latency with Gemini flash-lite (tool call from text and from audio) with the owner's key, about 6 short calls; UI Automation coverage on the owner's open apps (done once: counts and times only).
1. teko-core: command grammar (lane 1), plan and step types, risk classes, refusal rules, step limit. Heavy tests.
2. teko-win: input injection (SendInput), window control, volume and brightness, launch, file ops, UIA read and invoke. Tests on test windows.
3. teko-ai: tool-calling for Gemini (audio in), OpenAI and Anthropic (text in); plan parsing; mock-server tests.
4. teko-agent: the runner (approval, Esc, undo, audit without content), fake-AI end-to-end tests.
5. UI: listening ring, transcript, steps, approval card, result and Undo; sounds; settings (shortcut, which lanes, screenshot lane off by default). UI tests.
6. Real-app check, live checklist, then build and install only on the owner's word.

## Update 2026-11-27: whole tasks in one plan, and the freeze
- Owner: complex requests stopped at the first part, and Teko sometimes froze (killed in Task Manager).
- Freeze: `cancel()` held the RUN lock while dropping the Recorder, whose Drop joined the capture thread; that thread's level callback waits for RUN. Recorder's Drop no longer joins.
- Stopping early: there was no way to make a folder or write files, so the AI returned only `heard` (`plan rejected: Empty` in teko.log). New steps: `folder`, `write_file` (new files only, inside the folder, no programs except .js), `open_folder` (VS Code, Explorer), `serve` (127.0.0.1 only, files of that folder only). MAX_STEPS 20, plan timeout 90 s (files come inside the answer).
- After an `open`, typing and pressing act in the window that opened (wait up to 10 s for it), and the screen rules are checked against that window when the step runs.
- Measured: the calculator request, typed, gives 7 calls in 3.2 s on gemini-flash-lite-latest (`cargo run -p teko --example plan -- "<request>"`).
- Not done: no Undo for made folders and files; one plan per command (no look-and-retry loop).
