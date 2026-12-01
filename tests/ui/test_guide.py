"""Guide overlay tests: src/ui/guide.html with a stubbed window.__TAURI__.

Run: python tests/ui/test_guide.py   (screenshots go to results/ui/)
"""
import json
import pathlib
import re
import sys

from playwright.sync_api import sync_playwright

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parent))
from test_bubble import OPEN, OUT, STUB, serve, take_violations, wait_for  # noqa: E402

SHOW = {"n": 2, "say": "Click Personalization, then Background.", "from": {"x": 150, "y": 560}, "to": {"x": 640, "y": 220, "w": 180, "h": 44}}
TEXT_ONLY = {"n": 3, "say": "Scroll down until you see Themes.", "from": None, "to": None}


class Guide:
    def __init__(self, browser, base, state=None, lang="en", reduced=False):
        OPEN.append(self)
        self.page = browser.new_page(viewport={"width": 1000, "height": 640}, reduced_motion="reduce" if reduced else "no-preference")
        self.errors = []
        self.page.on("pageerror", lambda e: self.errors.append(str(e)))
        res = {"get_settings": {"ui_lang": lang}, "guide_state": state}
        self.page.add_init_script(STUB % json.dumps(res))
        self.page.goto(f"{base}/guide.html")
        self.page.wait_for_selector("#tip", state="attached")
        self.page.wait_for_timeout(150)

    def emit(self, name, payload):
        self.page.evaluate("([n, p]) => __emit(n, p)", [name, payload])

    def on(self, sel):
        return self.page.evaluate("s => document.querySelector(s).classList.contains('on')", sel)

    def box(self, sel):
        return self.page.evaluate("s => { const r = document.querySelector(s).getBoundingClientRect(); return [r.x, r.y, r.width, r.height]; }", sel)


def test_a_step_lights_the_control_as_kumo_lands_beside_it(browser, base):
    g = Guide(browser, base)
    g.emit("guide://show", SHOW)
    assert not g.on("#ring"), "the control lights up when Kumo lands, not before"
    wait_for(g.page, "document.querySelector('#ring').classList.contains('on')")
    assert g.page.inner_text("#num") == "Step 2"
    assert g.page.inner_text("#say") == "Click Personalization, then Background."
    assert g.on("#tip")
    ring = [float(g.page.get_attribute("#ring", a)) for a in ("x", "y", "width", "height")]
    assert ring == [635, 215, 190, 54], ring  # the control with 5 px around it
    assert g.page.evaluate("getComputedStyle(document.querySelector('#ring')).animationName").startswith("lit")
    assert not g.page.query_selector("#curve") and not g.page.query_selector("#comet"), "Kumo flies there: no drawn line"
    assert not g.on("#frame"), "only Do it for me frames the window"
    g.page.wait_for_timeout(500)
    g.page.screenshot(path=str(OUT / "97-guide-step.png"))


def test_do_it_for_me_frames_the_window_and_ripples_each_press(browser, base):
    g = Guide(browser, base)
    win = {"x": 400, "y": 120, "w": 560, "h": 460}
    g.emit("guide://show", {**SHOW, "by": "teko", "read": 900, "frame": win})
    wait_for(g.page, "document.querySelector('#ring').classList.contains('on')")
    assert g.on("#frame")
    assert g.box("#frame") == [400, 120, 560, 460]
    assert g.page.inner_text("#frame") == "Teko is doing it · Esc to stop"
    g.emit("guide://tap", {})
    assert g.on("#ripple")
    x, y, w, h = g.box("#ripple")
    assert abs(x + w / 2 - 730) < 30 and abs(y + h / 2 - 242) < 30, "the ripple starts in the middle of the control"
    g.page.screenshot(path=str(OUT / "98-guide-do-it.png"))
    g.emit("guide://show", {**SHOW, "by": "teko", "read": 900, "frame": win})
    assert g.on("#frame"), "the frame stays between steps"
    g.emit("guide://end", {"ok": True, "text": "That's it. You're done."})
    assert not g.on("#frame"), "the frame goes when Teko is done"


def test_the_tip_sits_below_the_control_and_stays_on_screen(browser, base):
    g = Guide(browser, base)
    g.emit("guide://show", SHOW)
    wait_for(g.page, "document.querySelector('#tip').classList.contains('on')")
    tip = g.box("#tip")
    assert tip[1] + tip[3] <= 220, "above the control when the cursor is below it, so it never covers the line"
    assert tip[0] >= 0 and tip[0] + tip[2] <= 1000
    high = dict(SHOW, **{"from": {"x": 150, "y": 60}})
    g.emit("guide://show", high)
    wait_for(g.page, "document.querySelector('#tip').classList.contains('on')")
    assert g.box("#tip")[1] >= 220 + 44, "below the control when the cursor is above it"
    near_top = dict(SHOW, to={"x": 640, "y": 30, "w": 180, "h": 44})
    g.emit("guide://show", near_top)
    wait_for(g.page, "document.querySelector('#tip').classList.contains('on')")
    assert g.box("#tip")[1] >= 30 + 44, "below when there is no room above"
    low = dict(SHOW, to={"x": 900, "y": 590, "w": 90, "h": 40})
    g.emit("guide://show", low)
    wait_for(g.page, "document.querySelector('#tip').classList.contains('on')")
    tip = g.box("#tip")
    assert tip[1] + tip[3] <= 590, "above the control when it is near the bottom"
    assert tip[0] + tip[2] <= 1000


def test_a_step_without_a_control_shows_only_the_tip(browser, base):
    g = Guide(browser, base)
    g.emit("guide://show", TEXT_ONLY)
    wait_for(g.page, "document.querySelector('#tip').classList.contains('on')")
    assert g.page.inner_text("#num") == "Step 3"
    assert not g.on("#ring")


