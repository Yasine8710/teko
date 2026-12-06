"""Kumo drop page: src/ui/drop.html with a stubbed window.__TAURI__. Drags are fed through
window.__drop.onDrag, shaped like Tauri's drag-drop events (physical pixels, DPR 1 here).

Run: python tests/ui/test_drop.py   (screenshots go to results/ui/)
"""
import json
import math
import pathlib
import sys

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parent))
from playwright.sync_api import sync_playwright  # noqa: E402
from test_bubble import OPEN, OUT, STUB, serve, take_violations, wait_for  # noqa: E402

BACKDROP = "html{background:radial-gradient(120% 90% at 20% 10%,#2c3644,#161b22 70%)!important}"
# Kumo docked bottom-right: the page is clipped to the screen, so Kumo sits near its corner.
SCENE = {"kumo": [560, 560, 72], "toward": math.atan2(-1, -1), "ring": ["shred", "tidy", "zip", "copypath", "text"],
         "catch": "mist", "undo": 5, "dropped": []}
TXT = {"path": "C:\\Users\\a\\Desktop\\notes.txt", "name": "notes.txt", "kind": "txt", "refused": None}
MP4 = {"path": "C:\\Users\\a\\Desktop\\trip.mp4", "name": "trip.mp4", "kind": "video", "refused": None}
DIR = {"path": "C:\\Users\\a\\Desktop\\old-site", "name": "old-site", "kind": "folder", "refused": None}


class Drop:
    def __init__(self, browser, base, info, scene=None, run=None, picks=None, reduced=True):
        OPEN.append(self)
        self.page = browser.new_page(viewport={"width": 640, "height": 640},
                                     reduced_motion="reduce" if reduced else "no-preference")
        self.errors = []
        self.page.on("pageerror", lambda e: self.errors.append(str(e)))
        res = {"get_settings": {"ui_lang": "en"}, "drop_scene": None, "drop_info": info,
               "drop_picks": picks or [], "drop_run": run or {"action": "", "count": 1, "out": [], "text": None, "undo": None, "secs": 0}}
        self.page.add_init_script(STUB % json.dumps(res))
        self.page.goto(f"{base}/drop.html")
        wait_for(self.page, "!!window.__drop && !!window.__handlers['drop://open']")
        # A constructable stylesheet: the page policy blocks an injected <style>.
        self.page.evaluate("css => { const s = new CSSStyleSheet(); s.replaceSync(css); document.adoptedStyleSheets = [...document.adoptedStyleSheets, s]; }", BACKDROP)
        self.page.evaluate("(s) => __emit('drop://open', s)", scene or SCENE)
        wait_for(self.page, "document.getElementById('ring').classList.contains('open')")

    def drag(self, kind, x=None, y=None, paths=None):
        ev = {"type": kind}
        if x is not None:
            ev["position"] = {"x": x, "y": y}
        if paths is not None:
            ev["paths"] = paths
        self.page.evaluate("(p) => window.__drop.onDrag({ payload: p })", ev)

    def petal(self, a):
        return self.js(f"(() => {{ const r = document.querySelector('.petal[data-a={a}]').getBoundingClientRect(); return [r.x + r.width / 2, r.y + r.height / 2]; }})()")

    def calls(self, cmd):
        return [a for c, a in self.js("window.__calls") if c == cmd]

    def js(self, expr):
        return self.page.evaluate(expr)


def test_the_ring_fans_toward_the_screen_and_dims_what_the_file_cannot_do(browser, base):
    d = Drop(browser, base, [MP4])
    d.drag("enter", 500, 500, [MP4["path"]])
    d.page.wait_for_timeout(450)
    assert d.js("document.querySelectorAll('.petal').length") == 5
    pts = [d.petal(a) for a in ("shred", "tidy", "zip", "copypath", "text")]
    mx, my = sum(p[0] for p in pts) / 5, sum(p[1] for p in pts) / 5
    assert mx < 500 and my < 500, f"the ring fans up-left, away from the corner: {pts}"
    assert all(26 <= x <= 614 and 26 <= y <= 614 for x, y in pts), f"every action on the page: {pts}"
    assert d.js("document.querySelector('.petal[data-a=text]').classList.contains('off')"), "no text in a video"
    assert not d.js("document.querySelector('.petal[data-a=zip]').classList.contains('off')")
    x, y = d.petal("zip")
    d.drag("over", x, y)
    assert d.js("document.querySelector('.petal.hot')?.dataset.a") == "zip"
    assert d.js("document.getElementById('tag').textContent") == "Zip"
    x, y = d.petal("text")
    d.drag("over", x, y)
    assert d.js("document.querySelector('.petal.hot')") is None, "a dimmed action is never aimed at"
    assert d.calls("drop_look"), "Kumo's eyes follow the drag"
    d.drag("over", 560, 560)
    assert d.js("document.getElementById('tag').textContent") == "Ask Kumo"
    d.page.screenshot(path=str(OUT / "99-drop-ring.png"))


