"""Conversation takeover card ("Knock") UI tests: src/ui/convo.html with a stubbed __TAURI__.

Run: python tests/ui/test_convo.py   (screenshots go to results/ui/)
"""
import json
import pathlib
import re
import sys

from playwright.sync_api import sync_playwright

sys.path.insert(0, str(pathlib.Path(__file__).parent))
from test_bubble import OPEN, OUT, STUB, serve, take_violations, wait_for  # noqa: E402

ASK = {"id": 3, "app": "whatsapp", "name": "Sara", "first": "hey! are you free tonight?"}


class Card:
    def __init__(self, browser, base, lang="en", scene=None, dark=False):
        OPEN.append(self)
        self.page = browser.new_page(viewport={"width": 320, "height": 390}, device_scale_factor=2, color_scheme="dark" if dark else "light")
        self.errors = []
        self.page.on("pageerror", lambda e: self.errors.append(str(e)))
        res = {"get_settings": {"ui_lang": lang}, "convo_scene": scene}
        self.page.add_init_script(STUB % json.dumps(res))
        self.page.goto(f"{base}/convo.html")
        self.page.wait_for_selector("body[data-ready]")

    def calls(self, cmd):
        return [a for c, a in self.page.evaluate("__calls") if c == cmd]

    def emit(self, name, payload):
        self.page.evaluate(f"__emit({json.dumps(name)}, {json.dumps(payload)})")


def test_someone_writes_and_the_card_knocks_with_their_message(browser, base):
    c = Card(browser, base)
    assert not c.page.is_visible("#card") and not c.page.is_visible("#pill")
    c.emit("convo://ask", ASK)
    c.page.wait_for_selector("#card.in")
    assert c.page.inner_text("#who-name") == "Sara wrote to you"
    assert c.page.inner_text("#who-app") == "WhatsApp · just now"
    assert c.page.inner_text("#first-words") == ASK["first"]
    assert c.page.get_attribute("#av", "data-app") == "whatsapp"
    assert c.page.inner_text("#initial") == "S"
    assert [c.page.inner_text("#mine"), c.page.inner_text("#teko")] == ["I'll answer", "Let Teko reply"]
    c.page.wait_for_timeout(1900)
    c.page.screenshot(path=str(OUT / "90-convo-knock.png"))
    c.page.click("#teko")
    assert c.calls("convo_answer") == [{"id": 3, "yes": True}]
    wait_for(c.page, "document.getElementById('card').hidden")


def test_i_will_answer_says_no_and_the_phone_answer_hides_it(browser, base):
    c = Card(browser, base)
    c.emit("convo://ask", ASK)
    c.page.click("#mine")
    assert c.calls("convo_answer") == [{"id": 3, "yes": False}]
    c.emit("convo://ask", {**ASK, "id": 4})
    c.page.wait_for_selector("#card.in")
    c.emit("convo://settled", {"id": 99})
    c.page.wait_for_timeout(300)
    assert c.page.is_visible("#card"), "another request's answer leaves it"
    c.emit("convo://settled", {"id": 4})
    wait_for(c.page, "document.getElementById('card').hidden")
    assert len(c.calls("convo_answer")) == 1, "an answer from the phone sends nothing more"


def test_the_person_types_the_reply_and_teko_sends_it(browser, base):
    c = Card(browser, base)
    c.emit("convo://ask", ASK)
    c.page.wait_for_selector("#card.in")
    assert c.page.is_disabled("#send"), "nothing to send yet"
    assert c.page.get_attribute("#reply", "placeholder") == "Or write the reply yourself…"
    c.page.click("#reply")
    assert c.calls("convo_focus") == [{"on": True}], "the card takes the keyboard only now"
    c.page.keyboard.type("yes! after 8")
    c.page.wait_for_timeout(1700)
    c.page.screenshot(path=str(OUT / "92-convo-reply.png"))
    c.page.keyboard.press("Enter")
    assert c.calls("convo_reply") == [{"id": 3, "words": "yes! after 8"}]
    assert c.calls("convo_answer") == []
    wait_for(c.page, "document.getElementById('card').hidden")
    assert {"on": False} in c.calls("convo_focus"), "and gives it back"
    c.emit("convo://ask", {**ASK, "id": 6})
    c.page.wait_for_selector("#card.in")
    assert c.page.input_value("#reply") == "" and c.page.is_disabled("#send")


def test_teko_needs_the_persons_word_mid_conversation(browser, base):
    c = Card(browser, base)
    c.emit("convo://ask", {**ASK, "id": 5, "first": "can you come friday at 8?", "ask": "Sara asks if you can come Friday at 8. Answer her yourself or tell Teko on your phone."})
    c.page.wait_for_selector("#card.in")
    assert c.page.inner_text("#who-name") == "Sara"
    assert c.page.is_visible("#ask")
    assert [c.page.inner_text("#mine"), c.page.inner_text("#teko")] == ["Later", "Open the chat"]


def test_a_draft_waits_in_the_box_for_send(browser, base):
    c = Card(browser, base)
    c.emit("convo://ask", {**ASK, "id": 7, "draft": "sure, see you at 8!"})
    c.page.wait_for_selector("#card.in")
    assert c.page.inner_text("#who-name") == "Sara"
    assert c.page.inner_text("#ask") == "Teko would send this. Change it or tap Send."
    assert c.page.input_value("#reply") == "sure, see you at 8!" and not c.page.is_disabled("#send")
    c.page.wait_for_timeout(600)
    c.page.screenshot(path=str(OUT / "92b-convo-draft.png"))
    c.page.click("#reply")
    c.page.keyboard.press("End")
    c.page.keyboard.type(" :)")
    c.page.keyboard.press("Enter")
    assert c.calls("convo_reply") == [{"id": 7, "words": "sure, see you at 8! :)"}], "edited, then sent"


def test_the_pill_names_the_chats_teko_holds_and_stops_them(browser, base):
    c = Card(browser, base, scene={"ask": None, "active": [{"name": "Sara"}]})
    assert c.page.inner_text("#pill") == "Teko is talking with Sara"
    c.emit("convo://pill", [{"name": "Sara"}, {"name": "Mehdi"}])
    assert c.page.inner_text("#pill") == "Teko is talking in 2 chats"
    c.page.click("#pill")
    assert c.calls("convo_stop_all") == [None]
    c.emit("convo://pill", [])
    assert not c.page.is_visible("#pill")


def test_a_request_waiting_when_the_page_loads_shows_at_once(browser, base):
    c = Card(browser, base, scene={"ask": ASK, "active": []})
    c.page.wait_for_selector("#card.in")
    assert c.page.inner_text("#who-name") == "Sara wrote to you"


def test_every_language_and_dark(browser, base):
    for lang in ["fr", "es", "de", "ar"]:
        c = Card(browser, base, lang, scene={"ask": {**ASK, "first": "x" * 120}, "active": [{"name": "Sara"}]})
        body = c.page.inner_text("body")
        assert not re.findall(r"convo\.[a-z_]+", body), (lang, body)
        assert c.page.evaluate("document.documentElement.scrollWidth <= document.documentElement.clientWidth"), lang
    c = Card(browser, base, scene={"ask": ASK, "active": []}, dark=True)
    c.page.wait_for_timeout(1900)
    c.page.screenshot(path=str(OUT / "90-convo-knock-dark.png"))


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
