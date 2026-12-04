"""Brook page tests: src/ui/brook.html with a stubbed window.__TAURI__.

Run: python tests/ui/test_brook.py   (screenshots go to results/ui/)
"""
import json
import pathlib
import sys

from playwright.sync_api import sync_playwright

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parent))
from test_bubble import BACKDROP, OPEN, OUT, STUB, serve, take_violations, wait_for  # noqa: E402


def job(id, name, state="run", percent=40.0, total=6_000_000_000, speed=12_000_000.0, conns=8, **kw):
    return {"id": id, "name": name, "state": state, "error": "", "percent": percent, "total": total,
            "done": int(total * percent / 100), "speed": speed, "conns": conns, "note": "", **kw}


class Brook:
    def __init__(self, browser, base, jobs=None):
        OPEN.append(self)
        self.page = browser.new_page(viewport={"width": 300, "height": 520}, device_scale_factor=2)
        self.errors = []
        self.page.on("pageerror", lambda e: self.errors.append(str(e)))
        res = {"get_settings": {"ui_lang": "en"}, "brook_state": jobs or [], "brook_resize": None, "brook_add": None}
        self.page.add_init_script(STUB % json.dumps(res))
        self.page.goto(f"{base}/brook.html")
        self.page.evaluate("css => { const s = new CSSStyleSheet(); s.replaceSync(css); document.adoptedStyleSheets = [...document.adoptedStyleSheets, s]; }", BACKDROP)
        self.page.wait_for_selector("#badge", state="attached")
        self.page.wait_for_timeout(250)

    def push(self, jobs):
        self.page.evaluate("j => __emit('brook://state', j)", jobs)
        self.page.wait_for_timeout(80)

    def calls(self, cmd):
        return [a for c, a in self.page.evaluate("__calls") if c == cmd]

    def open(self):
        self.page.click("#badge")
        self.page.wait_for_selector("#card", state="visible")
        self.page.wait_for_timeout(500)

    def shot(self, name):
        self.page.wait_for_timeout(600)
        self.page.screenshot(path=str(OUT / name))


def test_badge_shows_total_speed_and_ring(browser, base):
    b = Brook(browser, base)
    assert b.page.inner_text("#tag") == "Brook"
    b.push([job(1, "ubuntu.iso", percent=50, speed=12_000_000), job(2, "game.zip", percent=30, speed=8_000_000)])
    assert b.page.inner_text("#tag") == "20.0 MB/s"
    dash = b.page.evaluate("document.getElementById('arc').style.strokeDasharray")
    assert dash.startswith("95.5"), dash  # 40% of 2*pi*38
    assert b.page.get_attribute("#badge", "data-mood") == "thinking"


def test_card_opens_resizes_and_lists_downloads(browser, base):
    b = Brook(browser, base, [job(1, "ubuntu-26.04-desktop-amd64.iso", percent=45)])
    assert b.page.is_hidden("#card")
    b.open()
    sizes = b.calls("brook_resize")
    assert sizes and sizes[-1]["open"] is True and sizes[-1]["w"] == 290
    assert "ubuntu-26.04" in b.page.inner_text(".row b")
    assert "8 parts" in b.page.inner_text(".row .t")
    assert b.page.inner_text(".row .st") == "12.0 MB/s"
    b.shot("brook_open.png")
    b.page.click("#badge")
    b.page.wait_for_selector("#card", state="hidden")
    assert b.calls("brook_resize")[-1]["open"] is False


def test_row_buttons_send_the_right_commands(browser, base):
    b = Brook(browser, base, [job(7, "a.zip")])
    b.open()
    b.page.click('.row button[title="Pause"]')
    assert b.calls("brook_pause") == [{"id": 7}]
    b.push([job(7, "a.zip", state="paused")])
    b.page.click('.row button[title="Resume"]')
    assert b.calls("brook_resume") == [{"id": 7}]
    b.page.click('.row button[title="Cancel"]')
    assert b.calls("brook_cancel") == [{"id": 7}]
    b.push([job(7, "a.zip", state="done", percent=100, speed=0)])
    b.page.click('.row button[title="Show in folder"]')
    assert b.calls("brook_reveal") == [{"id": 7}]
    assert b.page.inner_text("#tag") == "Done"
    assert b.page.get_attribute("#badge", "data-mood") == "happy"