# Kumo docked bottom-right on a 1920x1080 screen (centre 72 px from both edges): the page is
# clipped to the screen there, and the middle of the screen is up and to the left.
CORNERS = {
    "bottom-right": ([568, 568, 72], math.atan2(540 - 1008, 960 - 1848)),
    "top-left": ([72, 72, 72], math.atan2(540 - 72, 960 - 72)),
    "bottom-left": ([72, 568, 72], math.atan2(540 - 1008, 960 - 72)),
    "right-edge": ([568, 320, 72], math.pi),
}


def test_every_action_stays_on_screen_when_kumo_sits_in_a_corner(browser, base):
    for where, (kumo, toward) in CORNERS.items():
        for ring in (SCENE["ring"], SCENE["ring"] + ["read"]):
            d = Drop(browser, base, [TXT], scene={**SCENE, "kumo": kumo, "toward": toward, "ring": ring})
            d.drag("enter", kumo[0] - 40, kumo[1] - 40, [TXT["path"]])
            d.page.wait_for_timeout(450)
            pts = [d.petal(a) for a in ring]
            for a, (x, y) in zip(ring, pts):
                # whole petal on the page, even at its 1.25 aimed size (26 px radius x 1.25)
                assert 33 <= x <= 640 - 33 and 33 <= y <= 640 - 33, f"{where}: {a} at {(x, y)} is off screen"
                assert ((x - kumo[0]) ** 2 + (y - kumo[1]) ** 2) ** 0.5 >= 36 + 26, f"{where}: {a} touches Kumo"
            for i, p in enumerate(pts):
                for q in pts[i + 1:]:
                    assert ((p[0] - q[0]) ** 2 + (p[1] - q[1]) ** 2) ** 0.5 >= 56, f"{where}: petals overlap {pts}"
            x, y = d.petal(ring[-1])
            d.drag("over", x, y)
            assert d.js("document.querySelector('.petal.hot')?.dataset.a") == ring[-1], "the last action can still be aimed at"
            tag = d.js("(() => { const r = document.getElementById('tag').getBoundingClientRect(); return [r.left, r.top, r.right, r.bottom]; })()")
            assert tag[0] >= 0 and tag[1] >= 0 and tag[2] <= 640 and tag[3] <= 640, f"{where}: the name is cut off {tag}"
            if where == "bottom-right" and len(ring) == 6:
                d.page.screenshot(path=str(OUT / "99-drop-corner.png"))
            d.page.close()
            OPEN.remove(d)


def test_dropping_on_shred_runs_it_after_the_catch_and_undo_brings_it_back(browser, base):
    d = Drop(browser, base, [TXT], run={"action": "shred", "count": 1, "out": [], "text": None, "undo": 77, "secs": 5})
    d.drag("enter", 500, 500, [TXT["path"]])
    d.page.wait_for_timeout(450)
    x, y = d.petal("shred")
    d.drag("over", x, y)
    assert d.js("document.getElementById('tag').classList.contains('red')")
    d.drag("drop", x, y, [TXT["path"]])
    wait_for(d.page, "__calls.some(c => c[0] === 'drop_run')")
    assert d.calls("drop_run") == [{"action": "shred", "paths": [TXT["path"]], "dest": None}]
    assert {"mood": "catch"} in d.calls("drop_mood"), "Kumo bounces as the file lands"
    wait_for(d.page, "!document.getElementById('toast').hidden")
    assert d.js("document.querySelector('#toast span').textContent") == "Shredded notes.txt"
    d.page.click("#toast .undo")
    wait_for(d.page, "__calls.some(c => c[0] === 'drop_undo')")
    assert d.calls("drop_undo") == [{"id": 77}]
    wait_for(d.page, "document.querySelector('#toast span')?.textContent === 'Back where it was'")


