"""Voice command card UI tests: src/ui/agent.html with a stubbed window.__TAURI__.

Run: python tests/ui/test_agent.py   (screenshots go to results/ui/)
"""
import json
import pathlib
import re
import sys

from playwright.sync_api import sync_playwright

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parent))
from test_bubble import BACKDROP, OPEN, OUT, STUB, serve, take_violations, wait_for  # noqa: E402

SIZE = (440, 500)


class Agent:
    def __init__(self, browser, base, log=None, **responses):
        OPEN.append(self)
        self.page = browser.new_page(viewport={"width": SIZE[0], "height": SIZE[1]}, device_scale_factor=2)
        self.errors = []
        self.page.on("pageerror", lambda e: self.errors.append(str(e)))
        res = {
            "get_settings": {"ui_lang": "en", "command_shortcut": "Ctrl+Alt+G"},
            "agent_place": {"x": 370, "y": 430},
            "agent_state": log or [],
        }
        res.update(responses)
        self.page.add_init_script(STUB % json.dumps(res))
        self.page.goto(f"{base}/agent.html")
        self.page.evaluate("css => { const s = new CSSStyleSheet(); s.replaceSync(css); document.adoptedStyleSheets = [...document.adoptedStyleSheets, s]; }", BACKDROP)
        self.page.wait_for_selector("#cmd")

    def emit(self, name, payload):
        self.page.evaluate("([n, p]) => __emit(n, p)", [f"agent://{name}", payload])

    def calls(self, cmd):
        return [a for c, a in self.page.evaluate("__calls") if c == cmd]

    def text(self, sel):
        return self.page.inner_text(sel)

    def visible(self, sel):
        return self.page.is_visible(sel)

    def shot(self, name):
        self.page.wait_for_timeout(500)
        self.page.screenshot(path=str(OUT / name))

    def listen(self):
        self.emit("state", {"state": "listening", "text": ""})
        self.page.wait_for_selector("#cmd.on")

    def plan(self, heard, steps):
        self.emit("plan", {"heard": heard, "steps": [{"text": s, "ask": a} for s, a in steps]})
        wait_for(self.page, f"document.querySelectorAll('.step.in').length === {len(steps)}")


def test_listening_opens_the_card_with_the_ring_and_asks_for_its_place(browser, base):
    a = Agent(browser, base)
    assert not a.page.evaluate("document.getElementById('cmd').classList.contains('on')")
    a.listen()
    assert a.text("#st") == "Listening"
    assert a.page.evaluate("document.getElementById('ring').classList.contains('on')")
    assert a.calls("agent_place"), "the window is sized and placed for this run"
    for i in range(5):
        a.emit("level", {"v": 0.1 + i * 0.05})
    a.page.wait_for_timeout(300)
    assert a.page.evaluate("document.getElementById('dot').classList.contains('pulse')")
    ring = a.page.evaluate("(() => { const r = document.getElementById('ring').style; return [r.left, r.top]; })()")
    assert ring == ["370px", "430px"], "the ring sits on Pebble"
    a.shot("90-agent-listening.png")


def test_the_plan_appears_step_by_step_and_each_step_ticks_done(browser, base):
    a = Agent(browser, base)
    a.listen()
    a.emit("state", {"state": "thinking", "text": ""})
    assert a.text("#st") == "Working it out"
    assert not a.page.evaluate("document.getElementById('ring').classList.contains('on')"), "the ring rests once you stop talking"
    a.plan("Set the volume to thirty and open Spotify", [("Volume to 30%", False), ("Open Spotify", False)])
    assert a.text("#said") == "Set the volume to thirty and open Spotify"
    assert a.page.locator("#steps .step span:nth-child(2)").all_inner_texts() == ["Volume to 30%", "Open Spotify"]
    a.emit("state", {"state": "working", "text": ""})
    a.emit("step", {"i": 0, "state": "run"})
    assert "run" in a.page.get_attribute("#steps .step:nth-child(1)", "class")
    a.emit("step", {"i": 0, "state": "done", "how": "Volume 30%"})
    a.emit("step", {"i": 1, "state": "done", "how": "Opened Spotify"})
    assert a.page.locator("#steps .step.done").count() == 2
    assert a.page.locator("#steps .step .ic").all_inner_texts() == ["✓", "✓"]
    a.emit("result", {"ok": True, "text": "Done: volume 30%, opened spotify.", "undoable": True})
    assert a.text("#st") == "Done" and a.text("#rtext").startswith("Done:")
    assert a.visible("#undo") and a.text("#undo") == "Undo"
    a.shot("91-agent-done.png")
    a.page.click("#undo")
    assert len(a.calls("agent_undo")) == 1


def test_nothing_to_undo_means_no_undo_button(browser, base):
    a = Agent(browser, base)
    a.listen()
    a.plan("Open notepad", [("Open notepad", False)])
    a.emit("result", {"ok": True, "text": "Opened notepad", "undoable": False})
    assert a.visible("#result") and not a.visible("#undo")


