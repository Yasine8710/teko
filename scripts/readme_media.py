"""Records the README GIFs from the real UI pages (src/ui) in headless Edge, with the UI test stubs.

Nothing touches the desktop. Each Teko window is loaded in an iframe on a pastel "desktop" page, the
same size the app gives that window; events go through the test stub; frames come from the Chrome
DevTools screencast. Kumo is a native window in the app, so a picture of it stands in here.
Needs ffmpeg on PATH.

Run from the repo root: python scripts/readme_media.py [menu|voice|finder|brook ...]
Output: data/readme/<name>.gif
"""
import base64
import functools
import http.server
import json
import pathlib
import shutil
import subprocess
import sys
import tempfile
import threading

from playwright.sync_api import sync_playwright

ROOT = pathlib.Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "tests" / "ui"))
from test_bubble import LANG_FAKE, MENU_FAKE, SELECTION, FIXED, STUB, UI, diff_segs, text_state, views, wait_for  # noqa: E402
from test_finder import ROWS, found  # noqa: E402
from test_brook import job  # noqa: E402

OUT = ROOT / "data" / "readme"
KUMO = "data:image/png;base64," + base64.b64encode((ROOT / "results" / "brand" / "kumo-1024.png").read_bytes()).decode()

HOST = """<!doctype html><html><head><meta charset="utf-8"><style>
@font-face { font-family: "Figtree"; src: url("fonts/Figtree.ttf") format("truetype"); font-weight: 300 900; }
html, body { margin: 0; height: 100%%; overflow: hidden; font-family: "Figtree", sans-serif; }
body { background:
  radial-gradient(60%% 70%% at 12%% 18%%, #f9d7ee 0%%, transparent 70%%),
  radial-gradient(55%% 65%% at 88%% 22%%, #cfd8ff 0%%, transparent 70%%),
  radial-gradient(60%% 60%% at 70%% 95%%, #c9f1ea 0%%, transparent 70%%), #eef1fb; }
iframe { position: absolute; border: 0; background: transparent; }
.kumo { position: absolute; pointer-events: none; animation: bob 2.4s ease-in-out infinite; transition: left .6s cubic-bezier(.3,1.4,.5,1), top .6s cubic-bezier(.3,1.4,.5,1); }
@keyframes bob { 50%% { translate: 0 -5px; } }
.app { position: absolute; background: #fff; border-radius: 14px; box-shadow: 0 18px 50px rgba(40,50,90,.16), 0 0 0 1px rgba(40,50,90,.06); overflow: hidden; }
.app .bar { height: 38px; display: flex; align-items: center; gap: 8px; padding: 0 16px; background: #f6f7fb; color: #5b6275; font-size: 13px; border-bottom: 1px solid #eceef5; }
.app .bar i { width: 11px; height: 11px; border-radius: 50%%; background: #dfe2ec; display: inline-block; }
.app .body { padding: 18px 22px; font-size: 19px; line-height: 1.6; color: #1d2333; }
.app .meta { color: #8a90a2; font-size: 14px; margin-bottom: 6px; }
.sel { background: #cfdcff; border-radius: 3px; }
.new { background: #d4f5e6; border-radius: 3px; transition: background 1.2s; }
</style></head><body>%s</body></html>"""


