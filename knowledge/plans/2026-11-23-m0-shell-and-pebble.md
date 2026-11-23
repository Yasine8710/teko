# Teko M0: shell, brand masters, Pebble docking. Implementation plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** A Teko tray app that starts once, shows Pebble (the Pearl Night mascot) docked in a chosen screen corner, and remembers the corner and visibility across restarts.

**Architecture:** The Rust workspace lives in `src/`. `teko-core` holds pure logic (settings, dock geometry) and is fully unit-tested. `teko-pebble` rasterises the brand SVG with resvg and shows it in a small, topmost, never-activating layered Win32 window. It is repainted only on change, so it uses no CPU when idle. The Tauri 2 app in `src/app` owns the tray, the single-instance guard and the wiring. In M0 it has no webview window.

**Tech Stack:** Rust 1.99, Tauri 2 (+ tauri-plugin-single-instance), windows 0.61, resvg 0.45, serde/serde_json, Node 22 (only for `@tauri-apps/cli`), Inkscape 1.4 (brand PNG export).

**Spec:** `knowledge/spec.md`. Deviation: Pebble uses a Pebble-sized `UpdateLayeredWindow` window instead of DirectComposition, because the Orbit band bug came from a full-screen layered window. This is recorded in spec section 4 by Task 9.

**Rules for the implementer:**
- Commit messages: one line, past tense, `<Action>: <What changed> (<Metrics>). <Key details>.` No co-author trailer.
- Run every cargo command from `C:\Users\yessi\projects\teko\src`.
- Never send keystrokes or mouse input to the owner's desktop. M0 needs none.
- If a `windows` crate signature differs from the code below, follow the compiler and keep the behaviour.

---

## File map

| File | Responsibility |
|---|---|
| `README.md`, `CLAUDE.md`, `.gitignore` | Repo entry, agent rules |
| `scripts/check.ps1` | Local gate: fmt, clippy, tests |
| `src/Cargo.toml` | Workspace |
| `src/crates/teko-core/src/lib.rs` | Module exports |
| `src/crates/teko-core/src/settings.rs` | `Settings`, `Corner`, load/save |
| `src/crates/teko-core/src/dock.rs` | `Rect`, `dock_origin` |
| `data/brand/pebble.svg` | Pebble master (idle mood) |
| `scripts/export_brand.py` | SVG to 1024 PNG (Inkscape), then the Tauri icon set |
| `src/crates/teko-pebble/src/render.rs` | SVG to premultiplied BGRA |
| `src/crates/teko-pebble/src/window.rs` | Layered Win32 window |
| `src/crates/teko-pebble/src/lib.rs` | Exports |
| `src/package.json` | Tauri CLI |
| `src/ui/index.html` | Placeholder frontend (Tauri requires one) |
| `src/app/Cargo.toml`, `build.rs`, `tauri.conf.json`, `capabilities/default.json`, `src/main.rs` | Tauri app: tray, single instance, wiring |
| `tests/live-checklist.md` | M0 rows for the owner |

---

### Task 1: Repo skeleton and local gate

**Files:**
- Create: `README.md`, `CLAUDE.md`, `.gitignore` (overwrite), `scripts/check.ps1`, `src/Cargo.toml`, `src/crates/teko-core/Cargo.toml`, `src/crates/teko-core/src/lib.rs`
- Create empty dirs with `.gitkeep`: `data/`, `tests/`, `results/`, `METADATA/`

- [ ] **Step 1: Write files**

`.gitignore`:
```
.superpowers/
src/target/
src/node_modules/
results/*.png
```

`README.md`:
```markdown
# Teko

Windows AI companion. Select text, press `Ctrl+Shift+Space`, and Pebble fixes, rewrites, translates or explains it. Also chat, voice, screen tools, Find and computer control.

Status: M0 (tray app + Pebble docking). Spec: [knowledge/spec.md](knowledge/spec.md).

## Build
    cd src
    npm install
    npx tauri build      # installer in src/target/release/bundle
    cargo test --workspace

Gate before every commit: `powershell -File scripts/check.ps1`.
```

`CLAUDE.md`:
```markdown
# Teko agent rules
- Spec: knowledge/spec.md. Plans: knowledge/plans/. Read the relevant section, not the whole file.
- Cargo commands run in src/. Gate: scripts/check.ps1 must pass before each commit.
- Commits: one line, past tense, `<Action>: <What> (<Metrics>). <Details>.` No co-author trailer.
- Never send input to the owner's live desktop. UI tests use a dedicated test window.
- Edit Rust/JS with the Edit tool or Python, never PowerShell Set-Content (BOM, UTF-8 damage).
- Orbit lessons (spec section 4) are hard requirements.
```

`scripts/check.ps1`:
```powershell
$ErrorActionPreference = 'Stop'
Push-Location (Join-Path $PSScriptRoot '..\src')
try {
  cargo fmt --all -- --check;              if ($LASTEXITCODE) { throw 'fmt' }
  cargo clippy --workspace --all-targets -- -D warnings; if ($LASTEXITCODE) { throw 'clippy' }
  cargo test --workspace;                  if ($LASTEXITCODE) { throw 'test' }
  Write-Host 'CHECK OK'
} finally { Pop-Location }
```