def test_one_question_for_the_whole_plan_enter_says_yes_esc_says_no(browser, base):
    a = Agent(browser, base)
    a.listen()
    a.plan("Delete the old setup files", [("Move “setup” to the Recycle Bin", True)])
    a.emit("ask", {"items": [{"title": "Move 2 files to the Recycle Bin?", "detail": "setup-old.exe, archive-2023.zip. They go to the Recycle Bin."}]})
    assert a.visible("#ask") and a.text("#ask-title") == "Move 2 files to the Recycle Bin?"
    assert "archive-2023.zip" in a.text("#ask-detail")
    assert a.text("#st") == "Needs your OK"
    a.shot("92-agent-ask.png")
    a.page.keyboard.press("Enter")
    assert a.calls("agent_decide")[-1] == {"yes": True}
    a.page.keyboard.press("Escape")
    assert a.calls("agent_decide")[-1] == {"yes": False}, "Esc during the question means no"
    a.page.click("#yes")
    a.page.click("#no")
    assert [c["yes"] for c in a.calls("agent_decide")][-2:] == [True, False]
    assert a.calls("agent_cancel") == [], "Esc during the question is a no, not a cancel"


def test_esc_with_no_question_stops_the_command(browser, base):
    a = Agent(browser, base)
    a.listen()
    a.page.keyboard.press("Escape")
    assert len(a.calls("agent_cancel")) == 1
    a.page.keyboard.press("Enter")
    assert a.calls("agent_decide") == [], "Enter does nothing without a question"


def test_a_refusal_says_why_in_plain_words(browser, base):
    a = Agent(browser, base)
    a.listen()
    a.emit("state", {"state": "refused", "text": "I do not touch payments or banking pages."})
    assert a.text("#st") == "I can't do that"
    assert a.text("#said") == "I do not touch payments or banking pages."
    assert "bad" in a.page.get_attribute("#said", "class")
    assert a.page.locator("#steps .step").count() == 0
    a.shot("93-agent-refused.png")


def test_a_failure_shows_what_failed_and_what_was_already_done(browser, base):
    a = Agent(browser, base)
    a.listen()
    a.plan("Set the volume and click Save", [("Volume to 20%", False), ("Press “Save”", False)])
    a.emit("step", {"i": 0, "state": "done", "how": "Volume 20%"})
    a.emit("step", {"i": 1, "state": "fail", "how": "I couldn’t find “Save” in that window."})
    a.emit("result", {"ok": False, "text": "I couldn’t find “Save” in that window. Already done: volume 20%.", "undoable": True})
    assert a.text("#st") == "Couldn't finish"
    assert "bad" in a.page.get_attribute("#result", "class")
    assert a.page.locator("#steps .step.fail").count() == 1 and a.page.locator("#steps .step.done").count() == 1
    assert a.visible("#undo")


def test_notices_and_stops_are_short_and_close_the_ring(browser, base):
    a = Agent(browser, base)
    a.listen()
    a.emit("state", {"state": "notice", "text": "I didn't hear anything. Press the shortcut and try again."})
    assert a.text("#st") == "Heads up" and "didn't hear" in a.text("#said")
    assert not a.page.evaluate("document.getElementById('ring').classList.contains('on')")
    b = Agent(browser, base)
    b.listen()
    b.emit("state", {"state": "stopped", "text": "Stopped."})
    assert b.text("#st") == "Stopped" and b.text("#said") == "Stopped."


def test_a_page_that_loads_late_catches_up_from_the_log(browser, base):
    log = [
        ["agent://state", {"state": "listening", "text": ""}],
        ["agent://state", {"state": "thinking", "text": ""}],
        ["agent://plan", {"heard": "Mute the sound", "steps": [{"text": "Mute", "ask": False}]}],
        ["agent://step", {"i": 0, "state": "done", "how": "Muted"}],
        ["agent://result", {"ok": True, "text": "Muted", "undoable": True}],
    ]
    a = Agent(browser, base, log=log)
    wait_for(a.page, "document.querySelectorAll('.step.done').length === 1")
    assert a.text("#said") == "Mute the sound" and a.text("#st") == "Done" and a.visible("#undo")


def test_a_new_command_clears_the_old_one(browser, base):
    a = Agent(browser, base)
    a.listen()
    a.plan("First", [("Do the first thing", False)])
    a.emit("result", {"ok": True, "text": "Done.", "undoable": True})
    a.listen()
    assert a.page.locator("#steps .step").count() == 0 and a.text("#said") == "" and not a.visible("#result") and not a.visible("#undo")