class Rec:
    """A Teko page in an iframe on the desktop page; frames are captured while the scene runs."""

    def __init__(self, browser, base, page_name, canvas, frame, responses, extra_init=(), decor=""):
        self.page = browser.new_page(viewport={"width": canvas[0], "height": canvas[1]}, device_scale_factor=2)
        self.page.on("pageerror", lambda e: print("page error:", e))
        self.page.add_init_script(STUB % json.dumps(responses))
        for s in extra_init:
            self.page.add_init_script(s)
        x, y, w, h = frame
        html = HOST % (decor + f'<iframe id="win" src="{page_name}" style="left:{x}px;top:{y}px;width:{w}px;height:{h}px"></iframe>')
        host = f"{base}/__readme_host.html"
        self.page.route(host, lambda route: route.fulfill(status=200, content_type="text/html; charset=utf-8", body=html))
        self.page.goto(host)
        self.f = next(fr for fr in self.page.frames if fr.url.endswith(page_name))
        self.f.wait_for_load_state()
        self.frames = []
        self.cdp = self.page.context.new_cdp_session(self.page)
        self.cdp.on("Page.screencastFrame", self._frame)

    def _frame(self, e):
        self.frames.append((e["metadata"]["timestamp"], e["data"]))
        self.cdp.send("Page.screencastFrameAck", {"sessionId": e["sessionId"]})

    def start(self):
        self.cdp.send("Page.startScreencast", {"format": "png", "everyNthFrame": 1})
        self.wait(500)

    def wait(self, ms):
        self.page.wait_for_timeout(ms)

    def emit(self, name, payload):
        self.f.evaluate("([n, p]) => __emit(n, p)", [name, payload])

    def calls(self, cmd):
        return [a for c, a in self.f.evaluate("__calls") if c == cmd]

    def host(self, js, arg=None):
        self.page.evaluate(js, arg)

    def focus(self):
        self.page.focus("#win")

    def save(self, name, width, hold_end=1.6):
        self.wait(300)
        self.cdp.send("Page.stopScreencast")
        frames = sorted(self.frames)
        assert len(frames) > 5, f"{name}: only {len(frames)} frames"
        tmp = pathlib.Path(tempfile.mkdtemp())
        lines = []
        for i, (t, data) in enumerate(frames):
            (tmp / f"{i:05}.png").write_bytes(base64.b64decode(data))
            dur = (frames[i + 1][0] - t) if i + 1 < len(frames) else hold_end
            lines += [f"file '{i:05}.png'", f"duration {max(dur, 0.01):.3f}"]
        lines.append(f"file '{len(frames) - 1:05}.png'")  # concat needs the last file twice for its duration
        (tmp / "list.txt").write_text("\n".join(lines), encoding="utf-8")
        out = OUT / f"{name}.gif"
        vf = (f"fps=15,scale={width}:-1:flags=lanczos,split[a][b];[a]palettegen=max_colors=128:stats_mode=diff[p];"
              "[b][p]paletteuse=dither=bayer:bayer_scale=4:diff_mode=rectangle")
        subprocess.run(["ffmpeg", "-v", "error", "-y", "-f", "concat", "-safe", "0", "-i", str(tmp / "list.txt"),
                        "-filter_complex", vf, str(out)], check=True)
        shutil.rmtree(tmp)
        print(f"ok {out.relative_to(ROOT)} {out.stat().st_size // 1024} KB, {len(frames)} frames")


def kumo(x, y, size=84, extra=""):
    return f'<img class="kumo" id="kumo" src="{KUMO}" style="left:{x - size // 2}px;top:{y - size // 2}px;width:{size}px;{extra}">'


