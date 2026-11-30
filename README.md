<!-- TODO(owner): replace https://teko-website.example with the real website URL once it is live. -->

<p align="center">
  <img src="data/readme/kumo.png" width="120" alt="Kumo, Teko's cloud mascot">
</p>

<h1 align="center">Teko</h1>

<p align="center">
  <b>Your Windows AI companion.</b><br>
  Select text in any app, press one shortcut, and a friendly little mascot fixes, rewrites, translates or explains it, right where you type.
</p>

<p align="center">
  <a href="https://teko-website.example"><b>Website</b></a> ·
  <a href="https://teko-website.example/download"><b>Download</b></a> ·
  <a href="#features">Features</a> ·
  <a href="#shortcuts">Shortcuts</a> ·
  <a href="#privacy">Privacy</a> ·
  <a href="#build-from-source">Build</a>
</p>

<p align="center">
  <img alt="Windows 11" src="https://img.shields.io/badge/Windows-11-0078D4?logo=windows11&logoColor=white">
  <img alt="Version" src="https://img.shields.io/badge/version-0.19.1-4f6ef7">
  <img alt="Built with Tauri 2 and Rust" src="https://img.shields.io/badge/built%20with-Tauri%202%20%2B%20Rust-24c8db?logo=tauri&logoColor=white">
  <img alt="Languages" src="https://img.shields.io/badge/UI-EN%20%C2%B7%20FR%20%C2%B7%20AR%20%C2%B7%20ES%20%C2%B7%20DE-8a63d2">
  <img alt="Status" src="https://img.shields.io/badge/status-early%20access-f59e0b">
</p>

<p align="center">
  <img src="data/readme/banner.png" width="820" alt="Teko's mascots: Sprout, Pebble, Nova and Mochi">
</p>

---

## Fix it right where you type

Select a sentence, press `Ctrl+Alt+Space`, and Teko corrects it in place. You see every change as a word-by-word diff before anything is replaced. Press `Tab` to accept, or keep going: rewrite, translate, explain, or ask a follow-up.

<p align="center">
  <img src="data/readme/fix.gif" width="720" alt="Selecting a sloppy message and fixing it with Ctrl+Alt+Space">
</p>

No copy and paste into a chat tab. No switching windows. Teko works in your email, your browser, Word, Slack, VS Code, or any other app with text in it.

## Features

### Say it. Teko does it.

Press `Ctrl+Alt+G` and talk. "Set the volume to thirty and open Spotify." Teko turns what you say into steps, shows them, and runs them. Anything risky, like deleting files, waits for your OK, and most actions can be undone.

<p align="center">
  <img src="data/readme/voice-command.gif" width="720" alt="Voice command setting the volume and opening Spotify, then asking before deleting files">
</p>

Ask **"show me how"** and Teko becomes a guide: it points at the controls on your screen one step at a time, or clicks the safe ones for you while you watch.

### Talk, Teko types · Find any file

<table>
  <tr>
    <td width="50%" valign="top">
      <img src="data/readme/dictation.gif" alt="Hold Ctrl+Alt+M, speak, and the words appear in any app"><br>
      <b>Dictation</b> (<code>Ctrl+Alt+M</code>). Hold, speak, and clean text appears in whatever app you are in.
    </td>
    <td width="50%" valign="top">
      <img src="data/readme/find.gif" alt="Finder locating an invoice PDF from a vague description in milliseconds"><br>
      <b>Finder</b> (<code>Ctrl+Alt+F</code>). Describe a file the way you remember it, "the invoice from March", and open it in milliseconds.
    </td>
  </tr>
</table>

### And much more

| | |
|---|---|
| 💬 **Chat from any app** | `Alt+Q` opens a chat with local history, search, screenshots and a model picker. "Continue in chat" carries over any answer. |
| 🖼️ **Ask your screen** | Grab any area to copy its text (OCR), or highlight something on screen and ask about it (`Ctrl+Alt+P`). |
| 🔊 **Read aloud & translate** | `Ctrl+Alt+R` reads the selection. `Ctrl+Alt+T` translates it into your language, then reads it. |
| ⚡ **Actions you can shape** | Fix, rewrite, tone, summarize, simplify, examples and more, in a ring, arc or dial menu. Edit the built-in prompts or add your own. |
| 🧠 **Memory** | Teach Kumo short lines, like your tone, your name or how you sign emails. Only the ones that fit go into a request. Stored on your PC. |
| ⬇️ **Brook downloads** | `Ctrl+Alt+J` splits a download into many parallel streams, with pause and resume. |
| ☁️ **Five mascots** | Kumo (default), Pebble, Sprout, Nova and Mochi. Each one has moods, blinks and gestures, and flies to your cursor when you call it. |
| 🎨 **Made to fit in** | Light, Dark, or follow Windows. Five interface languages, with right-to-left Arabic. |
| 🔄 **Stays current** | Built-in auto-update. You choose when to install. |

## Screenshots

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
| `Ctrl+Alt+Space` | Ask or edit the selected text. Hold to talk instead of type. |
| `Ctrl+Alt+G` | Voice command: say what you want done. |
| `Alt+Q` | Open or close chat. |
| `Ctrl+Alt+M` | Dictation: hold and speak to type anywhere. |
| `Ctrl+Alt+F` | Finder. |
| `Ctrl+Alt+R` | Read the selection aloud. |
| `Ctrl+Alt+T` | Translate the selection and read it. |
| `Ctrl+Alt+P` | Highlight something on screen and ask about it. |
| `Ctrl+Alt+J` | Brook downloads. |

## Privacy

- **No Teko servers.** Teko talks only to the AI provider you choose, with your own key. Nothing goes through us.
- **Your keys stay safe.** API keys are stored in Windows Credential Manager, never in plain files.
- **Your history stays on your PC.** Chats, history and memory are stored locally. Chat history has a one-click wipe, and memories delete one by one.
- **Screenshots only on request.** The screen is read only when you trigger a screen action, and the image goes only to your provider.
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