`src/Cargo.toml`:
```toml
[workspace]
resolver = "2"
members = ["crates/teko-core"]

[workspace.package]
version = "0.1.0"
edition = "2021"
license = "UNLICENSED"

[workspace.dependencies]
serde = { version = "1", features = ["derive"] }
serde_json = "1"
```

`src/crates/teko-core/Cargo.toml`:
```toml
[package]
name = "teko-core"
version.workspace = true
edition.workspace = true

[dependencies]
serde.workspace = true
serde_json.workspace = true
```

`src/crates/teko-core/src/lib.rs`:
```rust
//! Pure Teko logic: no Windows API, fully unit-tested.
```

- [ ] **Step 2: Run the gate**

Run: `powershell -File scripts/check.ps1`
Expected: ends with `CHECK OK` (0 tests).

- [ ] **Step 3: Commit**
```bash
git add -A && git commit -m "Added: repo skeleton and check gate (1 crate). Workspace in src/, check.ps1 runs fmt, clippy, tests."
```

---

### Task 2: Dock geometry (TDD)

**Files:**
- Create: `src/crates/teko-core/src/dock.rs`
- Modify: `src/crates/teko-core/src/lib.rs`

- [ ] **Step 1: Write the failing tests** in `dock.rs`

```rust
//! Where Pebble rests: a corner of the monitor work area (taskbar excluded).

use crate::settings::Corner;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

#[cfg(test)]
mod tests {
    use super::*;
    // 1920x1040 work area: 1080p screen with a 40 px bottom taskbar.
    const WORK: Rect = Rect { left: 0, top: 0, right: 1920, bottom: 1040 };

    #[test]
    fn bottom_right_sits_inside_margin() {
        assert_eq!(dock_origin(WORK, Corner::BottomRight, 90, 24), (1806, 926));
    }
    #[test]
    fn top_left_is_margin() {
        assert_eq!(dock_origin(WORK, Corner::TopLeft, 90, 24), (24, 24));
    }
    #[test]
    fn top_right_and_bottom_left() {
        assert_eq!(dock_origin(WORK, Corner::TopRight, 90, 24), (1806, 24));
        assert_eq!(dock_origin(WORK, Corner::BottomLeft, 90, 24), (24, 926));
    }
    #[test]
    fn respects_offset_work_area() {
        // Secondary monitor left of primary, taskbar on top (40 px).
        let w = Rect { left: -1280, top: 40, right: 0, bottom: 1024 };
        assert_eq!(dock_origin(w, Corner::TopLeft, 90, 24), (-1256, 64));
        assert_eq!(dock_origin(w, Corner::BottomRight, 90, 24), (-114, 910));
    }
    #[test]
    fn never_leaves_tiny_work_area() {
        let w = Rect { left: 0, top: 0, right: 100, bottom: 100 };
        let (x, y) = dock_origin(w, Corner::BottomRight, 90, 24);
        assert!(x >= 0 && y >= 0 && x + 90 <= 100 && y + 90 <= 100);
    }
}
```

Add to `lib.rs`:
```rust
pub mod dock;
pub mod settings;
```

Create a minimal `src/crates/teko-core/src/settings.rs` so `Corner` exists (Task 3 completes it):
```rust
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Corner {
    TopLeft,
    TopRight,
    BottomLeft,
    #[default]
    BottomRight,
}
```

- [ ] **Step 2: Run the tests and verify they fail**

Run: `cargo test -p teko-core dock`
Expected: compile error `cannot find function dock_origin`.

- [ ] **Step 3: Implement** (above the tests module in `dock.rs`)

```rust
/// Top-left pixel for a `size`x`size` Pebble in `corner`, `margin` px from the edges.
/// Clamped so Pebble never leaves the work area, even when it is smaller than size + 2*margin.
pub fn dock_origin(work: Rect, corner: Corner, size: i32, margin: i32) -> (i32, i32) {
    let min_x = work.left + margin;
    let min_y = work.top + margin;
    let max_x = (work.right - margin - size).max(work.left);
    let max_y = (work.bottom - margin - size).max(work.top);
    let (x, y) = match corner {
        Corner::TopLeft => (min_x, min_y),
        Corner::TopRight => (max_x, min_y),
        Corner::BottomLeft => (min_x, max_y),
        Corner::BottomRight => (max_x, max_y),
    };
    (x.min(max_x).max(work.left), y.min(max_y).max(work.top))
}
```

- [ ] **Step 4: Run the tests and verify they pass**

Run: `cargo test -p teko-core dock`
Expected: 5 passed.

- [ ] **Step 5: Commit**
```bash
git add -A && git commit -m "Added: dock_origin corner geometry (5 tests). Clamped to work area, handles offset monitors."
```

---

### Task 3: Settings load/save (TDD)

**Files:**
- Modify: `src/crates/teko-core/src/settings.rs`
- Modify: `src/crates/teko-core/Cargo.toml` (dev-dependency `tempfile`)

- [ ] **Step 1: Add the dev-dependency**

Run: `cargo add -p teko-core --dev tempfile`

- [ ] **Step 2: Write the failing tests** (append to `settings.rs`)

