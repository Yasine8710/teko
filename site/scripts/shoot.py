# Scrolls the built site and screenshots each screen. Run from site/ after `npm run build`.
# Usage: python scripts/shoot.py [width ...]  -> previews/shots/site-<w>-NN.png and a sheet per width.
import functools, http.server, sys, threading
from pathlib import Path
from PIL import Image
from playwright.sync_api import sync_playwright

site = Path(__file__).resolve().parent.parent
out = site / "previews" / "shots"; out.mkdir(parents=True, exist_ok=True)
Quiet = type("Q", (http.server.SimpleHTTPRequestHandler,), {"log_message": lambda *a: None})
srv = http.server.ThreadingHTTPServer(("127.0.0.1", 0), functools.partial(Quiet, directory=str(site / "dist")))
threading.Thread(target=srv.serve_forever, daemon=True).start()
url = f"http://127.0.0.1:{srv.server_address[1]}/"
widths = [int(w) for w in sys.argv[1:] if w.isdigit()] or [1440, 375]
reduced = "--reduced" in sys.argv
with sync_playwright() as p:
    b = p.chromium.launch(channel="msedge")
    for w in widths:
        h = 900 if w > 800 else 812
        ctx = b.new_context(viewport={"width": w, "height": h}, device_scale_factor=1, reduced_motion="reduce" if reduced else "no-preference")
        pg = ctx.new_page(); errs = []
        pg.on("console", lambda m: m.type in ("error", "warning") and errs.append(m.text)); pg.on("pageerror", lambda e: errs.append(str(e)))
        pg.goto(url, wait_until="networkidle"); pg.wait_for_timeout(1500)
        total = pg.evaluate("document.documentElement.scrollHeight")
        shots, y, i = [], 0, 0
        while y < total and i < 40:
            pg.mouse.wheel(0, 0)
            pg.evaluate(f"window.scrollTo(0,{y})"); pg.wait_for_timeout(900)
            f = out / f"site-{w}-{i:02d}.png"; pg.screenshot(path=str(f)); shots.append(f)
            y += int(h * .85); i += 1
            total = pg.evaluate("document.documentElement.scrollHeight")
        sw = pg.evaluate("document.documentElement.scrollWidth")
        print(w, "screens", len(shots), "height", total, "scrollWidth", sw, "errors", errs)
        cols = 4 if w > 800 else 6
        ims = [Image.open(s).convert("RGB") for s in shots]
        tw = 480 if w > 800 else 220; th = int(ims[0].height * tw / ims[0].width)
        rows = (len(ims) + cols - 1) // cols
        sheet = Image.new("RGB", (cols * (tw + 8), rows * (th + 8)), "#888")
        for k, im in enumerate(ims): sheet.paste(im.resize((tw, th)), ((k % cols) * (tw + 8), (k // cols) * (th + 8)))
        sheet.save(out / f"sheet-{w}{'-reduced' if reduced else ''}.png")
        ctx.close()
    b.close()
