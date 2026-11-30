<!-- TODO(owner): replace https://teko-website.example with the real website URL once it is live. -->
<!-- The GIFs are recorded from the real UI pages: python scripts/readme_media.py -->

<p align="center">
  <img src="data/readme/kumo.png" width="120" alt="Kumo, Teko's cloud mascot">
</p>

<h1 align="center">Teko</h1>

<p align="center">
  <b>Your Windows AI companion.</b><br>
  Fix your writing in any app, run your PC by voice, find any file and download faster, all from a few shortcuts.
</p>

<p align="center">
  <a href="https://teko-website.example"><b>Website</b></a> ·
  <a href="https://teko-website.example/download"><b>Download</b></a> ·
  <a href="#the-teko-menu">Menu</a> ·
  <a href="#voice-command">Voice command</a> ·
  <a href="#finder">Finder</a> ·
  <a href="#brook">Brook</a> ·
  <a href="#shortcuts">Shortcuts</a> ·
  <a href="#privacy">Privacy</a>
</p>

<p align="center">
  <img alt="Windows 11" src="https://img.shields.io/badge/Windows-11-0078D4?logo=windows11&logoColor=white">
  <img alt="Version" src="https://img.shields.io/badge/version-0.19.1-4f6ef7">
  <img alt="Built with Tauri 2 and Rust" src="https://img.shields.io/badge/built%20with-Tauri%202%20%2B%20Rust-24c8db?logo=tauri&logoColor=white">
  <img alt="Languages" src="https://img.shields.io/badge/UI-EN%20%C2%B7%20FR%20%C2%B7%20AR%20%C2%B7%20ES%20%C2%B7%20DE-8a63d2">
  <img alt="Status" src="https://img.shields.io/badge/status-early%20access-f59e0b">
</p>

---

## The Teko menu

Select text in any app and press **`Ctrl+Alt+Space`**. A menu blooms right at your text, and Kumo, Teko's little cloud, flies over to help.

<p align="center">
  <img src="data/readme/menu.gif" width="800" alt="Selecting a sentence in an email, pressing Ctrl+Alt+Space, the ring menu opens, Fix is chosen, the fix streams in as a word diff and Tab replaces the text">
</p>

- **Twelve choices in one place:** Fix, Rewrite, Translate, Explain, Summarize, Simplify, Examples, Synonyms, Screenshot, Screen text, Highlight and Ask.
- **Built for the keyboard:** arrows and `Enter`, a number key, or the letter on each chip. `Esc` closes it.
- **Ring, Arc or Dial:** pick the menu style you like in Settings.
- **See every change first.** Edits show up as a word-by-word diff. `Tab` replaces the text where you typed it, `Ctrl+Alt+C` copies it, and you can ask a follow-up or carry on in chat.
- **Your own actions.** Edit the built-in prompts or add new ones, and they appear in the menu.

No copy and paste into a chat tab. It works in email, browsers, Word, Slack, VS Code and any other app with text.

## Voice command

Press **`Ctrl+Alt+G`** and say what you want done. Your words appear as you speak. Teko turns them into clear steps, runs them, and ticks each one off.

<p align="center">
  <img src="data/readme/voice-command.gif" width="540" alt="Voice command: 'Set the volume to thirty and open Spotify' runs two steps; 'Delete the old setup files' asks for an OK first">
</p>

- **Does real things:** open apps and folders, change the volume, press keys, find and move files, make folders and write files.
- **Asks before anything risky.** Deleting files and similar steps wait for one OK (`Enter` to go, `Esc` to cancel), and most commands can be undone.
- **Show me how.** Say "show me how to…" and Teko becomes a guide. It points at the right control on your screen one step at a time, or clicks the safe ones for you while you watch.
- **Stops when you say so.** `Esc` stops any command right away.

## Finder

Press **`Ctrl+Alt+F`** and describe a file the way you remember it. Plain words match file names instantly. A full description goes to the AI, so "invoice from the phone company in March" finds `Orange-facture-mars-2026.pdf`, even in another language.

<p align="center">
  <img src="data/readme/finder.gif" width="720" alt="Finder: typing 'invoice from the phone company in March' finds a French invoice PDF, with the reason it matched and actions to open it">
</p>

- **Fast:** searches your Desktop, Documents, Downloads, Pictures, Music, Videos and OneDrive in milliseconds.
- **Explains itself:** every result shows why it matched (name, type, date).
- **One key away:** `Enter` opens the file, `Ctrl+Enter` shows it in its folder, `Ctrl+C` copies the path.

## Brook

Press **`Ctrl+Alt+J`**, paste a link, and Brook downloads it in parallel parts. That is much faster when a server limits the speed of each connection.

<p align="center">
  <img src="data/readme/brook.gif" width="380" alt="Brook: pasting an Ubuntu ISO link, the download splits into parts and Kumo's badge shows the live speed until it is done">
</p>

- **1 to 16 parts per download** (8 by default), with an optional speed limit.
- **Pause and resume** at any time. Kumo's badge shows the live speed and progress.
- **Catches links for you:** copy a link to a file (zip, iso, exe, video…) and Brook offers to download it.

## And everything else