```rust
#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn missing_file_gives_defaults() {
        let d = tempfile::tempdir().unwrap();
        let s = load(&d.path().join("settings.json"));
        assert_eq!(s, Settings::default());
        assert_eq!(s.dock, Corner::BottomRight);
        assert!(s.show_pebble);
    }

    #[test]
    fn save_then_load_round_trips() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("sub").join("settings.json");
        let s = Settings { dock: Corner::TopLeft, show_pebble: false };
        save(&p, &s).unwrap();
        assert_eq!(load(&p), s);
    }

    #[test]
    fn corrupt_file_is_backed_up_and_defaults_used() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("settings.json");
        fs::write(&p, "{ not json").unwrap();
        assert_eq!(load(&p), Settings::default());
        assert_eq!(fs::read_to_string(p.with_extension("json.bak")).unwrap(), "{ not json");
    }

    #[test]
    fn unknown_and_missing_fields_tolerated() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("settings.json");
        fs::write(&p, r#"{"dock":"top_right","future_field":1}"#).unwrap();
        let s = load(&p);
        assert_eq!(s.dock, Corner::TopRight);
        assert!(s.show_pebble);
    }

    #[test]
    fn save_leaves_no_temp_file() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("settings.json");
        save(&p, &Settings::default()).unwrap();
        assert!(!p.with_extension("json.tmp").exists());
    }
}
```

- [ ] **Step 3: Run the tests and verify they fail**

Run: `cargo test -p teko-core settings`
Expected: compile errors `cannot find type Settings`, `cannot find function load`.

- [ ] **Step 4: Implement** (below `Corner` in `settings.rs`)

```rust
use std::io;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub dock: Corner,
    pub show_pebble: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self { dock: Corner::BottomRight, show_pebble: true }
    }
}

/// `%APPDATA%\Teko\settings.json`.
pub fn default_path() -> PathBuf {
    let base = std::env::var_os("APPDATA").map(PathBuf::from).unwrap_or_else(|| ".".into());
    base.join("Teko").join("settings.json")
}

/// Never fails: a missing file gives defaults; a corrupt file is kept as `.json.bak` and defaults are used.
pub fn load(path: &Path) -> Settings {
    let Ok(text) = std::fs::read_to_string(path) else { return Settings::default() };
    match serde_json::from_str(&text) {
        Ok(s) => s,
        Err(_) => {
            let _ = std::fs::write(path.with_extension("json.bak"), &text);
            Settings::default()
        }
    }
}

/// Atomic: writes a temp file, then renames it, so a crash never leaves a half-written file.
pub fn save(path: &Path, s: &Settings) -> io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, serde_json::to_vec_pretty(s)?)?;
    std::fs::rename(&tmp, path)
}
```

- [ ] **Step 5: Run the tests and verify they pass**

Run: `cargo test -p teko-core`
Expected: 10 passed (5 dock + 5 settings).

- [ ] **Step 6: Gate and commit**

Run: `powershell -File scripts/check.ps1` (expect `CHECK OK`).
```bash
git add -A && git commit -m "Added: settings load/save (5 tests, 10 total). Atomic write, corrupt file kept as .bak, unknown fields tolerated."
```

---

### Task 4: Pebble master SVG and icon set

**Files:**
- Create: `data/brand/pebble.svg`, `scripts/export_brand.py`
- Generated (committed): `src/app/icons/*` (by `tauri icon`)

- [ ] **Step 1: Write `data/brand/pebble.svg`.** This is the mockup B shape with the pearl gradient, a soft top-left highlight and idle eyes looking right. The 100x100 viewBox has no filters, so resvg and Inkscape render it identically.

```xml
<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 100" width="100" height="100">
  <defs>
    <linearGradient id="pearl" x1="0" y1="0" x2="1" y2="1">
      <stop offset="0" stop-color="#ffd6f5"/>
      <stop offset=".35" stop-color="#b9c6ff"/>
      <stop offset=".65" stop-color="#9ff0e4"/>
      <stop offset="1" stop-color="#fff3b8"/>
    </linearGradient>
    <radialGradient id="shade" cx=".35" cy=".28" r=".85">
      <stop offset="0" stop-color="#ffffff" stop-opacity=".85"/>
      <stop offset=".35" stop-color="#ffffff" stop-opacity="0"/>
      <stop offset="1" stop-color="#1b2540" stop-opacity=".45"/>
    </radialGradient>
  </defs>
  <g id="body">
    <path d="M14 58 C10 30 40 8 70 14 C94 20 98 56 86 76 C74 94 34 96 20 84 C14 78 15 68 14 58Z" fill="url(#pearl)"/>
    <path d="M14 58 C10 30 40 8 70 14 C94 20 98 56 86 76 C74 94 34 96 20 84 C14 78 15 68 14 58Z" fill="url(#shade)"/>
  </g>
  <g id="eyes" fill="#0b1b2c">
    <rect x="47" y="40" width="6" height="12" rx="3"/>
    <rect x="71" y="40" width="6" height="12" rx="3"/>
  </g>
</svg>
```

- [ ] **Step 2: Write `scripts/export_brand.py`**

