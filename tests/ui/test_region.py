"""Area picker UI tests: src/ui/region.html with a stubbed window.__TAURI__.

Run: python tests/ui/test_region.py   (screenshots go to results/ui/)
"""
import json
import pathlib
import re
import sys

from playwright.sync_api import sync_playwright

sys.path.insert(0, str(pathlib.Path(__file__).parent))
from test_bubble import OPEN, OUT, STUB, serve, take_violations, wait_for  # noqa: E402

SETTINGS = {"ui_lang": "en"}


class Region:
    def __init__(self, browser, base, scale=1, **responses):
        OPEN.append(self)
        self.page = browser.new_page(viewport={"width": 900, "height": 600}, device_scale_factor=scale)
        self.errors = []
        self.page.on("pageerror", lambda e: self.errors.append(str(e)))
        res = {"get_settings": SETTINGS, "region_done": True}
        res.update(responses)
        self.page.add_init_script(STUB % json.dumps(res))
        self.page.goto(f"{base}/region.html")
        self.page.wait_for_selector("body[data-ready]")

    def calls(self, cmd):
        return [a for c, a in self.page.evaluate("__calls") if c == cmd]

    def drag(self, x0, y0, x1, y1, release=True):
        self.page.mouse.move(x0, y0)
        self.page.mouse.down()
        self.page.mouse.move((x0 + x1) / 2, (y0 + y1) / 2)
        self.page.mouse.move(x1, y1)
        if release:
            self.page.mouse.up()

    def visible(self, sel):
        return self.page.is_visible(sel)

    def shot(self, name):
        self.page.wait_for_timeout(100)
        self.page.screenshot(path=str(OUT / name))


def test_hint_is_translated_and_the_screen_is_dimmed(browser, base):
    r = Region(browser, base)
    assert "Drag over what you want to read or ask about." in r.page.inner_text(".hint")
    assert r.page.inner_text(".hint kbd") == "Esc"
    assert r.visible("#dim") and not r.visible("#sel") and not r.visible("#size")
    assert not re.findall(r"\b[a-z]+\.[a-z_]+\b", r.page.inner_text("body"))
    r.shot("60-region-idle.png")


def test_dragging_reports_the_rectangle_in_css_pixels(browser, base):
    r = Region(browser, base, scale=2)
    r.drag(100, 80, 400, 300, release=False)
    assert r.visible("#sel") and not r.visible("#dim"), "the dim gives way to the clear rectangle"
    assert r.page.inner_text("#size") == "600 × 440", "the label shows real screen pixels at 200% scale"
    box = r.page.eval_on_selector("#sel", "e => [e.offsetLeft, e.offsetTop, e.offsetWidth, e.offsetHeight]")
    assert box == [100, 80, 300, 220]
    r.shot("61-region-dragging.png")
    r.page.mouse.up()
    wait_for(r.page, "window.__calls.some((c) => c[0] === 'region_done')")
    assert r.calls("region_done")[-1] == {"x": 100, "y": 80, "w": 300, "h": 220}


def test_a_drag_up_and_left_is_the_same_rectangle(browser, base):
    r = Region(browser, base)
    r.drag(400, 300, 100, 80)
    wait_for(r.page, "window.__calls.some((c) => c[0] === 'region_done')")
    assert r.calls("region_done")[-1] == {"x": 100, "y": 80, "w": 300, "h": 220}


def test_a_stray_click_is_refused_by_the_app_and_the_picker_resets(browser, base):
    r = Region(browser, base, region_done=False)
    r.drag(200, 200, 203, 202)
    wait_for(r.page, "document.getElementById('dim').hidden === false")
    assert not r.visible("#sel") and not r.visible("#size")
    r.drag(300, 300, 500, 450)
    assert len(r.calls("region_done")) == 2, "they can try again"


def test_esc_and_right_click_cancel(browser, base):
    r = Region(browser, base)
    r.page.keyboard.press("Escape")
    assert len(r.calls("region_cancel")) == 1
    r.page.mouse.click(300, 300, button="right")
    assert len(r.calls("region_cancel")) == 2
    assert r.calls("region_done") == [], "a right click never picks"


def test_only_the_left_button_drags(browser, base):
    r = Region(browser, base)
    r.page.mouse.move(100, 100)
    r.page.mouse.down(button="middle")
    r.page.mouse.move(300, 300)
    r.page.mouse.up(button="middle")
    assert not r.visible("#sel") and r.calls("region_done") == []


def test_highlight_mode_shows_the_arrow_and_dot_and_takes_the_box_around_the_painted_trail(browser, base):
    r = Region(browser, base, scale=2, region_mode=True)
    assert "Paint over what you want to ask about." in r.page.inner_text(".hint")
    assert r.page.evaluate("document.body.classList.contains('paint')")
    r.page.mouse.move(120, 200)
    assert r.visible("#brush"), "the ink dot follows the pointer before any painting"
    assert r.page.evaluate("getComputedStyle(document.body).cursor") == "default", "the normal arrow, not Pebble"
    r.drag(150, 200, 450, 320, release=False)
    assert r.visible("#dim") and not r.visible("#sel"), "no rectangle is dragged in this mode"
    assert r.page.evaluate("document.getElementById('ink').width") == 1800, "the trail is drawn at screen resolution"
    r.shot("62-region-painting.png")
    r.page.mouse.up()
    wait_for(r.page, "window.__calls.some((c) => c[0] === 'region_done')")
    got = r.calls("region_done")[-1]
    assert (got["x"], got["y"], got["w"], got["h"]) == (132, 182, 336, 156), "the trail's box plus 18 px around it"


def test_a_click_without_painting_takes_nothing_in_highlight_mode(browser, base):
    r = Region(browser, base, region_mode=True)
    r.page.mouse.move(300, 300)
    r.page.mouse.down()
    r.page.mouse.move(304, 302)
    r.page.mouse.up()
    r.page.wait_for_timeout(150)
    assert r.calls("region_done") == []
    r.drag(100, 100, 300, 260)
    wait_for(r.page, "window.__calls.some((c) => c[0] === 'region_done')")


def test_a_trail_at_the_screen_edge_stays_inside_the_window(browser, base):
    r = Region(browser, base, region_mode=True)
    r.drag(5, 6, 200, 100)
    wait_for(r.page, "window.__calls.some((c) => c[0] === 'region_done')")
    got = r.calls("region_done")[-1]
    assert got["x"] == 0 and got["y"] == 0, "never a negative corner"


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
                errs = [e for r in OPEN for e in r.errors]
                errs += take_violations()
                assert not errs, f"page errors: {errs}"
                print(f"ok   {fn.__name__}")
            except Exception as e:  # noqa: BLE001 - report every test, then fail the run
                failed += 1
                print(f"FAIL {fn.__name__}: {e!r}")
            for r in OPEN:
                r.page.close()
        browser.close()
    srv.shutdown()
    print(f"{len(tests) - failed} passed, {failed} failed")
    sys.exit(1 if failed else 0)


if __name__ == "__main__":
    main()