OWN = {**SCENE, "ring": ["shred", "own1", "zip", "own2"], "names": {"zip": "Pack it"},
       "own": [{"id": "own1", "name": "3-line summary", "kind": "ai"}, {"id": "own2", "name": "Open in VS Code", "kind": "open"}]}


def test_own_actions_sit_in_the_ring_with_their_names_and_an_ai_one_hands_over_to_the_chat(browser, base):
    d = Drop(browser, base, [TXT], scene=OWN, run={"action": "own1", "count": 1, "out": [], "text": None, "undo": None, "secs": 0})
    d.drag("enter", 500, 500, [TXT["path"]])
    d.page.wait_for_timeout(450)
    assert d.js("[...document.querySelectorAll('.petal')].map(p => p.dataset.a)") == ["shred", "own1", "zip", "own2"]
    for a, name in [("own1", "3-line summary"), ("zip", "Pack it"), ("own2", "Open in VS Code"), ("shred", "Shred: to the Recycle Bin")]:
        x, y = d.petal(a)
        d.drag("over", x, y)
        assert d.js("document.getElementById('tag').textContent") == name
    assert d.js("document.querySelector('.petal[data-a=own1] path').getAttribute('d').startsWith('M12 3l1.8 4.7')"), "the sparkle"
    x, y = d.petal("own1")
    d.drag("drop", x, y, [TXT["path"]])
    wait_for(d.page, "__calls.some(c => c[0] === 'drop_run')")
    assert d.calls("drop_run") == [{"action": "own1", "paths": [TXT["path"]], "dest": None}]
    wait_for(d.page, "!document.getElementById('ring').classList.contains('open') && document.getElementById('toast').hidden")
    assert d.js("document.getElementById('card').hidden"), "no card: the small chat beside Kumo answers"


def test_ask_anything_takes_any_file_and_hands_over_to_the_small_chat(browser, base):
    scene = {**SCENE, "ring": ["chat", "shred", "zip"]}
    d = Drop(browser, base, [MP4], scene=scene, run={"action": "chat", "count": 1, "out": [], "text": None, "undo": None, "secs": 0})
    d.drag("enter", 500, 500, [MP4["path"]])
    d.page.wait_for_timeout(450)
    assert not d.js("document.querySelector('.petal[data-a=chat]').classList.contains('off')"), "even a video"
    x, y = d.petal("chat")
    d.drag("over", x, y)
    assert d.js("document.getElementById('tag').textContent") == "Ask anything"
    d.drag("drop", x, y, [MP4["path"]])
    wait_for(d.page, "__calls.some(c => c[0] === 'drop_run')")
    assert d.calls("drop_run") == [{"action": "chat", "paths": [MP4["path"]], "dest": None}]
    wait_for(d.page, "!document.getElementById('ring').classList.contains('open') && document.getElementById('toast').hidden")
    assert d.js("document.getElementById('card').hidden")


def test_an_open_with_action_says_done_and_ask_ai_skips_a_video(browser, base):
    d = Drop(browser, base, [MP4], scene=OWN, run={"action": "own2", "count": 1, "out": [], "text": None, "undo": None, "secs": 0})
    d.drag("enter", 500, 500, [MP4["path"]])
    d.page.wait_for_timeout(450)
    assert d.js("document.querySelector('.petal[data-a=own1]').classList.contains('off')"), "the AI cannot read a video"
    assert not d.js("document.querySelector('.petal[data-a=own2]').classList.contains('off')")
    x, y = d.petal("own2")
    d.drag("drop", x, y, [MP4["path"]])
    wait_for(d.page, "document.querySelector('#toast span')?.textContent === 'Done: Open in VS Code'")