```python
"""Export brand masters: pebble.svg -> 1024 px PNG on a Pearl Night tile, then Tauri's icon set."""
import subprocess, sys
from pathlib import Path
from PIL import Image

ROOT = Path(__file__).resolve().parent.parent
INKSCAPE = r"C:\Program Files\Inkscape\bin\inkscape.exe"
SVG = ROOT / "data" / "brand" / "pebble.svg"
OUT = ROOT / "results" / "brand"
TILE = (5, 6, 8, 255)  # #050608

def main() -> None:
    OUT.mkdir(parents=True, exist_ok=True)
    raw = OUT / "pebble-1024.png"
    subprocess.run([INKSCAPE, str(SVG), "--export-type=png", f"--export-filename={raw}",
                    "--export-width=1024", "--export-height=1024"], check=True)
    pebble = Image.open(raw).convert("RGBA")
    # 1024 tile, Pebble at 80% so the 16 px tray icon stays legible.
    tile = Image.new("RGBA", (1024, 1024), TILE)
    inner = pebble.resize((820, 820), Image.LANCZOS)
    tile.alpha_composite(inner, (102, 102))
    icon = OUT / "app-icon-1024.png"
    tile.save(icon)
    subprocess.run(["npx", "tauri", "icon", str(icon), "-o", str(ROOT / "src" / "app" / "icons")],
                   check=True, cwd=ROOT / "src", shell=True)
    for s in (16, 24, 32):  # preview the sizes to hand-check
        tile.resize((s, s), Image.LANCZOS).resize((s * 8, s * 8), Image.NEAREST).save(OUT / f"check-{s}px-x8.png")
    print("brand export OK:", icon)

if __name__ == "__main__":
    sys.exit(main())
```

- [ ] **Step 3: Install the Tauri CLI and write `src/package.json`**

```json
{
  "name": "teko",
  "private": true,
  "scripts": { "tauri": "tauri" },
  "devDependencies": { "@tauri-apps/cli": "^2" }
}
```
Run (in `src`): `npm install`
Expected: `node_modules/.bin/tauri` exists; `npx tauri --version` prints `tauri-cli 2.x`.

- [ ] **Step 4: Run the export**

Run (repo root): `python scripts/export_brand.py`
Expected: `brand export OK`, `src/app/icons/icon.ico` exists, and `results/brand/check-16px-x8.png` exists.

- [ ] **Step 5: Hand-check 16 px.** Open `results/brand/check-16px-x8.png`. The stone silhouette must be recognisable. If it reads as a blob with no eyes at 16 px, that is accepted for M0 (the eyes are 1 px). Note the result in the commit message.

- [ ] **Step 6: Commit** (the icons are committed; `results/` PNGs are ignored)
```bash
git add -A && git commit -m "Added: Pebble master SVG and Tauri icon set (16-1024 px). Export via scripts/export_brand.py, Pearl Night tile."
```

---

### Task 5: Pebble rasteriser (TDD)

**Files:**
- Create: `src/crates/teko-pebble/Cargo.toml`, `src/crates/teko-pebble/src/lib.rs`, `src/crates/teko-pebble/src/render.rs`
- Modify: `src/Cargo.toml` (members)

- [ ] **Step 1: Create the crate**

`src/crates/teko-pebble/Cargo.toml`:
```toml
[package]
name = "teko-pebble"
version.workspace = true
edition.workspace = true

[dependencies]
resvg = "0.45"
```
Add `"crates/teko-pebble"` to `members` in `src/Cargo.toml`.

`src/crates/teko-pebble/src/lib.rs`:
```rust
//! Pebble, the Teko mascot: rasterising and its native window.
pub mod render;
#[cfg(windows)]
pub mod window;

/// The master SVG, compiled in so the exe has no loose asset files.
pub const PEBBLE_SVG: &[u8] = include_bytes!("../../../../data/brand/pebble.svg");
```

Create an empty `src/crates/teko-pebble/src/window.rs` (Task 6 fills it): `//! Layered Win32 window.`

- [ ] **Step 2: Write the failing tests** in `render.rs`

```rust
//! SVG to premultiplied BGRA, the pixel format UpdateLayeredWindow needs.

#[cfg(test)]
mod tests {
    use super::*;
    use crate::PEBBLE_SVG;

    fn px(buf: &[u8], size: u32, x: u32, y: u32) -> [u8; 4] {
        let i = ((y * size + x) * 4) as usize;
        [buf[i], buf[i + 1], buf[i + 2], buf[i + 3]]
    }

    #[test]
    fn output_is_size_squared_bgra() {
        let b = render_bgra(PEBBLE_SVG, 90).unwrap();
        assert_eq!(b.len(), 90 * 90 * 4);
    }
    #[test]
    fn corner_transparent_body_opaque() {
        let b = render_bgra(PEBBLE_SVG, 100).unwrap();
        assert_eq!(px(&b, 100, 1, 1)[3], 0, "top-left corner is outside the stone");
        assert_eq!(px(&b, 100, 40, 70)[3], 255, "lower body is solid");
    }
    #[test]
    fn premultiplied_channels_never_exceed_alpha() {
        let b = render_bgra(PEBBLE_SVG, 64).unwrap();
        for p in b.chunks_exact(4) {
            assert!(p[0] <= p[3] && p[1] <= p[3] && p[2] <= p[3]);
        }
    }
    #[test]
    fn bad_svg_is_an_error_not_a_panic() {
        assert!(render_bgra(b"<svg", 32).is_err());
    }
    #[test]
    fn zero_size_is_an_error() {
        assert!(render_bgra(PEBBLE_SVG, 0).is_err());
    }
}
```

