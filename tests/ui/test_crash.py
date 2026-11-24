"""Crash report window UI tests: src/ui/crash.html with a stubbed window.__TAURI__.

Run: python tests/ui/test_crash.py   (screenshots go to results/ui/)
"""
import json
import pathlib
import re
import sys

from playwright.sync_api import sync_playwright

sys.path.insert(0, str(pathlib.Path(__file__).parent))
from test_bubble import OPEN, OUT, STUB, serve, take_violations, wait_for  # noqa: E402

SETTINGS = {"ui_lang": "en", "crash_reports": True}
REPORT = (
    "Teko crash report\nVersion: 0.1.0\nSystem: windows x86_64\n\n"
    "Message: index out of bounds <img src=x onerror=window.__pwn=1>\n"
    "Location: %USERPROFILE%\\projects\\teko\\src\\app\\src\\chat.rs:10\n\nCall stack:\n   0: teko::chat\n"
)


class Crash:
    def __init__(self, browser, base, **responses):
        OPEN.append(self)
        self.page = browser.new_page(viewport={"width": 560, "height": 520}, device_scale_factor=2)
        self.errors = []
        self.page.on("pageerror", lambda e: self.errors.append(str(e)))
        res = {"get_settings": SETTINGS, "crash_pending": REPORT}
        res.update(responses)
        self.page.add_init_script(STUB % json.dumps(res))
        # The page copies with the browser clipboard; headless Edge has none, so record the call.
        self.page.add_init_script(
            "navigator.clipboard.writeText = (t) => { window.__copied = t; return Promise.resolve(); };")
        self.page.goto(f"{base}/crash.html")
        self.page.wait_for_selector("body[data-ready]")

    def calls(self, cmd):
        return [a for c, a in self.page.evaluate("__calls") if c == cmd]

    def text(self, sel):
        return self.page.inner_text(sel)

    def shot(self, name):
        self.page.wait_for_timeout(150)
        self.page.screenshot(path=str(OUT / name))


def test_report_is_shown_exactly_and_as_text(browser, base):
    c = Crash(browser, base)
    assert c.page.evaluate("document.getElementById('report').textContent") == REPORT
    assert c.page.locator("#report img").count() == 0 and c.page.evaluate("window.__pwn") is None
    assert c.page.locator("button").all_inner_texts() == ["Send report", "Copy", "No thanks, delete it"]
    raw = re.findall(r"\b[a-z]+\.[a-z_]+\b", c.text("h1") + c.text("p") + c.text(".actions"))
    assert not raw, f"untranslated keys: {raw}"
    assert "Nothing was sent" in c.text("p")
    c.shot("50-crash-report.png")


def test_send_discard_and_copy_call_the_right_commands(browser, base):
    c = Crash(browser, base)
    c.page.click("#send")
    assert len(c.calls("crash_send")) == 1 and c.calls("crash_discard") == []
    c.page.click("#copy")
    wait_for(c.page, "document.getElementById('copy').textContent === 'Copied'")
    assert c.page.evaluate("window.__copied") == REPORT
    c.page.click("#discard")
    assert len(c.calls("crash_discard")) == 1


def test_send_failure_is_shown(browser, base):
    c = Crash(browser, base, crash_send={"reject": "Windows could not open your browser."})
    c.page.click("#send")
    wait_for(c.page, "document.getElementById('msg').textContent !== ''")
    assert c.text("#msg") == "Windows could not open your browser."


def test_no_report_disables_send_and_copy(browser, base):
    c = Crash(browser, base, crash_pending=None)
    assert c.page.is_disabled("#send") and c.page.is_disabled("#copy") and not c.page.is_disabled("#discard")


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
