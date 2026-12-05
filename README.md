<!-- The GIFs are recorded from the real UI pages: python scripts/readme_media.py -->

<div align="center">

<img src="data/readme/kumo.png" width="112" alt="Kumo, Teko's mascot">

# Teko

**The AI companion for Windows.**<br>
Run your PC by voice, download faster, find any file and fix your writing in any app, from a few shortcuts.

[Website](https://teko-site-theta.vercel.app) · [Download](https://github.com/Yasine8710/teko-releases/releases/latest) · [Features](#features) · [Install](#installation) · [Shortcuts](#keyboard-shortcuts) · [Privacy](#privacy-and-security)

![Windows 11](https://img.shields.io/badge/Windows-11-0078D4?logo=windows11&logoColor=white)
![Version](https://img.shields.io/badge/version-0.26.0-4f6ef7)
![Tauri 2 and Rust](https://img.shields.io/badge/built%20with-Tauri%202%20%2B%20Rust-24c8db?logo=tauri&logoColor=white)
![Languages](https://img.shields.io/badge/UI-EN%20%C2%B7%20FR%20%C2%B7%20AR%20%C2%B7%20ES%20%C2%B7%20DE-8a63d2)
![Status](https://img.shields.io/badge/status-early%20access-f59e0b)

</div>

---

## Overview

Teko lives in your system tray and appears only when you call it. Kumo, a small cloud mascot, flies to where you are working, and each feature opens on its own shortcut, right next to what you are doing.

| | |
|---|---|
| **Works everywhere** | Email, browsers, Word, Slack, VS Code or any other app. No switching windows, no copy and paste. |
| **Your AI, your key** | Google Gemini (free plan), Anthropic, OpenAI, or a local model with Ollama. No Teko account, no Teko servers. |
| **Safe by design** | Risky actions wait for your OK, most commands can be undone, and your history stays on your PC. |
| **Light** | A native Rust app that stays still when idle. |

## Features

1. [Voice command](#1-voice-command): say what you want done.
2. [Brook](#2-brook): faster downloads in parallel parts.
3. [Finder](#3-finder): find any file by describing it.
4. [The Teko menu](#4-the-teko-menu): fix, rewrite, translate or explain any selected text.
5. [More](#more-features): chat, dictation, screen tools, read aloud, memory and more.

### 1. Voice command

<kbd>Ctrl</kbd> + <kbd>Alt</kbd> + <kbd>G</kbd>. Say what you want done. Teko writes your words out as you speak, turns them into clear steps, and ticks each one off as it runs.

<p align="center">
  <img src="data/readme/voice-command.gif" width="720" alt="Voice command: 'Set the volume to thirty and open Spotify' runs two steps; 'Delete the old setup files' waits for an OK first">
</p>

- **Real actions:** open apps and folders, change the volume, press keys, find and move files, create folders and write files.
- **Routines:** after Ask does a job, say "save that as weekly report". Later "do my weekly report" runs it again, and "run it every day at 9" schedules it.
- **Reminders:** "remind me to call Karim at 6" or "when I open VS Code, show my todo". They chime on the PC, reach your phone if it is linked, and are listed in Settings > Voice.
- **You stay in control:** anything risky, like deleting files, waits for one OK (<kbd>Enter</kbd> to go, <kbd>Esc</kbd> to cancel). Most commands can be undone, and <kbd>Esc</kbd> stops a command at any time.
- **Guide mode:** say "show me how to…" and Teko points at the right control on your screen, one step at a time, or clicks the safe ones for you while you watch.

### 2. Brook

<kbd>Ctrl</kbd> + <kbd>Alt</kbd> + <kbd>J</kbd>. Copy a download link, or paste one into Brook, and it downloads the file in parallel parts. That is much faster when a server limits the speed of each connection.

<p align="center">
  <img src="data/readme/brook.gif" width="720" alt="Brook: copying an Ubuntu ISO link in the browser, Brook offers to download it, splits it into 16 parts and Kumo's badge shows the live speed until it is done">
</p>

- **Catches links for you:** copy a link to a file (zip, iso, exe, video…) and Brook offers to download it.
- **1 to 16 parts per download** (8 by default), with an optional speed limit.
- **Pages, tonight, checked:** paste a download page and Brook offers the files on it; Tonight puts a download off until night; a SHA-256 the site publishes is checked when the file is done.
- **Pause and resume** at any time. Kumo's badge shows the live speed and progress.

### 3. Finder

<kbd>Ctrl</kbd> + <kbd>Alt</kbd> + <kbd>F</kbd>. Describe a file the way you remember it. Plain words match file names instantly. A full description goes to the AI, so "invoice from the phone company in March" finds `Orange-facture-mars-2026.pdf`, even in another language.

<p align="center">
  <img src="data/readme/finder.gif" width="720" alt="Finder: typing 'invoice from the phone company in March' finds a French invoice PDF and shows why it matched">
</p>

- **Fast:** searches Desktop, Documents, Downloads, Pictures, Music, Videos and OneDrive in milliseconds.
- **Explains itself:** every result shows why it matched (name, type, date).
- **Looks inside files:** a description also finds Word, Excel, PowerPoint and text files (and PDFs where Windows indexes them) by what they say, with the sentence that matched.
- **One key away:** <kbd>Enter</kbd> opens the file, <kbd>Ctrl</kbd> + <kbd>Enter</kbd> shows it in its folder, <kbd>Ctrl</kbd> + <kbd>C</kbd> copies the path.

### 4. The Teko menu

<kbd>Ctrl</kbd> + <kbd>Alt</kbd> + <kbd>Space</kbd>. Select text in any app and a dial opens right at your text. Turn it with the arrow keys, press <kbd>Enter</kbd>, and see the result before anything changes.

<p align="center">
  <img src="data/readme/menu.gif" width="720" alt="The Teko menu: selecting a sentence in an email opens the dial, Fix is chosen, the fix streams in as a word diff and Tab replaces the text">
</p>

- **Twelve choices:** Fix, Rewrite, Translate, Explain, Summarize, Simplify, Examples, Synonyms, Screenshot, Screen text, Highlight and Ask.
- **Every change shown first:** edits appear as a word-by-word diff. <kbd>Tab</kbd> replaces the text where you typed it, <kbd>Ctrl</kbd> + <kbd>Alt</kbd> + <kbd>C</kbd> copies it, and you can ask a follow-up or continue in chat.
- **Your way:** arrows, number keys or letters. Pick the Dial, Arc or Ring style, edit the built-in prompts and add your own actions.

### More features

| Feature | What it does |
|---|---|
| **Chat** | <kbd>Alt</kbd> + <kbd>Q</kbd> opens a chat from any app, with local history, search, screenshots and a model picker. |
| **Dictation** | Hold <kbd>Ctrl</kbd> + <kbd>Alt</kbd> + <kbd>M</kbd>, speak, and clean text is typed into the app you are in. |
| **Screen tools** | Copy the text of any area (OCR), or highlight something on screen and ask about it (<kbd>Ctrl</kbd> + <kbd>Alt</kbd> + <kbd>P</kbd>). |
| **Read aloud** | <kbd>Ctrl</kbd> + <kbd>Alt</kbd> + <kbd>R</kbd> reads the selection with a read-along card. <kbd>Ctrl</kbd> + <kbd>Alt</kbd> + <kbd>T</kbd> translates it first. |
| **Conversations** | Hand a WhatsApp, Instagram, Messenger or Telegram chat to Teko ("let Teko talk with Sara on WhatsApp"). It asks before taking a new chat, answers as you, and hands back the moment you write or press Stop. Ask "what did I miss?" for a short summary of your unread chats. Set people Teko always or never answers, quiet hours when it answers everyone, and a daily summary on your phone. Off by default (Settings > Conversations). |
| **Phone remote** | With your phone linked (Settings > Conversations), write orders to your Telegram bot: "lock the PC", "send me my CV", "set the volume to 20". Anything risky asks Yes or No there first, and the result comes back. |
| **Focus time** | "Focus for 45 minutes": a calm pill shows the time left, Teko keeps its chat cards until it ends, then tells you who wrote. |
| **Meeting notes** | Say "take notes of this meeting": after your OK, Teko records your microphone and the call's sound (a red pill shows it), then writes a summary, decisions and action items into Chat. |
| **Memory** | Teach Kumo short lines, like your tone or how you sign emails. Only the ones that fit go into a request. |
| **Mascots** | Kumo (default), Pebble, Sprout, Nova and Mochi, each with moods, blinks and gestures. |
| **Themes and languages** | Light, Dark or follow Windows. English, French, Arabic (right to left), Spanish and German. |
| **Auto-update** | New versions arrive in the tray. You choose when to install. |

<p align="center">
  <img src="data/readme/chat.png" width="54%" alt="Teko chat window">
  &nbsp;
  <img src="data/readme/settings.png" width="42%" alt="Teko settings, General tab">
</p>

## Installation

**Requirements:** Windows 11 and an AI key (the setup guide gets you a free Gemini key) or a local Ollama model.

1. Download the installer from the [latest release](https://github.com/Yasine8710/teko-releases/releases/latest) and run it. No admin rights needed.
2. Follow the first-run guide: choose your language and connect your AI in about a minute.
3. Select text anywhere and press <kbd>Ctrl</kbd> + <kbd>Alt</kbd> + <kbd>Space</kbd>.

### AI providers

| Provider | Notes |
|---|---|
| Google Gemini | Default. Has a free plan; the setup guide walks you through getting a key. Needed for voice command and dictation. |
| Anthropic (Claude) | Your own API key. |
| OpenAI | Your own API key. |
| Ollama | Local models on your PC. |

## Keyboard shortcuts

Every shortcut can be changed in **Settings > General**.

| Shortcut | Action |
|---|---|
| <kbd>Ctrl</kbd> + <kbd>Alt</kbd> + <kbd>G</kbd> | Voice command |
| <kbd>Ctrl</kbd> + <kbd>Alt</kbd> + <kbd>J</kbd> | Brook downloads |
| <kbd>Ctrl</kbd> + <kbd>Alt</kbd> + <kbd>F</kbd> | Finder |
| <kbd>Ctrl</kbd> + <kbd>Alt</kbd> + <kbd>Space</kbd> | Teko menu on the selected text (hold to talk) |
| <kbd>Alt</kbd> + <kbd>Q</kbd> | Open or close chat |
| <kbd>Ctrl</kbd> + <kbd>Alt</kbd> + <kbd>M</kbd> | Dictation (hold and speak) |
| <kbd>Ctrl</kbd> + <kbd>Alt</kbd> + <kbd>R</kbd> | Read the selection aloud |
| <kbd>Ctrl</kbd> + <kbd>Alt</kbd> + <kbd>T</kbd> | Translate the selection and read it |
| <kbd>Ctrl</kbd> + <kbd>Alt</kbd> + <kbd>P</kbd> | Highlight on screen and ask |

## Privacy and security

- **No Teko servers.** Teko talks only to the AI provider you choose, with your own key.
- **Keys in Windows Credential Manager,** never in plain files.
- **Local history.** Chats, history and memory stay on your PC. Chat history has a one-click wipe, and memories can be deleted one by one.
- **Screen access only on request.** The screen is read only when you start a screen action, and the image goes only to your provider.
- **Your OK for risky actions.** Voice commands never delete or change files without asking.
- **Chats only on your yes.** Teko writes in a WhatsApp, Instagram, Messenger or Telegram chat only after you hand it over or say yes on its card or by phone. Message text is never logged.
- **Meeting notes only when you start them.** A red pill stays on screen while Teko records; the audio is written down by your AI provider (or whisper on this PC) and never saved as sound.
- **No analytics.** Crash reports are opt-in and never sent without a click.

## Development

<details>
<summary><b>Build from source</b></summary>

Requirements: Windows 11, Rust (stable), Node.js and the WebView2 runtime (built into Windows 11).

```powershell
cd src
npm install
cd app
npx --yes @tauri-apps/cli@2 build --no-bundle   # quick exe, no installer
cd ..
cargo test --workspace
```

Installer builds (`--bundles nsis`) also need the updater signing key; see [AGENTS.md](AGENTS.md). Run the gate before every commit:

```powershell
powershell -File scripts/check.ps1
```

</details>

<details>
<summary><b>Project layout</b></summary>

| Path | Contents |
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
<summary><b>Documentation for contributors</b></summary>

| File | Purpose |
|---|---|
| [AGENTS.md](AGENTS.md) | Start here: current state, layout, build and test commands, known traps. |
| [CLAUDE.md](CLAUDE.md) | Commit and edit rules. |
| [knowledge/spec.md](knowledge/spec.md) | Product spec. |
| [knowledge/plans/](knowledge/plans) | One plan per feature. |
| [tests/live-checklist.md](tests/live-checklist.md) | Checks that need a person on a real PC. |
| [THIRD_PARTY.md](THIRD_PARTY.md) | Third-party licenses (Brook uses the MIT-licensed `prism-engine`). |
| [scripts/readme_media.py](scripts/readme_media.py) | Rebuilds the README GIFs from the UI pages. |

</details>

## License

Copyright © 2026 the Teko authors.

Teko is free software under the [GNU General Public License v3.0 or later](LICENSE). You may use, study, change and share it. If you distribute Teko or a changed version, you must release its source code under the same license.

Contributions are welcome. By opening a pull request, you agree that your contribution is licensed under the same terms.

The license covers the code only. The Teko name, logo and mascots are not licensed: forks must use their own name and branding.

<div align="center">
<sub><a href="https://teko-site-theta.vercel.app">teko-site-theta.vercel.app</a></sub>
</div>
