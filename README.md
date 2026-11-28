# Teko

Windows AI companion. Pebble, a small character on your desktop, helps in any app.

- Select text, press `Ctrl+Alt+Space`: fix, rewrite, translate, explain or ask.
- Voice command (`Ctrl+Alt+G`): speak to open apps, change volume, press keys, find files, or ask "show me how" and Teko points at the controls step by step, or clicks the safe ones for you while you watch (Guide).
- Chat (`Alt+Q`), dictation (`Ctrl+Alt+M`), read aloud, screen tools (area OCR, ask about a region, highlight and ask), Finder (`Ctrl+Alt+F`), Brook split downloads (`Ctrl+Alt+J`, engine: Prism `prism-engine`, MIT, see [THIRD_PARTY.md](THIRD_PARTY.md)), memory, custom actions, Light/Dark themes, 5 UI languages (EN, FR, AR, ES, DE).
- Bring your own AI key (Gemini, Anthropic, OpenAI) or run Ollama. No Teko backend.

Status: v0.13.0, in active development on branch `v1` (pushed to `main`). Open work: live sign-off (#24) under epic #28.

## Docs
| File | For |
|---|---|
| [AGENTS.md](AGENTS.md) | Start here if you work on the code: state, layout, build and test commands, traps. |
| [CLAUDE.md](CLAUDE.md) | Commit and edit rules. |
| [knowledge/spec.md](knowledge/spec.md) | Product spec. |
| [knowledge/plans/](knowledge/plans) | One plan per feature. |
| [tests/live-checklist.md](tests/live-checklist.md) | What needs a human on a real PC. |

## Build
    cd src
    npm install
    cd app && npx --yes @tauri-apps/cli@2 build --bundles nsis   # installer in src/target/release/bundle/nsis
    cd .. && cargo test --workspace

Gate before every commit: `powershell -File scripts/check.ps1`.
