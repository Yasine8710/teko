# Teko

Windows AI companion. Select text, press `Ctrl+Shift+Space`, and Pebble fixes, rewrites, translates or explains it. Also chat, voice, screen tools, Find and computer control.

Status: M0 (tray app + Pebble docking). Spec: [knowledge/spec.md](knowledge/spec.md).

## Build
    cd src
    npm install
    npx tauri build      # installer in src/target/release/bundle
    cargo test --workspace

Gate before every commit: `powershell -File scripts/check.ps1`.
