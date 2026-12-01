"""Shortcut cheat sheet UI tests: src/ui/sheet.html with a stubbed window.__TAURI__.

Run: python tests/ui/test_sheet.py   (screenshots go to results/ui/)
"""
import json
import pathlib
import sys

from playwright.sync_api import sync_playwright

sys.path.insert(0, str(pathlib.Path(__file__).parent))
from test_bubble import OPEN, OUT, STUB, serve, take_violations, wait_for  # noqa: E402

ROWS = [{"id": "sheet.ask", "keys": "Ctrl+Alt+Space"}, {"id": "sheet.chat", "keys": "Alt+Q"},
        {"id": "sheet.command", "keys": "Ctrl+Alt+G"}, {"id": "sheet.dictate", "keys": "Ctrl+Alt+M"}]


class Sheet:
    def __init__(self, browser, base, lang="en", rows=ROWS):
        OPEN.append(self)
        self.page = browser.new_page(viewport={"width": 300, "height": 350}, device_scale_factor=2)
        self.errors = []
        self.page.on("pageerror", lambda e: self.errors.append(str(e)))
        self.page.add_init_script(STUB % json.dumps({"get_settings": {"ui_lang": lang}, "sheet_rows": rows}))
        self.page.goto(f"{base}/sheet.html")
        self.page.wait_for_selector("body[data-ready]")


def test_rows_show_the_names_and_the_current_keys(browser, base):
    s = Sheet(browser, base)
    assert s.page.inner_text("h1") == "Teko shortcuts"
    names = s.page.locator("#rows li span").all_inner_texts()
    keys = s.page.locator("#rows kbd").all_inner_texts()
    assert names == ["Teko menu", "Chat", "Voice command", "Dictate"], names
    assert keys == ["Ctrl+Alt+Space", "Alt+Q", "Ctrl+Alt+G", "Ctrl+Alt+M"]
    s.page.wait_for_timeout(350)
    s.page.screenshot(path=str(OUT / "71-sheet.png"))


def test_a_changed_shortcut_shows_on_the_next_hold(browser, base):
    s = Sheet(browser, base)
    s.page.evaluate("__responses.sheet_rows = [{id: 'sheet.chat', keys: 'Ctrl+Shift+K'}]")
    s.page.evaluate("__emit('sheet://show', null)")
    wait_for(s.page, "document.querySelector('#rows kbd').textContent === 'Ctrl+Shift+K'")
    assert s.page.locator("#rows li").count() == 1


def test_every_language_has_names_and_fits(browser, base):
    all_rows = [{"id": f"sheet.{k}", "keys": "Ctrl+Alt+X"} for k in
                ["ask", "chat", "speak", "translate", "command", "find", "brook", "dictate", "highlight"]]
    for lang in ["en", "fr", "es", "de", "ar"]:
        s = Sheet(browser, base, lang, all_rows)
        text = s.page.inner_text("body")
        assert "sheet." not in text, lang
        fits = s.page.evaluate("[...document.querySelectorAll('#rows li')].every(li => li.scrollWidth <= li.clientWidth + 1) && document.querySelector('#rows').scrollHeight <= document.querySelector('#rows').clientHeight + 1")
        assert fits, lang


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