def scene_menu(browser, base):
    """Ctrl+Alt+Space on a selection: the ring blooms at the text, arrows move, Enter on Fix, the fix
    streams in as a diff, Tab replaces the text in the app."""
    editor = ('<div class="app" style="left:40px;top:34px;width:820px;height:150px">'
              '<div class="bar"><i></i><i></i><i></i>&nbsp; New message: Sam</div>'
              f'<div class="body"><div class="meta">Hi Sam,</div><span id="txt"><span class="sel">{SELECTION}</span></span></div></div>')
    state = text_state(menu_style="ring", actions=views())
    # The bubble window: the ring is drawn around (180, 240) inside it; the card starts at (20, 20).
    r = Rec(browser, base, "bubble.html", (900, 660), (290, 170, 480, 480),
            {"bubble_state": state, "bubble_resize": {"flip_x": False, "flip_y": False}}, (LANG_FAKE, MENU_FAKE),
            decor=editor + kumo(800, 300))
    r.f.evaluate("document.documentElement.style.background = 'transparent'")
    r.focus()
    r.start()
    r.emit("bubble://open", state)
    r.f.wait_for_selector(".mi.on")
    r.wait(1400)
    for key in ["ArrowRight", "ArrowRight", "ArrowLeft", "ArrowLeft"]:
        r.page.keyboard.press(key)
        r.wait(480)
    r.wait(200)
    r.page.keyboard.press("Enter")
    # The app moves the window under the text when the card opens.
    r.host("() => { const w = document.getElementById('win'); w.style.left = '150px'; w.style.top = '196px';"
           "const k = document.getElementById('kumo'); k.style.left = '620px'; k.style.top = '230px'; }")
    r.f.wait_for_selector(".bubble.shown")
    rid = r.calls("run_action")[-1]["id"]
    r.wait(500)
    words = FIXED.split(" ")
    for i in range(0, len(words), 2):
        r.emit("ai://delta", {"id": rid, "text": " ".join(words[i:i + 2]) + (" " if i + 2 < len(words) else "")})
        r.wait(140)
    r.emit("ai://done", {"id": rid, "text": FIXED, "diff": diff_segs(SELECTION, FIXED)})
    r.wait(2600)
    r.page.keyboard.press("Tab")
    r.wait(150)
    r.host("""fixed => { document.getElementById('win').style.display = 'none';
      const t = document.getElementById('txt'); t.innerHTML = ''; const s = document.createElement('span');
      s.className = 'new'; s.textContent = fixed; t.appendChild(s); setTimeout(() => s.style.background = 'transparent', 900);
      const k = document.getElementById('kumo'); k.style.left = '760px'; k.style.top = '210px'; }""", FIXED)
    r.wait(2200)
    r.save("menu", 800)


def scene_voice(browser, base):
    """Ctrl+Alt+G: words appear while you speak, the plan shows, each step ticks; a risky one asks first."""
    fx, fy = 40, 20
    r = Rec(browser, base, "agent.html", (540, 470), (fx, fy, 460, 440),
            {"get_settings": {"ui_lang": "en", "command_shortcut": "Ctrl+Alt+G"}, "agent_place": {"x": 390, "y": 360}, "agent_state": []},
            decor=kumo(fx + 390, fy + 360))
    r.f.wait_for_selector("#cmd")
    r.focus()
    r.start()

    def speak(parts):
        r.emit("agent://state", {"state": "listening", "text": ""})
        for words in parts:
            for v in (0.2, 0.45, 0.3):
                r.emit("agent://level", {"v": v})
                r.wait(90)
            r.emit("agent://partial", {"text": words})
            r.wait(260)
        r.emit("agent://state", {"state": "thinking", "text": ""})
        r.wait(850)

    speak(["Set", "Set the volume", "Set the volume to thirty", "Set the volume to thirty and open",
           "Set the volume to thirty and open Spotify"])
    r.emit("agent://plan", {"heard": "Set the volume to thirty and open Spotify",
                            "steps": [{"text": "Volume to 30%", "ask": False}, {"text": "Open Spotify", "ask": False}]})
    r.wait(900)
    r.emit("agent://state", {"state": "working", "text": ""})
    r.emit("agent://step", {"i": 0, "state": "run"})
    r.wait(700)
    r.emit("agent://step", {"i": 0, "state": "done", "how": "Volume 30%"})
    r.emit("agent://step", {"i": 1, "state": "run"})
    r.wait(800)
    r.emit("agent://step", {"i": 1, "state": "done", "how": "Opened Spotify"})
    r.wait(300)
    r.emit("agent://result", {"ok": True, "text": "Done: volume 30%, opened Spotify.", "undoable": True})
    r.wait(2200)
    speak(["Delete", "Delete the old", "Delete the old setup files"])
    r.emit("agent://plan", {"heard": "Delete the old setup files",
                            "steps": [{"text": "Move “setup” files to the Recycle Bin", "ask": True}]})
    r.wait(500)
    r.emit("agent://ask", {"items": [{"title": "Move 2 files to the Recycle Bin?",
                                      "detail": "setup-old.exe, archive-2023.zip. They go to the Recycle Bin."}]})
    r.wait(2300)
    r.page.keyboard.press("Enter")
    r.emit("agent://state", {"state": "working", "text": ""})
    r.emit("agent://step", {"i": 0, "state": "run"})
    r.wait(700)
    r.emit("agent://step", {"i": 0, "state": "done", "how": "2 moved"})
    r.emit("agent://result", {"ok": True, "text": "Done: 2 files in the Recycle Bin.", "undoable": True})
    r.wait(2600)
    r.save("voice-command", 540)


