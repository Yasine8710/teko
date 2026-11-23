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
