"""Live dictation pill on the card beside Kumo: src/ui/along.html in dictate mode, with a stubbed
window.__TAURI__. Typed words are muted; the words not typed yet wait in a dashed pill.

Run: python tests/ui/test_dictate.py   (screenshots go to results/ui/)
"""
import pathlib
import sys

from playwright.sync_api import sync_playwright

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parent))
from test_along import READ, Card  # noqa: E402
from test_bubble import OPEN, OUT, serve, take_violations, wait_for  # noqa: E402

DICT = {**READ, "mode": "dictate", "words": []}
PILL = "document.getElementById('waiting')"


def pill_box(c):
    return c.js(f"(() => {{ const r = {PILL}.getBoundingClientRect(); return [r.x, r.width]; }})()")


def test_no_pill_before_the_first_words(browser, base):
    c = Card(browser, base, DICT)
    assert not c.js("document.getElementById('hint').hidden")
    assert c.js("document.getElementById('hint').textContent") == "Speak. Words appear as you talk."
    assert pill_box(c)[1] == 0, "an empty pill is not drawn"


def test_waiting_words_sit_in_a_dashed_pill_after_the_typed_ones(browser, base):
    c = Card(browser, base, DICT)
    c.emit("along://state", {**DICT, "typed": "Hi Sami, can we", "waiting": "meet on"})
    wait_for(c.page, f"{PILL}.textContent === 'meet on'")
    st = c.js(f"(() => {{ const s = getComputedStyle({PILL}); return [s.borderTopStyle, s.fontStyle, parseFloat(s.borderTopLeftRadius)]; }})()")
    assert st[0] == "dashed" and st[1] == "italic" and st[2] > 8, st
    typed = c.js("getComputedStyle(document.getElementById('typed')).color")
    waiting = c.js(f"getComputedStyle({PILL}).color")
    assert typed != waiting, "typed words are muted, waiting ones are not"
    t = c.js("document.getElementById('typed').getBoundingClientRect().right")
    assert pill_box(c)[0] >= t, "the pill comes after the typed words"
    assert c.js("document.getElementById('hint').hidden")
    c.page.screenshot(path=str(OUT / "99-dictate-pill.png"))


def test_the_pill_empties_when_every_word_is_typed(browser, base):
    c = Card(browser, base, {**DICT, "typed": "one two", "waiting": "three"})
    c.emit("along://state", {**DICT, "typed": "one two three", "waiting": ""})
    wait_for(c.page, "document.getElementById('typed').textContent === 'one two three'")
    assert pill_box(c)[1] == 0
    assert c.js("document.getElementById('hint').hidden"), "no hint once words were typed"


def test_five_minutes_of_updates_keep_the_pill_current_and_inside_the_card(browser, base):
    c = Card(browser, base, DICT, reduced=True)
    words = ("so the plan for today is that we finish the report then call Sami about the budget "
             "and maybe book a room for Friday because everyone is free").split()
    # One state a second for five minutes; Rust sends only the last 8 typed words.
    for k in range(300):
        said = [words[i % len(words)] for i in range(k * 3)]
        typed, waiting = said[:-2][-8:], said[-2:]
        c.emit("along://state", {**DICT, "typed": " ".join(typed), "waiting": " ".join(waiting)})
    last = " ".join([words[i % len(words)] for i in range(895, 897)])
    wait_for(c.page, f"{PILL}.textContent === {last!r}")
    inside = c.js("""(() => { const c = document.getElementById('card').getBoundingClientRect();
        const l = document.getElementById('line').getBoundingClientRect();
        return l.bottom <= c.bottom && l.right <= c.right + 0.5; })()""")
    assert inside, "the line stays inside the card"
    assert c.js("document.getElementById('line').getBoundingClientRect().height") < 60, "two lines at most"


def test_the_last_check_note_shows_under_the_words(browser, base):
    c = Card(browser, base, {**DICT, "typed": "all good", "waiting": "here"})
    c.emit("along://state", {**DICT, "typed": "all good", "waiting": "here", "note": "checking"})
    wait_for(c.page, "!document.getElementById('note').hidden")
    assert c.js("document.getElementById('note').textContent") == "Last check…"
    assert c.js(f"{PILL}.textContent") == "here", "the pill stays during the check"


def test_pill_words_are_text_not_html(browser, base):
    c = Card(browser, base, {**DICT, "waiting": "<img src=x onerror=alert(1)> & co"})
    assert c.js("document.querySelectorAll('#line img').length") == 0
    assert c.js(f"{PILL}.textContent") == "<img src=x onerror=alert(1)> & co"


def test_arabic_pill_follows_right_to_left(browser, base):
    c = Card(browser, base, {**DICT, "typed": "مرحبا كيف", "waiting": "حالك"}, lang="ar")
    assert c.js("document.documentElement.dir") == "rtl"
    t = c.js("document.getElementById('typed').getBoundingClientRect().left")
    x, w = pill_box(c)
    assert w > 0 and x + w <= t + 0.5, "the pill is left of the typed words in Arabic"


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
