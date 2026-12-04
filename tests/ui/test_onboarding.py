"""Onboarding window UI tests: src/ui/onboarding.html with a stubbed window.__TAURI__.

Run: python tests/ui/test_onboarding.py   (screenshots go to results/ui/)
"""
import json
import pathlib
import re
import sys

from playwright.sync_api import sync_playwright

sys.path.insert(0, str(pathlib.Path(__file__).parent))
from test_bubble import FIXED, OPEN, OUT, SELECTION, STUB, diff_segs, serve, take_violations, wait_for  # noqa: E402

DEFAULTS = {
    "dock": "bottom_right", "show_pebble": True, "shortcut": "Ctrl+Alt+Space",
    "provider": "gemini", "model": "", "ui_lang": "en", "onboarded": False,
    "command_shortcut": "Ctrl+Alt+G", "find_shortcut": "Ctrl+Alt+F", "chat_shortcut": "Alt+Q",
}

# save_settings echoes what it was given, like the real command.
ECHO = """
const inner = window.__TAURI__.core.invoke;
window.__TAURI__.core.invoke = (cmd, args) => {
  if (cmd === 'save_settings') { __calls.push([cmd, args]); return Promise.resolve(args.new); }
  return inner(cmd, args);
};
"""


class Onboarding:
    def __init__(self, browser, base, **responses):
        OPEN.append(self)
        self.page = browser.new_page(viewport={"width": 640, "height": 580}, device_scale_factor=2)
        self.errors = []
        self.page.on("pageerror", lambda e: self.errors.append(str(e)))
        res = {"get_settings": DEFAULTS, "has_key": False}
        res.update(responses)
        self.page.add_init_script(STUB % json.dumps(res))
        self.page.add_init_script(ECHO)
        self.page.goto(f"{base}/onboarding.html")
        self.page.wait_for_selector("body[data-ready]")

    def calls(self, cmd):
        return [a for c, a in self.page.evaluate("__calls") if c == cmd]

    def emit(self, name, payload):
        self.page.evaluate("([n, p]) => __emit(n, p)", [name, payload])

    def shown(self):
        return self.page.evaluate("[...document.querySelectorAll('.step')].filter(s => !s.hidden).map(s => s.id)")

    def next(self):
        self.page.click(".step:not([hidden]) [data-next]")

    def shot(self, name):
        self.page.wait_for_timeout(150)
        self.page.screenshot(path=str(OUT / name))

    def text(self, sel):
        return self.page.inner_text(sel)

    def visible(self, sel):
        return self.page.is_visible(sel)

    def goto_step(self, name):
        """Walks the real buttons up to `name`."""
        order = ["hello", "lang", "key", "mic", "practice"]
        for _ in range(order.index(name)):
            self.next()


def no_raw_keys(o):
    raw = re.findall(r"\b[a-z]+\.[a-z_]+\b", o.page.inner_text("body"))
    assert not raw, f"untranslated keys: {raw}"


def test_flow_order_and_dots(browser, base):
    o = Onboarding(browser, base)
    assert o.shown() == ["hello"]
    assert o.page.locator("#dots i").count() == 7
    no_raw_keys(o)
    o.shot("30-onboarding-hello.png")
    o.next()
    assert o.shown() == ["lang"]
    o.next()
    assert o.shown() == ["key-step"]
    o.page.click("#key-skip")
    assert o.shown() == ["mic"]
    o.page.click("#mic-skip")
    assert o.shown() == ["practice"]


def test_language_saves_at_once_and_flips_rtl(browser, base):
    o = Onboarding(browser, base)
    o.next()
    o.page.click('[data-lang="ar"]')
    wait_for(o.page, "document.documentElement.dir === 'rtl'")
    assert o.calls("save_settings")[-1]["new"]["ui_lang"] == "ar"
    assert o.page.get_attribute('[data-lang="ar"]', "aria-pressed") == "true"
    o.shot("31-onboarding-language.png")


