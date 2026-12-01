"""Finder page tests: src/ui/finder.html with a stubbed window.__TAURI__.

Run: python tests/ui/test_finder.py   (screenshots go to results/ui/)
"""
import json
import pathlib
import re
import sys

from playwright.sync_api import sync_playwright

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parent))
from test_bubble import BACKDROP, OPEN, OUT, STUB, serve, take_violations, wait_for  # noqa: E402

ROWS = [
    {"path": r"C:\Users\me\Documents\Factures\Orange-facture-mars-2026.pdf", "name": "Orange-facture-mars-2026.pdf", "dir": r"C:\Users\me\Documents\Factures", "ext": "pdf", "size": 90000, "modified": 1773300000, "why": ["name: facture", "type: pdf"]},
    {"path": r"C:\Users\me\Downloads\invoice_ooredoo_03.pdf", "name": "invoice_ooredoo_03.pdf", "dir": r"C:\Users\me\Downloads", "ext": "pdf", "size": 70000, "modified": 1773700000, "why": ["name: invoice"]},
    {"path": r"C:\Users\me\Pictures\Scan_0312.jpg", "name": "Scan_0312.jpg", "dir": r"C:\Users\me\Pictures", "ext": "jpg", "size": 2000000, "modified": 1773300000, "why": []},
]


def found(rows=ROWS, **kw):
    return {"rows": rows, "ms": 4, "ai_ms": 0, "known": 26743, "scanning": False, "note": "", **kw}


class Finder:
    def __init__(self, browser, base, search=None):
        OPEN.append(self)
        self.page = browser.new_page(viewport={"width": 720, "height": 600}, device_scale_factor=2)
        self.errors = []
        self.page.on("pageerror", lambda e: self.errors.append(str(e)))
        res = {"get_settings": {"ui_lang": "en"}, "finder_search": search or found(), "finder_act": None, "finder_close": None}
        self.page.add_init_script(STUB % json.dumps(res))
        self.page.goto(f"{base}/finder.html")
        self.page.evaluate("css => { const s = new CSSStyleSheet(); s.replaceSync(css); document.adoptedStyleSheets = [...document.adoptedStyleSheets, s]; }", BACKDROP)
        self.page.wait_for_selector("#q", state="attached")
        self.page.wait_for_timeout(200)

    def open(self):
        self.page.evaluate("__emit('finder://open', null)")
        self.page.wait_for_selector(".finder.open")
        wait_for(self.page, "document.activeElement && document.activeElement.id === 'q'")

    def calls(self, cmd):
        return [a for c, a in self.page.evaluate("__calls") if c == cmd]

    def type(self, text):
        self.page.fill("#q", "")
        self.page.keyboard.type(text)

    def shot(self, name):
        self.page.wait_for_timeout(700)
        self.page.screenshot(path=str(OUT / name))


def test_opening_grows_the_pill_focuses_the_input_and_shows_the_hint(browser, base):
    f = Finder(browser, base)
    assert f.page.evaluate("getComputedStyle(document.getElementById('pill')).opacity") == "0"
    f.open()
    wait_for(f.page, "document.querySelector('.hint b')")
    assert f.page.inner_text(".hint b") == "Describe it the way you remember it."
    assert f.page.get_attribute("#q", "placeholder") == "Describe the file you want"
    f.shot("95-finder-open.png")


def test_a_word_searches_at_once_without_the_ai(browser, base):
    f = Finder(browser, base)
    f.open()
    f.type("facture")
    wait_for(f.page, "document.querySelectorAll('.row').length === 3")
    assert f.calls("finder_search")[-1] == {"text": "facture", "describe": False}
    assert f.page.inner_text("#speed") == "4 ms"
    assert f.page.locator(".row .nm").all_inner_texts()[0] == "Orange-facture-mars-2026.pdf"
    assert f.page.locator(".row .tile").first.inner_text().lower() == "pdf"
    f.shot("96-finder-results.png")


def test_three_words_ask_the_ai_after_a_pause_and_say_how_long_it_took(browser, base):
    f = Finder(browser, base, search=found(ai_ms=620, ms=38))
    f.open()
    f.type("invoice from the phone company in March")
    wait_for(f.page, "window.__calls.some((c) => c[0] === 'finder_search' && c[1].describe === true)")
    wait_for(f.page, "document.getElementById('speed').textContent.includes('620')")
    assert f.page.inner_text("#speed") == "38 ms · 620 ms to understand"


def test_arrows_move_the_selection_and_the_selected_row_shows_why_and_actions(browser, base):
    f = Finder(browser, base)
    f.open()
    f.type("facture")
    wait_for(f.page, "document.querySelectorAll('.row').length === 3")

    def sel():
        return f.page.evaluate("[...document.querySelectorAll('.row')].findIndex(r => r.getAttribute('aria-selected') === 'true')")

    assert sel() == 0 and f.page.is_visible(".row[aria-selected=true] .more")
    assert "Matched: name: facture, type: pdf" in f.page.inner_text(".row[aria-selected=true] .why")
    assert not f.page.is_visible(".row:nth-child(2) .more")
    f.page.keyboard.press("ArrowDown")
    assert sel() == 1
    f.page.keyboard.press("ArrowUp")
    f.page.keyboard.press("ArrowUp")
    assert sel() == 2, "wraps around"


