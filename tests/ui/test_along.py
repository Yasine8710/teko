"""Read-along and live dictation card: src/ui/along.html with a stubbed window.__TAURI__.

Run: python tests/ui/test_along.py   (screenshots go to results/ui/)
"""
import json
import pathlib
import sys

from playwright.sync_api import sync_playwright

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parent))
from test_bubble import OPEN, OUT, STUB, serve, take_violations, wait_for  # noqa: E402

KUMO = '<svg viewBox="0 0 100 100"><circle cx="50" cy="55" r="30" fill="#c9d4ff"/></svg>'
WORDS = ("Teko reads the text you selected out loud. The word being spoken lights up, so your eyes "
         "never lose their place. Press Esc at any time to stop, or select new text to start again. "
         "This last sentence makes the text long enough to scroll inside the small card.").split()
READ = {"mode": "read", "words": WORDS, "word": None, "typed": "", "waiting": "", "note": "", "mascot": KUMO}


class Card:
    def __init__(self, browser, base, state=None, lang="en", reduced=False):
        OPEN.append(self)
        self.page = browser.new_page(viewport={"width": 400, "height": 236}, reduced_motion="reduce" if reduced else "no-preference")
        self.errors = []
        self.page.on("pageerror", lambda e: self.errors.append(str(e)))
        res = {"get_settings": {"ui_lang": lang}, "along_state": state}
        self.page.add_init_script(STUB % json.dumps(res))
        self.page.goto(f"{base}/along.html")
        wait_for(self.page, "!!window.__handlers['along://word']")

    def emit(self, name, payload):
        self.page.evaluate("([n, p]) => __emit(n, p)", [name, payload])

    def js(self, expr):
        return self.page.evaluate(expr)


def test_hidden_until_rust_shows_something(browser, base):
    c = Card(browser, base)
    assert c.js("document.getElementById('card').hidden")


def test_reading_shows_the_words_and_the_mascot_hops_onto_each(browser, base):
    c = Card(browser, base, READ)
    assert c.js("document.querySelectorAll('.w').length") == len(WORDS)
    assert c.js("document.getElementById('what').textContent") == "Reading"
    assert c.js("getComputedStyle(document.getElementById('hopper')).opacity") == "0", "no word yet: no mascot"
    c.emit("along://word", 3)
    wait_for(c.page, "document.querySelector('.w.now')?.dataset.i === '3'")
    c.page.wait_for_timeout(400)
    w = c.js("(() => { const r = document.querySelector('.w.now').getBoundingClientRect(); return [r.x + r.width / 2, r.y]; })()")
    h = c.js("(() => { const r = document.getElementById('hopper').getBoundingClientRect(); return [r.x + r.width / 2, r.y + r.height]; })()")
    assert abs(w[0] - h[0]) < 3, f"mascot centred over the word: {w} {h}"
    assert 0 <= w[1] - h[1] < 12, f"mascot sits just above the word: {w} {h}"
    assert c.js("document.getElementById('hopper').classList.contains('jump')")
    assert c.js("document.querySelectorAll('.w.now').length") == 1
    c.page.screenshot(path=str(OUT / "98-along-read.png"))


def test_the_card_scrolls_to_keep_the_word_in_view(browser, base):
    c = Card(browser, base, READ, reduced=True)
    last = len(WORDS) - 1
    c.emit("along://word", last)
    wait_for(c.page, "document.getElementById('read').scrollTop > 0")
    inside = c.js("""(() => { const b = document.getElementById('read').getBoundingClientRect();
        const r = document.querySelector('.w.now').getBoundingClientRect();
        return r.top >= b.top && r.bottom <= b.bottom; })()""")
    assert inside, "the word being read is visible"
    c.emit("along://word", 0)
    wait_for(c.page, "document.getElementById('read').scrollTop === 0")


def test_a_word_sent_before_the_page_loaded_is_shown(browser, base):
    c = Card(browser, base, {**READ, "word": 5})
    assert c.js("document.querySelector('.w.now')?.dataset.i") == "5"


def test_words_are_text_not_html(browser, base):
    c = Card(browser, base, {**READ, "words": ["<b>bold</b>", "&amp;"]})
    assert c.js("document.querySelectorAll('#words b').length") == 0
    assert c.js("document.querySelector('.w').textContent") == "<b>bold</b>"


def test_dictation_shows_typed_words_and_the_waiting_ones(browser, base):
    c = Card(browser, base, {**READ, "mode": "dictate", "words": []})
    assert c.js("document.getElementById('what').textContent") == "Listening"
    assert not c.js("document.getElementById('hint').hidden"), "a hint before any word"
    c.emit("along://state", {**READ, "mode": "dictate", "words": [], "typed": "Hi Sami, can we", "waiting": "meet on"})
    wait_for(c.page, "document.getElementById('waiting').textContent === 'meet on'")
    assert c.js("document.getElementById('typed').textContent") == "Hi Sami, can we"
    assert c.js("document.getElementById('hint').hidden")
    assert c.js("document.getElementById('note').hidden")
    c.page.screenshot(path=str(OUT / "98-along-dictate.png"))


def test_dictation_notices_are_translated(browser, base):
    c = Card(browser, base, {**READ, "mode": "dictate", "words": [], "note": "keys"}, lang="fr")
    assert c.js("document.getElementById('note').textContent") == "Relâchez les touches pour écrire"
    c.emit("along://state", {**READ, "mode": "dictate", "words": [], "note": "moved"})
    wait_for(c.page, "document.getElementById('note').textContent.includes('fenêtre')")
    c.emit("along://state", {**READ, "mode": "", "words": []})
    wait_for(c.page, "document.getElementById('card').hidden")


def test_arabic_reads_right_to_left(browser, base):
    c = Card(browser, base, {**READ, "words": ["مرحبا", "بك", "في", "تيكو"]}, lang="ar")
    assert c.js("document.documentElement.dir") == "rtl"
    c.emit("along://word", 1)
    c.page.wait_for_timeout(400)
    w = c.js("(() => { const r = document.querySelector('.w.now').getBoundingClientRect(); return r.x + r.width / 2; })()")
    h = c.js("(() => { const r = document.getElementById('hopper').getBoundingClientRect(); return r.x + r.width / 2; })()")
    assert abs(w - h) < 3, f"mascot over the word in RTL too: {w} {h}"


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