def test_key_step_opens_ai_studio_and_validates_before_moving_on(browser, base):
    o = Onboarding(browser, base)
    o.goto_step("key")
    o.page.click("#get-key")
    assert o.calls("open_target")[-1] == {"kind": "aistudio"}
    o.page.fill("#key", " AIza-live ")
    o.page.click("#key-save")
    wait_for(o.page, "document.getElementById('mic').hidden === false")
    assert o.calls("validate_key")[-1] == {"provider": "gemini", "key": "AIza-live"}
    assert o.page.input_value("#key") == ""


def test_bad_key_stays_on_the_step_with_the_reason(browser, base):
    o = Onboarding(browser, base, validate_key={"reject": "Your AI key isn't working."})
    o.goto_step("key")
    o.page.fill("#key", "typo")
    o.page.click("#key-save")
    o.page.wait_for_selector("#key-msg.oops")
    assert o.text("#key-msg") == "Your AI key isn't working."
    assert o.shown() == ["key-step"]
    assert not o.page.is_disabled("#key-save")
    o.shot("32-onboarding-bad-key.png")


def test_mic_ok_and_failure(browser, base):
    ok = Onboarding(browser, base, check_pc={"ok": True, "detail": "x"})
    ok.goto_step("mic")
    ok.page.click("#mic-test")
    ok.page.wait_for_selector("#mic-msg.ok")
    assert ok.calls("check_pc")[-1] == {"name": "mic"}
    assert not ok.visible("#mic-open")

    bad = Onboarding(browser, base, check_pc={"ok": False, "detail": "no mic"})
    bad.goto_step("mic")
    bad.page.click("#mic-test")
    bad.page.wait_for_selector("#mic-msg.oops")
    assert bad.visible("#mic-open")
    bad.page.click("#mic-open")
    assert bad.calls("open_target")[-1] == {"kind": "mic"}
    bad.shot("33-onboarding-mic-fail.png")


def test_practice_three_tasks_stream_diff_and_never_touch_other_apps(browser, base):
    o = Onboarding(browser, base)
    o.goto_step("practice")
    assert o.text("#task-count") == "Try 1 of 3"
    assert SELECTION in o.text("#sample")
    o.page.click("#task-run")
    run = o.calls("practice_run")[-1]
    assert run["action"] == {"kind": "run", "id": "fix"} and run["text"] == SELECTION
    o.emit("practice://delta", {"id": run["id"], "text": "Our meeting is moved "})
    assert o.text("#result") == "Our meeting is moved "
    o.emit("practice://delta", {"id": run["id"] + 99, "text": "stale"})
    assert "stale" not in o.text("#result")
    o.emit("practice://done", {"id": run["id"], "text": FIXED, "diff": diff_segs(SELECTION, FIXED)})
    assert o.page.locator("#result ins").all_inner_texts() == ["Thursday", "because", "can't", "Monday."]
    assert o.visible("#task-next")
    o.shot("34-onboarding-practice.png")

    o.page.click("#task-next")
    assert o.text("#task-count") == "Try 2 of 3"
    o.page.click("#task-run")
    run = o.calls("practice_run")[-1]
    assert run["action"] == {"kind": "run", "id": "rewrite"}
    o.emit("practice://done", {"id": run["id"], "text": "Rewritten.", "diff": diff_segs(SELECTION, FIXED)})
    o.page.click("#task-next")

    assert o.text("#task-count") == "Try 3 of 3" and o.visible("#question")
    o.page.click("#task-run")
    assert len(o.calls("practice_run")) == 2, "Ask with no question sends nothing"
    o.page.fill("#question", "what does moved mean?")
    o.page.press("#question", "Enter")
    run = o.calls("practice_run")[-1]
    assert run["action"] == {"kind": "ask", "question": "what does moved mean?"}
    o.emit("practice://done", {"id": run["id"], "text": "It means rescheduled.", "diff": None})
    o.page.click("#task-next")
    assert o.shown() == ["tour"]
    # The practice only ever uses these commands: nothing that captures, pastes or sends keys.
    used = {c for c, _ in o.page.evaluate("__calls")}
    assert used <= {"get_settings", "save_settings", "practice_run"}, used