def test_enter_opens_ctrl_enter_shows_in_folder_ctrl_c_copies_the_path(browser, base):
    f = Finder(browser, base)
    f.open()
    f.type("facture")
    wait_for(f.page, "document.querySelectorAll('.row').length === 3")
    f.page.keyboard.press("ArrowDown")
    f.page.keyboard.press("Enter")
    f.page.keyboard.press("Control+Enter")
    f.page.keyboard.press("Control+c")
    acts = f.calls("finder_act")
    assert [a["action"] for a in acts] == ["open", "reveal", "copy"]
    assert all(a["path"] == ROWS[1]["path"] for a in acts)


def test_ctrl_c_with_selected_text_in_the_box_is_a_normal_copy(browser, base):
    f = Finder(browser, base)
    f.open()
    f.type("facture")
    wait_for(f.page, "document.querySelectorAll('.row').length === 3")
    f.page.keyboard.press("Control+a")
    f.page.keyboard.press("Control+c")
    assert f.calls("finder_act") == []


def test_esc_closes(browser, base):
    f = Finder(browser, base)
    f.open()
    f.page.keyboard.press("Escape")
    assert len(f.calls("finder_close")) == 1


def test_no_match_says_so_and_how_to_widen(browser, base):
    f = Finder(browser, base, search=found(rows=[]))
    f.open()
    f.type("zzzz")
    wait_for(f.page, "document.querySelector('.hint b') && document.querySelector('.hint b').textContent.includes('Nothing yet')")
    assert "zzzz" in f.page.inner_text(".hint b") and "widen" in f.page.inner_text(".hint")


def test_still_scanning_with_no_results_says_it_is_looking(browser, base):
    f = Finder(browser, base, search=found(rows=[], scanning=True, known=1200))
    f.open()
    f.type("report")
    wait_for(f.page, "document.getElementById('speed').textContent.includes('1200')")
    assert "Looking through your files" in f.page.inner_text(".hint b")


def test_an_ai_that_fails_still_shows_the_plain_matches_with_a_note(browser, base):
    f = Finder(browser, base, search=found(note="ai_failed"))
    f.open()
    f.type("invoice from the phone company")
    wait_for(f.page, "document.querySelector('.toast')")
    assert "busy" in f.page.inner_text(".toast") and f.page.locator(".row").count() == 3


def test_no_raw_translation_keys_anywhere(browser, base):
    f = Finder(browser, base)
    f.open()
    f.type("facture")
    wait_for(f.page, "document.querySelectorAll('.row').length === 3")
    body = f.page.inner_text("body")
    assert not re.findall(r"\bfind\.[a-z_.]+\b", body), body


def test_switched_off_says_so(browser, base):
    f = Finder(browser, base)
    f.page.evaluate("__emit('finder://off', null)")
    wait_for(f.page, "document.querySelector('.hint b')")
    assert f.page.inner_text(".hint b") == "Finder is switched off in Settings."


CLIPS = [
    {"id": 9, "text": "Invoice 2026-114\ntotal 480 EUR", "when": 1773300000},
    {"id": 7, "text": "https://example.com/report", "when": 1773200000},
]


def clip_finder(browser, base, found):
    f = Finder(browser, base)
    f.page.evaluate("r => { __responses.clip_search = r; __responses.clip_copy = null; }", found)
    f.open()
    f.page.keyboard.press("Tab")
    return f


def test_tab_switches_to_the_clipboard_and_enter_copies_an_item_back(browser, base):
    f = clip_finder(browser, base, {"items": CLIPS, "note": ""})
    wait_for(f.page, "document.querySelector('.hint b').textContent === 'Clipboard history'")
    assert "copy" in f.page.get_attribute("#q", "placeholder").lower()
    f.type("invoice")
    wait_for(f.page, "document.querySelectorAll('#res .row').length === 2")
    assert f.calls("clip_search")[-1] == {"text": "invoice", "describe": False}
    assert f.calls("finder_search") == []
    names = f.page.locator("#res .nm").all_inner_texts()
    assert names == ["Invoice 2026-114", "https://example.com/report"], names
    assert f.page.locator("#res .tile").all_inner_texts() == ["TXT", "URL"]
    f.page.keyboard.press("ArrowDown")
    f.page.keyboard.press("Enter")
    wait_for(f.page, "__calls.some(([c]) => c === 'clip_copy')")
    assert f.calls("clip_copy")[-1] == {"id": 7}
    wait_for(f.page, "document.querySelector('.toast') && document.querySelector('.toast').textContent.startsWith('Copied')")
    f.shot("72-finder-clipboard.png")
    f.page.keyboard.press("Tab")
    wait_for(f.page, "__calls.some(([c, a]) => c === 'finder_search' && a.text === 'invoice')")


def test_a_description_asks_the_ai_and_off_says_where_to_turn_it_on(browser, base):
    f = clip_finder(browser, base, {"items": CLIPS[:1], "note": ""})
    f.type("the invoice I copied an hour ago")
    wait_for(f.page, "__calls.some(([c, a]) => c === 'clip_search' && a.describe)")
    wait_for(f.page, "document.querySelector('#speed').textContent === 'Picked by the AI'")
    off = clip_finder(browser, base, {"items": [], "note": "off"})
    off.type("x")
    wait_for(off.page, "document.querySelector('.hint b').textContent === 'Clipboard history is off'")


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
