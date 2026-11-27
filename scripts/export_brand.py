"""Export the brand master: Kumo (mascots/kumo.svg) -> 1024 px PNG on a rounded blue tile, then Tauri's icon set."""
import subprocess, sys
from pathlib import Path
from PIL import Image, ImageDraw

ROOT = Path(__file__).resolve().parent.parent
INKSCAPE = r"C:\Program Files\Inkscape\bin\inkscape.exe"
SVG = ROOT / "data" / "brand" / "mascots" / "kumo.svg"
OUT = ROOT / "results" / "brand"
TILE = ((111, 139, 255), (74, 100, 236))  # #6f8bff top left to #4a64ec bottom right

def main() -> None:
    OUT.mkdir(parents=True, exist_ok=True)
    raw = OUT / "kumo-1024.png"
    subprocess.run([INKSCAPE, str(SVG), "--export-type=png", f"--export-filename={raw}",
                    "--export-width=1024", "--export-height=1024"], check=True)
    kumo = Image.open(raw).convert("RGBA")
    kumo = kumo.crop(kumo.getbbox())
    # Diagonal gradient, rounded like a Windows 11 tile; Kumo fills 80% so the 16 px tray icon stays legible.
    down = Image.linear_gradient("L")
    grad = Image.blend(down, down.transpose(Image.Transpose.TRANSPOSE), 0.5).resize((1024, 1024))
    tile = Image.composite(Image.new("RGBA", (1024, 1024), TILE[1] + (255,)), Image.new("RGBA", (1024, 1024), TILE[0] + (255,)), grad)
    mask = Image.new("L", (1024, 1024), 0)
    ImageDraw.Draw(mask).rounded_rectangle((0, 0, 1023, 1023), radius=224, fill=255)
    tile.putalpha(mask)
    scale = 820 / max(kumo.size)
    inner = kumo.resize((round(kumo.width * scale), round(kumo.height * scale)), Image.LANCZOS)
    tile.alpha_composite(inner, ((1024 - inner.width) // 2, (1024 - inner.height) // 2))
    icon = OUT / "app-icon-1024.png"
    tile.save(icon)
    subprocess.run(["npx", "tauri", "icon", str(icon), "-o", str(ROOT / "src" / "app" / "icons")],
                   check=True, cwd=ROOT / "src", shell=True)
    for s in (16, 24, 32):  # preview the sizes to hand-check
        tile.resize((s, s), Image.LANCZOS).resize((s * 8, s * 8), Image.NEAREST).save(OUT / f"check-{s}px-x8.png")
    print("brand export OK:", icon)

if __name__ == "__main__":
    sys.exit(main())
