"""What's new card UI tests: src/ui/whatsnew.html with a stubbed window.__TAURI__.

Run: python tests/ui/test_whatsnew.py   (screenshots go to results/ui/)
"""
import json
import pathlib
import re
import sys

from playwright.sync_api import sync_playwright

sys.path.insert(0, str(pathlib.Path(__file__).parent))
from test_bubble import OPEN, OUT, STUB, serve, take_violations, wait_for  # noqa: E402


class Card:
    def __init__(self, browser, base, lang="en"):
        OPEN.append(self)
        self.page = browser.new_page(viewport={"width": 440, "height": 470}, device_scale_factor=2)
        self.errors = []
        self.page.on("pageerror", lambda e: self.errors.append(str(e)))
        res = {"get_settings": {"ui_lang": lang}, "whatsnew_version": "0.21.0"}
        self.page.add_init_script(STUB % json.dumps(res))
        self.page.goto(f"{base}/whatsnew.html")
        self.page.wait_for_selector("body[data-ready]")

    def calls(self, cmd):
        return [a for c, a in self.page.evaluate("__calls") if c == cmd]


def test_card_lists_the_changes_with_the_version(browser, base):
    c = Card(browser, base)
    assert c.page.inner_text("h1") == "What's new in Teko"
    assert c.page.inner_text("#ver") == "Version 0.21.0"
    items = c.page.locator("#items li").all_inner_texts()
    assert len(items) >= 2 and all(len(i) > 20 for i in items), items
    raw = re.findall(r"whatsnew\.[a-z0-9_]+", c.page.inner_text("body"))
    assert not raw, f"untranslated keys: {raw}"
    c.page.wait_for_timeout(150)
    c.page.screenshot(path=str(OUT / "70-whatsnew.png"))


def test_every_item_shows_and_none_names_a_removed_feature(browser, base):
    en = json.loads((pathlib.Path(__file__).parents[2] / "src/ui/i18n/en.json").read_text(encoding="utf-8"))
    keys = [k for k in en if re.fullmatch(r"whatsnew\.item\d+", k)]
    items = Card(browser, base).page.locator("#items li").all_inner_texts()
    assert len(items) == len(keys), (len(items), keys)
    # Removed in 0.55.0 (#202); the card must not promise them.
    gone = re.compile(r"conversation|catch-up|calendar|telegram|\bphone\b", re.I)
    assert not [i for i in items if gone.search(i)], items


def test_esc_and_the_button_close_it(browser, base):
    c = Card(browser, base)
    c.page.keyboard.press("Escape")
    assert len(c.calls("whatsnew_close")) == 1
    c.page.click("#close")
    assert len(c.calls("whatsnew_close")) == 2


def test_every_language_renders_without_overflow(browser, base):
    for lang in ["fr", "es", "de", "ar"]:
        c = Card(browser, base, lang)
        assert c.page.locator("#items li").count() >= 2, lang
        assert "whatsnew." not in c.page.inner_text("body"), lang
        assert c.page.evaluate("document.documentElement.scrollWidth <= document.documentElement.clientWidth"), lang
    assert c.page.evaluate("document.documentElement.dir") == "rtl"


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