| | |
|---|---|
| **Chat from any app** | `Alt+Q` opens a chat with local history, search, screenshots and a model picker. "Continue in chat" carries over any answer. |
| **Dictation** | Hold `Ctrl+Alt+M`, speak, and clean text is typed into whatever app you are in. |
| **Ask your screen** | Grab any area to copy its text (OCR), or highlight something on screen and ask about it (`Ctrl+Alt+P`). |
| **Read aloud and translate** | `Ctrl+Alt+R` reads the selection, and a read-along card follows each word as it is spoken. `Ctrl+Alt+T` translates it into your language, then reads it. |
| **Memory** | Teach Kumo short lines, like your tone, your name or how you sign emails. Only the ones that fit go into a request. |
| **Five mascots** | Kumo (default), Pebble, Sprout, Nova and Mochi. Each one has moods, blinks and gestures. |
| **Made to fit in** | Light, Dark, or follow Windows. Five interface languages, with right-to-left Arabic. |
| **Stays current** | Built-in auto-update. You choose when to install. |

<p align="center">
  <img src="data/readme/chat.png" width="54%" alt="Teko chat window with a conversation">
  &nbsp;
  <img src="data/readme/settings.png" width="42%" alt="Teko settings, General tab with theme and shortcuts">
</p>

## Get started

1. **Download** the installer from the [website](https://teko-website.example/download) and run it. No admin rights needed.
2. **Connect an AI.** The first-run guide walks you through a free Google Gemini key in about a minute. You can also use Anthropic (Claude), OpenAI, or a local model with [Ollama](https://ollama.com).
3. **Select text anywhere and press `Ctrl+Alt+Space`.** That's it.

Teko lives in your system tray, stays still when idle, and only reacts when you call it.

## Shortcuts

All shortcuts can be changed in **Settings > General**.

| Shortcut | What it does |
|---|---|
| `Ctrl+Alt+Space` | Open the Teko menu on the selected text. Hold to talk instead. |
| `Ctrl+Alt+G` | Voice command: say what you want done. |
| `Ctrl+Alt+F` | Finder. |
| `Ctrl+Alt+J` | Brook downloads. |
| `Alt+Q` | Open or close chat. |
| `Ctrl+Alt+M` | Dictation: hold and speak to type anywhere. |
| `Ctrl+Alt+R` | Read the selection aloud. |
| `Ctrl+Alt+T` | Translate the selection and read it. |
| `Ctrl+Alt+P` | Highlight something on screen and ask about it. |

## Privacy

- **No Teko servers.** Teko talks only to the AI provider you choose, with your own key.
- **Your keys stay safe.** API keys are stored in Windows Credential Manager, never in plain files.
- **Your history stays on your PC.** Chats, history and memory are stored locally. Chat history has a one-click wipe, and memories can be deleted one by one.
- **Screenshots only on request.** The screen is read only when you start a screen action, and the image goes only to your provider.
- **Risky actions need your OK.** Voice commands never delete or change files without asking.
- **No analytics.** Crash reports are opt-in and never sent without a click.

## Build from source

Requirements: Windows 11, Rust (stable), Node.js, and the WebView2 runtime (built into Windows 11).

```powershell
cd src
npm install
cd app
npx --yes @tauri-apps/cli@2 build --no-bundle   # quick exe, no installer
cd ..
cargo test --workspace
```

Installer builds (`--bundles nsis`) also need the updater signing key; see [AGENTS.md](AGENTS.md). Run the full gate before every commit:

```powershell
powershell -File scripts/check.ps1
```

<details>
<summary><b>Project layout</b></summary>

| Path | What |
|---|---|
| `src/crates/teko-core` | Pure logic: settings, actions, command plans, guide, memory, dictation. |
| `src/crates/teko-ai` | AI providers (Gemini, Anthropic, OpenAI, Ollama), streaming, function calling, voices. |
| `src/crates/teko-win` | Windows layer: audio, UI Automation, input, clipboard, screen capture, OCR. |
| `src/crates/teko-pebble` | The native mascot window: animation, moods and life. |
| `src/app` | The Tauri 2 app, one file per feature. |
| `src/ui` | Plain HTML/CSS/JS windows and the five translations. |
| `tests/ui` | Playwright tests, one file per window. |
| `knowledge/` | Product spec, feature plans and brand. |

</details>

<details>
<summary><b>Docs for contributors</b></summary>

| File | For |
|---|---|
| [AGENTS.md](AGENTS.md) | Start here: current state, layout, build and test commands, known traps. |
| [CLAUDE.md](CLAUDE.md) | Commit and edit rules. |
| [knowledge/spec.md](knowledge/spec.md) | Product spec. |
| [knowledge/plans/](knowledge/plans) | One plan per feature. |
| [tests/live-checklist.md](tests/live-checklist.md) | Checks that need a human on a real PC. |
| [THIRD_PARTY.md](THIRD_PARTY.md) | Third-party licenses (Brook uses the MIT-licensed `prism-engine`). |

</details>

---

<p align="center">
  Made with care for Windows. © 2026 Teko. All rights reserved.<br>
  <a href="https://teko-website.example">teko-website.example</a>
</p>