def test_offer_asks_and_accepts(browser, base):
    b = Brook(browser, base, [job(3, "big.iso", state="offer", percent=0, total=0, speed=0, conns=0)])
    assert b.page.inner_text("#tag") == "Download?"
    b.open()
    assert b.page.inner_text(".row .t") == "Download this file?"
    b.page.click(".row .txt")
    assert b.calls("brook_accept") == [{"id": 3}]
    b.shot("brook_offer.png")


def test_tonight_queues_and_a_checked_file_says_so(browser, base):
    b = Brook(browser, base, [job(3, "big.iso", state="offer", percent=0, total=0, speed=0, conns=0)])
    b.open()
    b.page.click(".row .txt >> text=Tonight")
    assert b.calls("brook_later") == [{"id": 3}]
    b.push([
        job(3, "big.iso", state="queued", percent=0, total=0, speed=0, conns=0, starts=1767232800),
        job(4, "app.zip", state="done", percent=100, speed=0, conns=0, checked="ok"),
        job(5, "bad.zip", state="done", percent=100, speed=0, conns=0, checked="bad"),
    ])
    lines = b.page.locator(".row .t").all_inner_texts()
    assert lines[0].startswith("Starts at ")
    assert lines[1].endswith("checksum OK") and lines[2].endswith("checksum does not match")
    b.page.locator(".row").nth(0).locator("button").nth(0).click()
    assert b.calls("brook_accept") == [{"id": 3}]
    b.shot("brook_queued.png")


def test_paste_a_link_starts_a_download_and_bad_links_say_why(browser, base):
    b = Brook(browser, base)
    b.open()
    b.page.fill("#url", "https://example.com/file.zip")
    b.page.keyboard.press("Enter")
    wait_for(b.page, "__calls.some(c => c[0] === 'brook_add')")
    assert b.calls("brook_add") == [{"url": "https://example.com/file.zip"}]
    assert b.page.input_value("#url") == ""
    b.page.evaluate("__responses.brook_add = { reject: 'That is not a link' }")
    b.page.fill("#url", "nope")
    b.page.keyboard.press("Enter")
    wait_for(b.page, "document.getElementById('err').textContent.length > 0")
    assert b.page.inner_text("#err") == "That is not a link"
    assert b.page.input_value("#url") == "nope"


def test_failed_download_shows_the_reason_and_can_resume(browser, base):
    b = Brook(browser, base, [job(9, "x.bin", state="failed", error="not enough disk space (5 GB needed, 1 GB free)", speed=0)])
    assert b.page.inner_text("#tag") == "Stopped"
    assert b.page.get_attribute("#badge", "data-mood") == "oops"
    b.open()
    assert "not enough disk space" in b.page.inner_text(".row .t")
    b.page.click('.row button[title="Resume"]')
    assert b.calls("brook_resume") == [{"id": 9}]


def test_shortcut_opens_the_card_with_the_link_field_ready_and_closes_empty_badge(browser, base):
    b = Brook(browser, base)
    b.page.evaluate("__emit('brook://open', null)")
    b.page.wait_for_selector("#card", state="visible")
    wait_for(b.page, "document.activeElement && document.activeElement.id === 'url'")
    b.page.evaluate("__emit('brook://close', null)")
    b.page.wait_for_selector("#card", state="hidden")
    wait_for(b.page, "__calls.some(c => c[0] === 'brook_close')")


def test_a_page_built_by_the_shortcut_opens_itself(browser, base):
    b = Brook(browser, base)
    assert b.page.is_hidden("#card")
    b2 = Brook.__new__(Brook)
    OPEN.append(b2)
    b2.page = browser.new_page(viewport={"width": 300, "height": 520})
    b2.errors = []
    b2.page.on("pageerror", lambda e: b2.errors.append(str(e)))
    res = {"get_settings": {"ui_lang": "en"}, "brook_state": [], "brook_resize": None, "brook_take_open": True}
    b2.page.add_init_script(STUB % json.dumps(res))
    b2.page.goto(f"{base}/brook.html")
    b2.page.wait_for_selector("#card", state="visible")


def test_escape_closes_the_card(browser, base):
    b = Brook(browser, base, [job(1, "a.zip")])
    b.open()
    b.page.keyboard.press("Escape")
    b.page.wait_for_selector("#card", state="hidden")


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