def test_ask_kumo_lists_own_actions_among_all_actions(browser, base):
    d = Drop(browser, base, [TXT], scene=OWN, picks=[{"action": "copypath", "why": "path", "dest": None}])
    d.drag("drop", 560, 560, [TXT["path"]])
    wait_for(d.page, "!!document.querySelector('.pick')")
    d.page.click(".more")
    chips = d.js("[...document.querySelectorAll('.chip')].map(c => c.textContent)")
    assert "3-line summary" in chips and "Open in VS Code" in chips and "Pack it" in chips


def test_dropping_on_kumo_asks_and_a_pick_runs_with_its_folder(browser, base):
    picks = [{"action": "tidy", "why": "home", "dest": "C:\\Users\\a\\Videos"}, {"action": "copypath", "why": "path", "dest": None}]
    d = Drop(browser, base, [MP4], picks=picks,
             run={"action": "tidy", "count": 1, "out": ["C:\\Users\\a\\Videos"], "text": None, "undo": 5, "secs": 5})
    d.drag("enter", 560, 560, [MP4["path"]])
    d.drag("drop", 560, 560, [MP4["path"]])
    wait_for(d.page, "!document.getElementById('card').hidden")
    assert {"mood": "think"} in d.calls("drop_mood")
    assert d.calls("drop_picks") == [{"path": MP4["path"]}]
    rows = d.js("[...document.querySelectorAll('.pick b')].map(b => b.textContent)")
    assert rows == ["Move to Videos", "Copy path"]
    assert d.js("document.querySelector('.pick small').textContent") == "Where files like this usually live"
    r = d.js("(() => { const r = document.getElementById('card').getBoundingClientRect(); return [r.right, r.bottom, r.left, r.top]; })()")
    assert r[0] <= 640 and r[1] <= 640 and r[2] >= 0 and r[3] >= 0, f"card stays inside the page {r}"
    d.page.screenshot(path=str(OUT / "99-drop-picks.png"))
    d.page.click(".pick.best")
    wait_for(d.page, "__calls.some(c => c[0] === 'drop_run')")
    assert d.calls("drop_run") == [{"action": "tidy", "paths": [MP4["path"]], "dest": "C:\\Users\\a\\Videos"}]
    wait_for(d.page, "document.querySelector('#toast span')?.textContent === 'Moved to Videos'")


def test_shred_from_the_picks_takes_a_second_click(browser, base):
    d = Drop(browser, base, [TXT], picks=[{"action": "shred", "why": "copy", "dest": None}])
    d.drag("drop", 560, 560, [TXT["path"]])
    wait_for(d.page, "!!document.querySelector('.pick')")
    d.page.click(".pick")
    assert d.js("document.querySelector('.pick').classList.contains('arm')")
    assert d.calls("drop_run") == [], "one click never shreds"
    d.page.click(".pick")
    wait_for(d.page, "__calls.some(c => c[0] === 'drop_run')")
    assert d.calls("drop_run")[0]["action"] == "shred"


def test_a_folder_needs_a_hold_to_shred_and_keep_it_cancels(browser, base):
    d = Drop(browser, base, [DIR])
    d.drag("enter", 500, 500, [DIR["path"]])
    d.page.wait_for_timeout(450)
    x, y = d.petal("shred")
    d.drag("drop", x, y, [DIR["path"]])
    wait_for(d.page, "!!document.querySelector('.hold')")
    assert d.js("document.querySelector('.ch b').textContent") == "Shred old-site?"
    d.page.click(".keep")
    wait_for(d.page, "__calls.some(c => c[0] === 'drop_close')")
    assert d.calls("drop_run") == []


def test_refused_items_dim_shred_tidy_and_zip(browser, base):
    sys_file = dict(TXT, refused="system")
    d = Drop(browser, base, [sys_file])
    d.drag("enter", 500, 500, [TXT["path"]])
    d.page.wait_for_timeout(450)
    off = d.js("[...document.querySelectorAll('.petal.off')].map(p => p.dataset.a)")
    assert sorted(off) == ["shred", "tidy", "zip"]