def test_a_new_step_clears_the_old_one(browser, base):
    g = Guide(browser, base)
    g.emit("guide://show", SHOW)
    wait_for(g.page, "document.querySelector('#ring').classList.contains('on')")
    g.emit("guide://show", TEXT_ONLY)
    wait_for(g.page, "document.querySelector('#say').textContent.startsWith('Scroll')")
    assert not g.on("#ring")


def test_the_end_card_says_done_or_the_problem(browser, base):
    g = Guide(browser, base)
    g.emit("guide://end", {"ok": True, "text": "That's it. You're done."})
    wait_for(g.page, "document.querySelector('#end').classList.contains('on')")
    assert g.page.inner_text("#end-text") == "That's it. You're done."
    assert not g.page.evaluate("document.querySelector('#end').classList.contains('bad')")
    g.emit("guide://end", {"ok": False, "text": "I stopped waiting."})
    wait_for(g.page, "document.querySelector('#end').classList.contains('bad')")
    assert not g.on("#tip")


def test_a_page_that_loads_late_draws_the_last_event(browser, base):
    g = Guide(browser, base, state={"event": "guide://show", "payload": SHOW})
    wait_for(g.page, "document.querySelector('#tip').classList.contains('on')")
    assert g.page.inner_text("#say").startswith("Click Personalization")


def test_reduced_motion_lights_the_control_at_once_without_moving(browser, base):
    g = Guide(browser, base, reduced=True)
    g.emit("guide://show", {**SHOW, "frame": {"x": 400, "y": 120, "w": 560, "h": 460}})
    wait_for(g.page, "document.querySelector('#ring').classList.contains('on')")
    assert g.page.evaluate("getComputedStyle(document.querySelector('#ring')).animationName") == "none"
    assert g.page.evaluate("getComputedStyle(document.querySelector('#frame')).animationName") == "none"


def test_the_overlay_is_translated_and_has_no_raw_keys(browser, base):
    g = Guide(browser, base, lang="fr")
    g.emit("guide://show", SHOW)
    wait_for(g.page, "document.querySelector('#tip').classList.contains('on')")
    assert g.page.inner_text("#num") == "Étape 2"
    assert not re.findall(r"\bguide\.[a-z_.]+\b", g.page.inner_text("body"))


def test_only_the_choice_screen_takes_clicks(browser, base):
    html = (pathlib.Path(__file__).parent.parent.parent / "src" / "ui" / "guide.html").read_text(encoding="utf-8")
    outside = re.sub(r'<div class="choose".*?\n  </div>\n', "", html, flags=re.S)
    assert "pick-teko" in html and "pick-teko" not in outside
    assert not re.search(r"<(input|button|a|textarea|select)\b", outside), "the rest of the overlay is drawn, never clicked"


def test_the_choice_deals_two_cards_and_sends_the_pick(browser, base):
    g = Guide(browser, base)
    g.emit("guide://choose", {"goal": "change my wallpaper"})
    wait_for(g.page, "document.querySelector('#choose').classList.contains('on')")
    assert g.on("#dim")
    g.page.wait_for_timeout(900)  # let the cards land (hidden text reads as empty)
    assert g.page.inner_text("#choose-q") == "How do you want to do it?"
    assert "change my wallpaper" in g.page.inner_text("#goal")
    assert "Show me" in g.page.inner_text("#pick-click") and "Do it for me" in g.page.inner_text("#pick-teko")
    g.page.screenshot(path=str(OUT / "97-guide-choose.png"))
    g.page.click("#always")
    g.page.click("#pick-teko")
    calls = [a for c, a in g.page.evaluate("__calls") if c == "guide_choice"]
    assert calls[0] == {"mode": "", "always": True}, calls
    assert calls[-1] == {"mode": "teko", "always": True}, calls


def test_the_pick_animates_and_the_choice_goes_away(browser, base):
    g = Guide(browser, base)
    g.emit("guide://choose", {"goal": "x"})
    wait_for(g.page, "document.querySelector('#choose').classList.contains('on')")
    g.emit("guide://picked", {"mode": "click"})
    assert g.page.evaluate("document.querySelector('#pick-click').classList.contains('picked')")
    assert g.page.evaluate("document.querySelector('#pick-teko').classList.contains('gone')")
    wait_for(g.page, "!document.querySelector('#choose').classList.contains('on') && !document.querySelector('#dim').classList.contains('on')")


def test_a_late_page_shows_the_choice(browser, base):
    g = Guide(browser, base, state={"event": "guide://choose", "payload": {"goal": "x"}})
    wait_for(g.page, "document.querySelector('#choose').classList.contains('on')")


def test_teko_steps_show_a_badge_with_a_filling_bar_and_a_tap(browser, base):
    g = Guide(browser, base)
    g.emit("guide://show", {**SHOW, "by": "teko", "read": 1500})
    wait_for(g.page, "document.querySelector('#tip').classList.contains('on')")
    assert g.page.inner_text("#badge-text") == "Teko clicks"
    assert g.page.evaluate("document.querySelector('#bar').classList.contains('run')")
    assert g.page.evaluate("document.querySelector('#bar').style.getPropertyValue('--read')") == "1500ms"
    g.emit("guide://tap", {})
    assert g.page.evaluate("document.querySelector('#ring').classList.contains('tap')")
    g.emit("guide://show", {**SHOW, "by": "yours"})
    assert g.page.inner_text("#badge-text") == "Your turn"
    assert g.page.evaluate("document.querySelector('#badge').classList.contains('yours')")
    assert not g.page.evaluate("document.querySelector('#bar').classList.contains('run')")
    g.emit("guide://show", SHOW)
    assert not g.on("#badge"), "Show me steps have no badge"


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