def scene_finder(browser, base):
    """Ctrl+Alt+F: describe a file in plain words; arrows move; each row says why it matched."""
    # Plain words match file names at once; the full description goes to the AI, which also finds "facture".
    plain = found(rows=[ROWS[1]], ms=4)
    split = """(() => { const inner = window.__TAURI__.core.invoke; const plain = %s;
      window.__TAURI__.core.invoke = (cmd, args) => (cmd === 'finder_search' && !(args && args.describe))
        ? (__calls.push([cmd, args]), Promise.resolve((args.text || '').length > 2 ? plain : { ...plain, rows: [] }))
        : inner(cmd, args); })();""" % json.dumps(plain)
    r = Rec(browser, base, "finder.html", (800, 470), (40, 34, 720, 420),
            {"get_settings": {"ui_lang": "en"}, "finder_search": found(ai_ms=620, ms=38), "finder_act": None, "finder_close": None},
            (split,))
    r.f.wait_for_selector("#q", state="attached")
    r.focus()
    r.start()
    r.emit("finder://open", None)
    r.f.wait_for_selector(".finder.open")
    r.wait(900)
    r.page.keyboard.type("invoice from the phone company in March", delay=55)
    wait_for(r.f, "document.getElementById('speed').textContent.includes('620')")
    r.wait(1300)
    for key in ["ArrowDown", "ArrowDown", "ArrowUp", "ArrowUp"]:
        r.page.keyboard.press(key)
        r.wait(550)
    r.wait(1500)
    r.save("finder", 720)


def scene_brook(browser, base):
    """Ctrl+Alt+J: paste a link, Brook splits it into parallel parts; Kumo's badge shows the live speed."""
    r = Rec(browser, base, "brook.html", (380, 330), (34, 14, 310, 300),
            {"get_settings": {"ui_lang": "en"}, "brook_state": [], "brook_resize": None, "brook_add": None})
    r.f.wait_for_selector("#badge", state="attached")
    r.start()
    r.f.click("#badge")
    r.f.wait_for_selector("#card", state="visible")
    r.wait(700)
    r.f.click("#url")
    r.page.keyboard.type("https://releases.ubuntu.com/26.04/ubuntu-26.04-desktop-amd64.iso", delay=28)
    r.wait(500)
    r.page.keyboard.press("Enter")
    name, total = "ubuntu-26.04-desktop-amd64.iso", 6_000_000_000
    for step in range(30):
        r.emit("brook://state", [job(1, name, percent=min(2 + step * step * 0.11, 99.0), total=total,
                                     speed=min(1.5e6 + step * 2.2e6, 41e6), conns=min(2 + step, 16))])
        r.wait(200)
    r.emit("brook://state", [job(1, name, state="done", percent=100, total=total, speed=0, conns=0)])
    r.wait(2200)
    r.save("brook", 380)


def serve():
    """src/ui without the app's CSP: its frame-ancestors 'none' forbids the iframe. The UI tests keep checking the CSP."""
    class Quiet(http.server.SimpleHTTPRequestHandler):
        def log_message(self, *args):
            pass

    srv = http.server.ThreadingHTTPServer(("127.0.0.1", 0), functools.partial(Quiet, directory=str(UI)))
    threading.Thread(target=srv.serve_forever, daemon=True).start()
    return srv


SCENES = {"menu": scene_menu, "voice": scene_voice, "finder": scene_finder, "brook": scene_brook}


def main():
    names = sys.argv[1:] or list(SCENES)
    OUT.mkdir(parents=True, exist_ok=True)
    srv = serve()
    base = f"http://127.0.0.1:{srv.server_address[1]}"
    with sync_playwright() as p:
        browser = p.chromium.launch(channel="msedge", headless=True)
        for n in names:
            SCENES[n](browser, base)
        browser.close()
    srv.shutdown()


if __name__ == "__main__":
    main()