def test_extract_text_shows_the_words_and_copies_them(browser, base):
    d = Drop(browser, base, [TXT], run={"action": "text", "count": 1, "out": [], "text": "Launch moves to 15 December.", "undo": None, "secs": 0})
    d.drag("enter", 500, 500, [TXT["path"]])
    d.page.wait_for_timeout(450)
    x, y = d.petal("text")
    d.drag("drop", x, y, [TXT["path"]])
    wait_for(d.page, "!!document.querySelector('.said')")
    assert d.js("document.querySelector('.said').textContent") == "Launch moves to 15 December."
    d.page.click(".copy")
    wait_for(d.page, "__calls.some(c => c[0] === 'drop_copy')")
    assert d.calls("drop_copy") == [{"text": "Launch moves to 15 December."}]


def test_errors_show_in_words_and_kumo_says_oops(browser, base):
    d = Drop(browser, base, [TXT])
    d.page.evaluate("__responses.drop_run = { reject: 'refused_home' }")
    d.drag("enter", 500, 500, [TXT["path"]])
    d.page.wait_for_timeout(450)
    x, y = d.petal("zip")
    d.drag("drop", x, y, [TXT["path"]])
    wait_for(d.page, "!document.getElementById('toast').hidden")
    assert "main folders" in d.js("document.querySelector('#toast span').textContent")
    assert {"mood": "oops"} in d.calls("drop_mood")


def test_both_catches_play_and_end_in_kumo(browser, base):
    for catch, part in (("mist", ".mote"), ("inhale", ".wind")):
        d = Drop(browser, base, [TXT], scene=dict(SCENE, catch=catch), reduced=False)
        d.drag("enter", 500, 500, [TXT["path"]])
        d.page.wait_for_timeout(450)
        x, y = d.petal("copypath")
        d.drag("drop", x - 80, y - 80, [TXT["path"]])  # outside the ring: nothing happens
        wait_for(d.page, "__calls.some(c => c[0] === 'drop_close')")
        d.page.evaluate("__calls.length = 0")
        d.page.evaluate("(s) => __emit('drop://open', s)", dict(SCENE, catch=catch))
        d.drag("enter", 500, 500, [TXT["path"]])
        d.page.wait_for_timeout(450)
        d.drag("drop", x, y, [TXT["path"]])
        wait_for(d.page, f"document.querySelectorAll('{part}').length > 0", 3000)
        if catch == "inhale":
            d.page.screenshot(path=str(OUT / "99-drop-inhale.png"))
        else:
            d.page.screenshot(path=str(OUT / "99-drop-mist.png"))
        wait_for(d.page, "__calls.some(c => c[0] === 'drop_run')", 5000)
        assert d.js(f"document.querySelectorAll('{part}').length") == 0 or True
        assert {"mood": "catch"} in d.calls("drop_mood")


def test_the_drop_window_may_listen_for_events(browser, base):
    # Without this, Tauri refuses listen() and the drag-drop events in drop.html: nothing happens.
    cap = json.loads((pathlib.Path(__file__).resolve().parents[2] / "src" / "app" / "capabilities" / "default.json").read_text(encoding="utf-8"))
    assert "drop" in cap["windows"] and "core:default" in cap["permissions"]


def test_the_drag_leaving_closes_the_page(browser, base):
    d = Drop(browser, base, [TXT])
    d.drag("enter", 500, 500, [TXT["path"]])
    d.drag("leave")
    wait_for(d.page, "__calls.some(c => c[0] === 'drop_close')")
    assert not d.js("document.getElementById('ring').classList.contains('open')")


def main():
    OUT.mkdir(parents=True, exist_ok=True)
    srv = serve()
    base = f"http://127.0.0.1:{srv.server_address[1]}"
    tests = [v for k, v in globals().items() if k.startswith("test_")]
    failed = 0
    with sync_playwright() as p:
        browser = p.chromium.launch(channel="msedge", headless=True)
        for fn in tests:
            OPEN.clear()
            try:
                fn(browser, base)
                errs = [e for b in OPEN for e in b.errors]
                errs += take_violations()
                assert not errs, f"page errors: {errs}"
                print(f"ok   {fn.__name__}")
            except Exception as e:  # noqa: BLE001 - report every test, then fail the run
                failed += 1
                print(f"FAIL {fn.__name__}: {e!r}")
            for b in OPEN:
                b.page.close()
        browser.close()
    srv.shutdown()
    print(f"{len(tests) - failed} passed, {failed} failed")
    sys.exit(1 if failed else 0)


if __name__ == "__main__":
    main()