def test_practice_without_key_shows_marked_examples(browser, base):
    o = Onboarding(browser, base, practice_run={"reject": "no_key"})
    o.goto_step("practice")
    o.page.click("#task-run")
    o.page.wait_for_selector("#example:not([hidden])")
    assert o.text("#result") == "Our meeting is moved to Thursday because the client can't come on Monday."
    assert "Example only" in o.text("#example")
    assert o.visible("#task-next")
    o.shot("35-onboarding-example.png")


def test_ai_error_is_shown_and_can_retry(browser, base):
    o = Onboarding(browser, base)
    o.goto_step("practice")
    o.page.click("#task-run")
    rid = o.calls("practice_run")[-1]["id"]
    o.emit("practice://error", {"id": rid, "message": "Can't reach the AI. Check your internet connection."})
    assert o.text("#practice-msg") == "Can't reach the AI. Check your internet connection."
    assert not o.page.is_disabled("#task-run") and not o.visible("#task-next")


def test_finish_calls_the_command_with_the_shortcut_shown(browser, base):
    o = Onboarding(browser, base)
    o.goto_step("practice")
    for _ in range(3):
        o.page.click("#task-run")
        if o.visible("#question") and not o.page.input_value("#question"):
            o.page.fill("#question", "q")
            o.page.click("#task-run")
        rid = o.calls("practice_run")[-1]["id"]
        o.emit("practice://done", {"id": rid, "text": "ok", "diff": None})
        o.page.click("#task-next")
    assert o.shown() == ["tour"]
    o.page.click("#tour-skip")
    assert "Ctrl+Alt+Space" in o.text("#done-body")
    no_raw_keys(o)
    o.shot("36-onboarding-done.png")
    o.page.click("#finish")
    assert len(o.calls("finish_onboarding")) == 1


def test_the_tour_shows_each_shortcut_and_tries_finder(browser, base):
    o = Onboarding(browser, base, practice_run={"reject": "no_key"})
    o.goto_step("practice")
    for _ in range(3):
        if o.visible("#question"):
            o.page.fill("#question", "q")
        o.page.click("#task-run")
        o.page.click("#task-next")
    assert o.shown() == ["tour"]
    titles, keys = [], []
    for i in range(4):
        titles.append(o.text("#tour-title"))
        keys.append(o.page.locator("#tour-keys kbd").all_inner_texts())
        if i == 2:
            assert o.visible("#tour-try")
            o.page.click("#tour-try")
            assert len(o.calls("finder_open")) == 1
        else:
            assert not o.visible("#tour-try")
        no_raw_keys(o)
        if i == 0:
            o.shot("37-onboarding-tour.png")
        o.page.click("#tour-next")
    assert titles == ["Say what you want done", "Fix or ask about any text", "Find any file by describing it", "Chat from anywhere"]
    assert keys[1] == ["Ctrl", "Alt", "Space"] and keys[3] == ["Alt", "Q"]
    assert o.shown() == ["done"]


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
                errs = [e for o in OPEN for e in o.errors]
                errs += take_violations()
                assert not errs, f"page errors: {errs}"
                print(f"ok   {fn.__name__}")
            except Exception as e:  # noqa: BLE001 - report every test, then fail the run
                failed += 1
                print(f"FAIL {fn.__name__}: {e!r}")
            for o in OPEN:
                o.page.close()
        browser.close()
    srv.shutdown()
    print(f"{len(tests) - failed} passed, {failed} failed")
    sys.exit(1 if failed else 0)


if __name__ == "__main__":
    main()