- [ ] **Step 3: Run the tests and verify they fail**

Run: `cargo test -p teko-pebble`
Expected: compile error `cannot find function render_bgra`.

- [ ] **Step 4: Implement** (above the tests in `render.rs`)

```rust
use resvg::{tiny_skia, usvg};

/// Renders `svg` scaled to a `size`x`size` square. Returns premultiplied BGRA, row-major, top-down.
pub fn render_bgra(svg: &[u8], size: u32) -> Result<Vec<u8>, String> {
    let tree = usvg::Tree::from_data(svg, &usvg::Options::default()).map_err(|e| e.to_string())?;
    let mut pixmap = tiny_skia::Pixmap::new(size, size).ok_or("size must be > 0")?;
    let s = tree.size();
    let scale = size as f32 / s.width().max(s.height());
    resvg::render(&tree, tiny_skia::Transform::from_scale(scale, scale), &mut pixmap.as_mut());
    let mut buf = pixmap.take(); // premultiplied RGBA
    for p in buf.chunks_exact_mut(4) {
        p.swap(0, 2); // RGBA -> BGRA
    }
    Ok(buf)
}
```

- [ ] **Step 5: Run the tests and verify they pass**

Run: `cargo test -p teko-pebble`
Expected: 5 passed. If `corner_transparent_body_opaque` fails on (40,70), print the alpha at that point and move the probe to a point inside the path (`20 < x < 80`, `30 < y < 80`). Do not change the SVG.

- [ ] **Step 6: Gate and commit**
```bash
git add -A && git commit -m "Added: teko-pebble SVG rasteriser (5 tests, 15 total). resvg to premultiplied BGRA, SVG compiled into the exe."
```

---

### Task 6: Pebble layered window (integration-tested, no input)

**Files:**
- Modify: `src/crates/teko-pebble/Cargo.toml`, `src/crates/teko-pebble/src/window.rs`

- [ ] **Step 1: Add the dependency** to `teko-pebble/Cargo.toml`:

```toml
[target.'cfg(windows)'.dependencies]
windows = { version = "0.61", features = [
  "Win32_Foundation", "Win32_Graphics_Gdi", "Win32_UI_WindowsAndMessaging",
  "Win32_System_LibraryLoader", "Win32_UI_HiDpi",
] }
```

- [ ] **Step 2: Write the failing tests** in `window.rs`. They create a real window, check its style flags and position, and destroy it. They send no input.

```rust
#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::UI::WindowsAndMessaging::*;

    #[test]
    fn window_is_topmost_noactivate_toolwindow_layered() {
        let w = PebbleWindow::new().unwrap();
        let ex = unsafe { GetWindowLongPtrW(w.hwnd(), GWL_EXSTYLE) } as u32;
        for flag in [WS_EX_LAYERED, WS_EX_TOPMOST, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW] {
            assert!(ex & flag.0 != 0, "missing ex-style {:#x}", flag.0);
        }
    }

    #[test]
    fn paint_moves_and_sizes_the_window() {
        let w = PebbleWindow::new().unwrap();
        let img = crate::render::render_bgra(crate::PEBBLE_SVG, 64).unwrap();
        w.paint(&img, 64, 100, 120).unwrap();
        let mut r = windows::Win32::Foundation::RECT::default();
        unsafe { GetWindowRect(w.hwnd(), &mut r).unwrap() };
        assert_eq!((r.left, r.top, r.right - r.left, r.bottom - r.top), (100, 120, 64, 64));
    }

    #[test]
    fn paint_rejects_wrong_buffer_length() {
        let w = PebbleWindow::new().unwrap();
        assert!(w.paint(&[0u8; 10], 64, 0, 0).is_err());
    }
}
```

- [ ] **Step 3: Run the tests and verify they fail**

Run: `cargo test -p teko-pebble window`
Expected: compile error `cannot find type PebbleWindow`.

- [ ] **Step 4: Implement** (above the tests in `window.rs`)