def test_live_words_type_onto_the_card_while_the_person_speaks(browser, base):
    a = Agent(browser, base)
    a.listen()
    a.emit("partial", {"text": "Open"})
    wait_for(a.page, "document.querySelectorAll('#said .w').length === 1")
    a.page.evaluate("document.querySelector('#said .w').dataset.first = '1'")
    a.emit("partial", {"text": "open Spotify and then"})
    wait_for(a.page, "document.querySelectorAll('#said .w').length === 4")
    first = a.page.evaluate("(() => { const w = document.querySelector('#said .w'); return [w.textContent, w.dataset.first || '']; })()")
    assert first == ["open", "1"], "a word already shown stays and only takes the new capital"
    caret = a.page.evaluate("getComputedStyle(document.getElementById('said'), '::after').content")
    assert a.page.is_visible("#said.live") and caret != "none", "muted live words with a caret"
    a.emit("partial", {"text": "open Spotify and then turn the volume"})
    wait_for(a.page, "document.querySelectorAll('#said .w').length === 7")
    a.shot("agent-live-words.png")
    a.emit("state", {"state": "thinking", "text": ""})
    assert not a.page.is_visible("#said.live"), "the caret goes when listening ends"
    a.plan("Open Spotify and then turn the volume", [("Opens Spotify", False), ("Turns the volume down", False)])
    assert a.page.locator("#said .w").count() == 7, "same words: the typed ones stay"
    assert a.text("#said").strip() == "Open Spotify and then turn the volume"
    assert not a.errors, a.errors


def test_a_burst_of_live_words_flows_in_one_by_one(browser, base):
    a = Agent(browser, base)
    a.listen()
    count = "document.querySelectorAll('#said .w').length"
    a.page.evaluate(f"window.__n = []; const tick = () => {{ window.__n.push({count}); if (window.__n.length < 90) requestAnimationFrame(tick); }}; requestAnimationFrame(tick);")
    a.emit("partial", {"text": "open notepad then make a new folder"})
    wait_for(a.page, f"{count} === 7")
    n = a.page.evaluate("window.__n")
    grew = [b - x for x, b in zip(n, n[1:]) if b > x]
    assert max(grew) == 1, f"words must come one at a time, not in a burst: {n}"


def test_a_corrected_word_changes_in_place_without_retyping_the_rest(browser, base):
    a = Agent(browser, base)
    a.listen()
    a.emit("partial", {"text": "make a folder called project on my"})
    wait_for(a.page, "document.querySelectorAll('#said .w').length === 7")
    a.page.evaluate("document.querySelectorAll('#said .w').forEach((w, i) => w.dataset.i = i)")
    a.emit("partial", {"text": "make a folder called projects on my desktop"})
    wait_for(a.page, "document.querySelectorAll('#said .w').length === 8")
    ids = a.page.evaluate("[...document.querySelectorAll('#said .w')].map(w => w.dataset.i || '')")
    assert ids[:7] == [str(i) for i in range(7)], f"the words after the fix were typed again: {ids}"
    assert a.text("#said").split() == "make a folder called projects on my desktop".split()


def test_the_plan_corrects_live_words_and_late_ones_are_ignored(browser, base):
    a = Agent(browser, base)
    a.listen()
    a.emit("partial", {"text": "open spot if I"})
    wait_for(a.page, "document.querySelectorAll('#said .w').length === 4")
    a.emit("state", {"state": "thinking", "text": ""})
    a.emit("partial", {"text": "open spot if I and pause"})
    wait_for(a.page, "document.querySelectorAll('#said .w').length === 6")
    assert not a.page.is_visible("#said.live"), "words after listening still arrive, without the caret"
    a.plan("Open Spotify and pause", [("Opens Spotify", False)])
    assert a.text("#said").strip() == "Open Spotify and pause"
    a.emit("partial", {"text": "something late"})
    a.page.wait_for_timeout(200)
    assert a.text("#said").strip() == "Open Spotify and pause", "the plan's words win"
    a.listen()
    assert a.text("#said") == "" and not a.page.is_visible("#said.live")
    assert not a.errors, a.errors


def test_the_card_sits_above_pebble_and_inside_the_window(browser, base):
    a = Agent(browser, base)
    a.listen()
    a.plan("Tidy up", [("A", False), ("B", False), ("C", False), ("D", False)])
    a.page.wait_for_timeout(600)
    box = a.page.evaluate("(() => { const r = document.querySelector('.card').getBoundingClientRect(); return [r.top, r.bottom, r.left, r.right, innerWidth, innerHeight]; })()")
    top, bottom, left, right, w, h = box
    assert top >= 0 and left >= 0 and right <= w and bottom <= 430 - 60, f"card {box} must stay above Pebble at y=430"


def test_no_raw_translation_keys_and_the_policy_is_respected(browser, base):
    a = Agent(browser, base)
    a.listen()
    a.plan("x", [("y", True)])
    a.emit("ask", {"items": [{"title": "t", "detail": "d"}]})
    a.emit("result", {"ok": True, "text": "r", "undoable": True})
    body = a.page.inner_text("body")
    assert not re.findall(r"\b(agent|set)\.[a-z_.]+\b", body), body
    assert a.text("#again-key") == "Ctrl+Alt+G"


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
