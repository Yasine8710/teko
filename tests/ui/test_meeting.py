"""Meeting notes pill (#121): src/ui/meeting.html with a stubbed __TAURI__.

Run: python tests/ui/test_meeting.py   (screenshots go to results/ui/)
"""
import json
import pathlib
import sys

from playwright.sync_api import sync_playwright

sys.path.insert(0, str(pathlib.Path(__file__).parent))
from test_bubble import OPEN, OUT, STUB, serve, take_violations  # noqa: E402


class Pill:
    def __init__(self, browser, base, lang="en", elapsed=3725, dark=False):
        OPEN.append(self)
        self.page = browser.new_page(viewport={"width": 260, "height": 48}, device_scale_factor=2, color_scheme="dark" if dark else "light")
        self.errors = []
        self.page.on("pageerror", lambda e: self.errors.append(str(e)))
        self.page.add_init_script(STUB % json.dumps({"get_settings": {"ui_lang": lang}, "meeting_elapsed": elapsed, "meeting_stop": None}))
        self.page.goto(f"{base}/meeting.html")
        self.page.wait_for_selector("body[data-ready]")

    def calls(self, cmd):
        return [a for c, a in self.page.evaluate("__calls") if c == cmd]


def test_the_pill_shows_the_time_and_stops(browser, base):
    p = Pill(browser, base)
    p.page.wait_for_function("document.getElementById('clock').textContent === '1:02:05'")
    assert p.page.inner_text("#words") == "Teko is taking notes"
    assert p.page.get_attribute(".pill", "role") == "status"
    p.page.screenshot(path=str(OUT / "95-meeting-pill.png"))
    p.page.click("#stop")
    assert len(p.calls("meeting_stop")) == 1
    assert p.page.inner_text("#stop") == "Stopping…"
    assert p.page.is_disabled("#stop")


def test_short_meetings_have_no_hours_and_every_language_fits(browser, base):
    p = Pill(browser, base, elapsed=65)
    p.page.wait_for_function("document.getElementById('clock').textContent === '1:05'")
    for lang in ["fr", "es", "de", "ar"]:
        q = Pill(browser, base, lang=lang, dark=lang == "ar")
        assert q.page.inner_text("#words") not in ("", "meeting.on")
        width = q.page.evaluate("document.querySelector('.pill').getBoundingClientRect().width")
        assert width <= 260, f"{lang}: {width}"
    assert q.page.evaluate("document.documentElement.dir") == "rtl"


def test_focus_time_shows_the_time_left_and_ends(browser, base):
    OPEN.append(p := type("P", (), {})())
    p.page = browser.new_page(viewport={"width": 260, "height": 48}, device_scale_factor=2)
    p.errors = []
    p.page.on("pageerror", lambda e: p.errors.append(str(e)))
    p.page.add_init_script(STUB % json.dumps({"get_settings": {"ui_lang": "en"}, "focus_elapsed": 1499, "focus_stop": None}))
    p.page.goto(f"{base}/focus.html")
    p.page.wait_for_selector("body[data-ready]")
    p.page.wait_for_function("document.getElementById('clock').textContent === '24:59'")
    assert p.page.inner_text("#words") == "Focus time"
    p.page.screenshot(path=str(OUT / "96-focus-pill.png"))
    p.page.click("#stop")
    assert [c for c, _ in p.page.evaluate("__calls")].count("focus_stop") == 1


def test_the_first_ten_seconds_say_to_tell_the_others_in_every_language(browser, base):
    p = Pill(browser, base, elapsed=3)
    p.page.wait_for_function("document.body.classList.contains('consent')")
    assert p.page.inner_text("#words") == "Tell the others you're taking notes."
    assert not p.page.is_visible("#clock") and p.page.is_visible("#stop"), "Stop stays"
    p.page.screenshot(path=str(OUT / "95-meeting-consent.png"))
    for lang in ["fr", "es", "de", "ar"]:
        q = Pill(browser, base, lang=lang, elapsed=0)
        q.page.wait_for_function("document.body.classList.contains('consent')")
        assert q.page.inner_text("#words") not in ("", "meeting.consent")
        r = q.page.evaluate("(() => { const r = document.querySelector('.pill').getBoundingClientRect(); return [r.width, r.height]; })()")
        assert r[0] <= 260 and r[1] <= 48, f"{lang}: {r}"
    later = Pill(browser, base, elapsed=10)
    later.page.wait_for_function("document.getElementById('clock').textContent === '0:10'")
    assert later.page.inner_text("#words") == "Teko is taking notes" and later.page.is_visible("#clock")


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
                errs = [e for c in OPEN for e in c.errors]
                errs += take_violations()
                assert not errs, f"page errors: {errs}"
                print(f"ok   {fn.__name__}")
            except Exception as e:  # noqa: BLE001 - report every test, then fail the run
                failed += 1
                print(f"FAIL {fn.__name__}: {e!r}")
            for c in OPEN:
                c.page.close()
        browser.close()
    srv.shutdown()
    print(f"{len(tests) - failed} passed, {failed} failed")
    sys.exit(1 if failed else 0)


if __name__ == "__main__":
    main()