```rust
//! Pebble's window: Pebble-sized, layered, topmost, never takes focus, hidden from Alt+Tab.
//! Repainted only when `paint` is called, so it uses 0% CPU when idle (Orbit lessons 4 and 5).

use std::ffi::c_void;
use windows::core::{w, Result, Error};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::*;

pub struct PebbleWindow {
    hwnd: HWND,
}

unsafe extern "system" fn wndproc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    if m == WM_MOUSEACTIVATE {
        return LRESULT(MA_NOACTIVATE as isize); // clicking Pebble never steals focus
    }
    DefWindowProcW(h, m, w, l)
}

impl PebbleWindow {
    /// Must be called on a thread that pumps messages (Tauri's main thread).
    pub fn new() -> Result<Self> {
        unsafe {
            let inst = GetModuleHandleW(None)?;
            let class = w!("TekoPebble");
            let wc = WNDCLASSW {
                lpfnWndProc: Some(wndproc),
                hInstance: inst.into(),
                lpszClassName: class,
                hCursor: LoadCursorW(None, IDC_ARROW)?,
                ..Default::default()
            };
            RegisterClassW(&wc); // 0 when already registered (tests create several windows); that is fine.
            let hwnd = CreateWindowExW(
                WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW,
                class, w!("Pebble"), WS_POPUP,
                0, 0, 1, 1, None, None, Some(inst.into()), None,
            )?;
            Ok(Self { hwnd })
        }
    }

    pub fn hwnd(&self) -> HWND {
        self.hwnd
    }

    /// Paints premultiplied BGRA `img` (`size`x`size`) at screen pixel (x, y). Does not show the window.
    pub fn paint(&self, img: &[u8], size: u32, x: i32, y: i32) -> Result<()> {
        if img.len() != (size * size * 4) as usize || size == 0 {
            return Err(Error::from(E_INVALIDARG));
        }
        unsafe {
            let screen = GetDC(None);
            let mem = CreateCompatibleDC(Some(screen));
            let mut bits: *mut c_void = std::ptr::null_mut();
            let bmi = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: size as i32,
                    biHeight: -(size as i32), // top-down
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB.0,
                    ..Default::default()
                },
                ..Default::default()
            };
            let result = (|| {
                let bmp = CreateDIBSection(Some(mem), &bmi, DIB_RGB_COLORS, &mut bits, None, 0)?;
                std::ptr::copy_nonoverlapping(img.as_ptr(), bits as *mut u8, img.len());
                let old = SelectObject(mem, bmp.into());
                let pos = POINT { x, y };
                let sz = SIZE { cx: size as i32, cy: size as i32 };
                let src = POINT::default();
                let blend = BLENDFUNCTION {
                    BlendOp: AC_SRC_OVER as u8, BlendFlags: 0,
                    SourceConstantAlpha: 255, AlphaFormat: AC_SRC_ALPHA as u8,
                };
                let r = UpdateLayeredWindow(self.hwnd, Some(screen), Some(&pos), Some(&sz),
                    Some(mem), Some(&src), COLORREF(0), Some(&blend), ULW_ALPHA);
                SelectObject(mem, old);
                let _ = DeleteObject(bmp.into());
                r
            })();
            let _ = DeleteDC(mem);
            ReleaseDC(None, screen);
            result
        }
    }

    pub fn show(&self) {
        unsafe { let _ = ShowWindow(self.hwnd, SW_SHOWNOACTIVATE); }
    }

    pub fn hide(&self) {
        unsafe { let _ = ShowWindow(self.hwnd, SW_HIDE); }
    }
}

impl Drop for PebbleWindow {
    fn drop(&mut self) {
        unsafe { let _ = DestroyWindow(self.hwnd); }
    }
}

/// Primary-monitor work area (taskbar excluded) in physical pixels.
pub fn primary_work_area() -> teko_core::dock::Rect {
    let mut r = RECT::default();
    unsafe {
        let _ = SystemParametersInfoW(SPI_GETWORKAREA, 0, Some(&mut r as *mut _ as *mut c_void),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0));
    }
    teko_core::dock::Rect { left: r.left, top: r.top, right: r.right, bottom: r.bottom }
}

/// System DPI scale (1.0 = 96 DPI). Tauri marks the process per-monitor DPI aware.
pub fn dpi_scale() -> f32 {
    unsafe { windows::Win32::UI::HiDpi::GetDpiForSystem() as f32 / 96.0 }
}
```

Add `teko-core = { path = "../teko-core" }` to `[dependencies]` in `teko-pebble/Cargo.toml`.

- [ ] **Step 5: Build and fix signatures.** Run `cargo build -p teko-pebble`. If `windows` 0.61 signatures differ (`Option<…>` wrappers, `.into()` on handles), follow the compiler errors. Keep the flags, the blend settings and the cleanup order.

- [ ] **Step 6: Run the tests and verify they pass**

Run: `cargo test -p teko-pebble`
Expected: 8 passed (5 render + 3 window). The tests run in parallel; each creates its own window.

- [ ] **Step 7: Gate and commit**
```bash
git add -A && git commit -m "Added: Pebble layered window (3 tests, 18 total). Topmost, no-activate, tool window, repaints only on paint()."
```

---

### Task 7: Tauri app: tray, single instance, docking

**Files:**
- Create: `src/app/Cargo.toml`, `src/app/build.rs`, `src/app/tauri.conf.json`, `src/app/capabilities/default.json`, `src/app/src/main.rs`, `src/ui/index.html`
- Modify: `src/Cargo.toml` (members)

- [ ] **Step 1: Write the files**

`src/app/Cargo.toml`:
```toml
[package]
name = "teko"
version.workspace = true
edition.workspace = true

[build-dependencies]
tauri-build = { version = "2", features = [] }

[dependencies]
tauri = { version = "2", features = ["tray-icon"] }
tauri-plugin-single-instance = "2"
teko-core = { path = "../crates/teko-core" }
teko-pebble = { path = "../crates/teko-pebble" }
```
Add `"app"` to `members` in `src/Cargo.toml`.

`src/app/build.rs`:
```rust
fn main() {
    tauri_build::build()
}
```

`src/app/tauri.conf.json`:
```json
{
  "$schema": "https://schema.tauri.app/config/2",
  "productName": "Teko",
  "version": "0.1.0",
  "identifier": "app.teko.desktop",
  "build": { "frontendDist": "../ui" },
  "app": { "windows": [], "security": { "csp": null } },
  "bundle": {
    "active": true,
    "targets": ["nsis"],
    "icon": ["icons/32x32.png", "icons/128x128.png", "icons/icon.ico"]
  }
}
```

`src/app/capabilities/default.json`:
```json
{ "identifier": "default", "windows": [], "permissions": ["core:default"] }
```

`src/ui/index.html`:
```html
<!doctype html><meta charset="utf-8"><title>Teko</title>
```

`src/app/src/main.rs`:
```rust
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::sync::Mutex;
use tauri::menu::{CheckMenuItem, Menu, MenuItem, PredefinedMenuItem, Submenu};
use tauri::tray::TrayIconBuilder;
use tauri::Manager;
use teko_core::dock::dock_origin;
use teko_core::settings::{self, Corner, Settings};
use teko_pebble::window::{dpi_scale, primary_work_area, PebbleWindow};

const PEBBLE_DIP: f32 = 72.0;
const MARGIN_DIP: f32 = 20.0;
const CORNERS: [(&str, &str, Corner); 4] = [
    ("dock_tl", "Top left", Corner::TopLeft),
    ("dock_tr", "Top right", Corner::TopRight),
    ("dock_bl", "Bottom left", Corner::BottomLeft),
    ("dock_br", "Bottom right", Corner::BottomRight),
];

struct Pebble {
    win: PebbleWindow,
    img: Vec<u8>,
    size: u32,
}

/// Main-thread-only state. Tauri runs setup and tray callbacks on the main thread, so the
/// HWND inside never crosses threads; the wrapper only lets the state live in `manage`.
struct State(Mutex<(Settings, Option<SendPebble>)>);
struct SendPebble(Pebble);
// SAFETY: only touched from tray/setup callbacks, which Tauri runs on the main thread.
unsafe impl Send for SendPebble {}

fn place(p: &Pebble, corner: Corner) {
    let margin = (MARGIN_DIP * dpi_scale()).round() as i32;
    let (x, y) = dock_origin(primary_work_area(), corner, p.size as i32, margin);
    if let Err(e) = p.win.paint(&p.img, p.size, x, y) {
        eprintln!("pebble paint failed: {e}");
    }
}

fn apply(s: &Settings, p: &Pebble) {
    place(p, s.dock);
    if s.show_pebble { p.win.show() } else { p.win.hide() }
}

fn main() {
    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|_app, _args, _cwd| {
            // A second launch just exits; the running Teko keeps its tray and Pebble.
        }))
        .setup(|app| {
            let path = settings::default_path();
            let s = settings::load(&path);

            let size = (PEBBLE_DIP * dpi_scale()).round() as u32;
            let pebble = match teko_pebble::render::render_bgra(teko_pebble::PEBBLE_SVG, size)
                .map_err(|e| e.to_string())
                .and_then(|img| PebbleWindow::new().map(|win| Pebble { win, img, size }).map_err(|e| e.to_string()))
            {
                Ok(p) => { apply(&s, &p); Some(SendPebble(p)) }
                Err(e) => { eprintln!("pebble unavailable: {e}"); None } // tray still works
            };

            let show = CheckMenuItem::with_id(app, "show", "Show Pebble", true, s.show_pebble, None::<&str>)?;
            let corner_items: Vec<CheckMenuItem<_>> = CORNERS
                .iter()
                .map(|(id, label, c)| CheckMenuItem::with_id(app, *id, *label, true, s.dock == *c, None::<&str>))
                .collect::<Result<_, _>>()?;
            let corner_refs: Vec<&dyn tauri::menu::IsMenuItem<_>> =
                corner_items.iter().map(|i| i as &dyn tauri::menu::IsMenuItem<_>).collect();
            let dock = Submenu::with_items(app, "Pebble position", true, &corner_refs)?;
            let quit = MenuItem::with_id(app, "quit", "Quit Teko", true, None::<&str>)?;
            let sep = PredefinedMenuItem::separator(app)?;
            let menu = Menu::with_items(app, &[&show, &dock, &sep, &quit])?;

            app.manage(State(Mutex::new((s, pebble))));

            TrayIconBuilder::with_id("teko")
                .icon(app.default_window_icon().cloned().expect("icon set in tauri.conf.json"))
                .tooltip("Teko")
                .menu(&menu)
                .show_menu_on_left_click(true)
                .on_menu_event(move |app, ev| {
                    let id = ev.id().as_ref();
                    if id == "quit" {
                        app.exit(0);
                        return;
                    }
                    let state = app.state::<State>();
                    let mut guard = state.0.lock().unwrap();
                    let (s, p) = &mut *guard;
                    if id == "show" {
                        s.show_pebble = !s.show_pebble;
                        let _ = show.set_checked(s.show_pebble);
                    } else if let Some((_, _, c)) = CORNERS.iter().find(|(cid, _, _)| *cid == id) {
                        s.dock = *c;
                        for (item, (_, _, ic)) in corner_items.iter().zip(CORNERS.iter()) {
                            let _ = item.set_checked(ic == c);
                        }
                    } else {
                        return;
                    }
                    if let Some(SendPebble(p)) = p {
                        apply(s, p);
                    }
                    if let Err(e) = settings::save(&settings::default_path(), s) {
                        eprintln!("settings save failed: {e}");
                    }
                })
                .build(app)?;
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("error while running Teko");
}
```

- [ ] **Step 2: Build.** Run (in `src`): `cargo build -p teko`
Expected: builds. If the menu-item generic `IsMenuItem<_>` or the `with_id` signatures differ in the resolved Tauri 2.x, follow the compiler and keep the behaviour: a checkable Show item, a radio-style corner submenu, Quit.

- [ ] **Step 3: Gate**

Run: `powershell -File scripts/check.ps1`
Expected: `CHECK OK`, 18 tests.

- [ ] **Step 4: Smoke run by the implementer (no input sent).** Start `src/target/debug/teko.exe`. Wait 3 s, then check:
  - The process is alive: `tasklist /FI "IMAGENAME eq teko.exe"` shows one process.
  - A second launch exits: run the exe again, wait 2 s, and `tasklist` still shows one.
  - `%APPDATA%\Teko\settings.json` does not exist yet, because nothing was changed. That is fine.
  - Stop it by PID: `taskkill /PID <pid>`. Never kill by name: the installed Orbit could match a pattern.

- [ ] **Step 5: Commit**
```bash
git add -A && git commit -m "Added: Tauri tray app with Pebble docking (18 tests). Single instance, Show/Hide, 4 corners, settings persisted."
```

---

### Task 8: Budgets and installer

**Files:**
- Create: `scripts/budget.ps1`

- [ ] **Step 1: Write `scripts/budget.ps1`**

```powershell
# Measures idle RAM and CPU of a running teko.exe started from this repo. Usage: budget.ps1 -Exe <path>
param([string]$Exe = "$PSScriptRoot\..\src\target\release\teko.exe")
$ErrorActionPreference = 'Stop'
$p = Start-Process $Exe -PassThru
Start-Sleep 8
$p.Refresh(); $cpu0 = $p.TotalProcessorTime
Start-Sleep 10
$p.Refresh()
$cpuPct = ($p.TotalProcessorTime - $cpu0).TotalMilliseconds / (10000 * [Environment]::ProcessorCount) * 100
$ramMb = [math]::Round($p.PrivateMemorySize64 / 1MB, 1)
Stop-Process -Id $p.Id
"idle RAM: $ramMb MB (budget < 60)"
"idle CPU: $([math]::Round($cpuPct,2)) % (budget ~0)"
if ($ramMb -ge 60 -or $cpuPct -ge 0.5) { exit 1 }
```

- [ ] **Step 2: Build the release and installer**

Run (in `src`): `npx tauri build`
Expected: `src/target/release/teko.exe` and `src/target/release/bundle/nsis/Teko_0.1.0_x64-setup.exe`. Record the installer size (budget under 15 MB).

- [ ] **Step 3: Run the budget**

Run: `powershell -File scripts/budget.ps1`
Expected: both lines printed and exit code 0. If it fails, do not raise the budget. Report the numbers to the owner.

- [ ] **Step 4: Save the numbers and commit.** Write `results/budget-m0.txt` with the two lines plus the installer size. Then commit (`results/*.txt` is not ignored):
```bash
git add -A && git commit -m "Added: budget script and M0 measurements (RAM X MB, CPU Y %, installer Z MB). NSIS bundle builds."
```

---

### Task 9: Live checklist rows and spec note

**Files:**
- Create: `tests/live-checklist.md`
- Modify: `knowledge/spec.md` (section 4, the `teko-pebble` row)

- [ ] **Step 1: Write `tests/live-checklist.md`**

```markdown
# Teko live checklist

Run by the owner on their PC. Tick only after seeing it work. v1.0.0 ships only when every row is ticked.

## M0
- [ ] Install Teko_0.1.0_x64-setup.exe: no errors (a SmartScreen "More info > Run anyway" warning is expected).
- [ ] Pebble appears bottom-right, above the taskbar, crisp (not blurry) at 125% scale.
- [ ] Tray icon visible and recognisable at tray size.
- [ ] Tray > Pebble position: each of the 4 corners moves Pebble correctly.
- [ ] Tray > Show Pebble off hides it; on shows it again.
- [ ] Clicking Pebble does not take focus from the app you are typing in.
- [ ] Pebble stays above a fullscreen video (YouTube fullscreen in Edge) and above a maximised window.
- [ ] Quit, start again: corner and visibility are remembered.
- [ ] Launching Teko a second time does not create a second Pebble or tray icon.
- [ ] Task Manager after 1 min idle: Teko under 60 MB and about 0% CPU.
```

- [ ] **Step 2: Update spec section 4.** Replace the `teko-pebble` row's text "small DirectComposition surface sized to Pebble only" with "Pebble-sized layered window (UpdateLayeredWindow), repainted only on change; DirectComposition only if live tests show tearing".

- [ ] **Step 3: Commit**
```bash
git add -A && git commit -m "Added: M0 live checklist (10 rows) and spec note on the Pebble window. UpdateLayeredWindow instead of DirectComposition."
```

---

## Done when
- `scripts/check.ps1` reports `CHECK OK` with 18 tests.
- The installer builds and the budget script passes, or its numbers are reported.
- The owner runs the M0 rows of `tests/live-checklist.md` (this is the M0 demo).
