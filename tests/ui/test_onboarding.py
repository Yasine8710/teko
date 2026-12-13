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

    def shot(self, name):
        self.page.wait_for_timeout(500)
        self.page.screenshot(path=str(OUT / name))

    def text(self, sel):
        return self.page.inner_text(sel)

    def visible(self, sel):
        return self.page.is_visible(sel)

    def task(self, name):
        self.page.click(f'.node[data-task="{name}"]')
        self.page.wait_for_selector(f'[data-panel="{name}"]:not([hidden])')

    def sub(self, name):
        return self.text(f'.node[data-task="{name}"] .sub')

    def wait_closed(self):
        self.page.wait_for_selector("#sheet", state="hidden")

    def is_ok(self, name):
        return self.page.evaluate(f"document.querySelector('.node[data-task=\"{name}\"]').classList.contains('ok')")


def no_raw_keys(o):
    raw = re.findall(r"\b[a-z]+\.[a-z_]+\b", o.page.inner_text("body"))
    assert not raw, f"untranslated keys: {raw}"


def test_the_halo_opens_with_four_tasks_and_kumo_asks_for_the_key_first(browser, base):
    o = Onboarding(browser, base)
    assert o.page.locator(".node").count() == 4
    assert o.text("#count") == "0 of 4"
    assert "Start with the AI key" in o.text("#say")
    assert o.sub("key") == "Needed" and o.sub("mic") == "Optional"
    assert "pulse" in o.page.get_attribute('.node[data-task="key"]', "class")
    assert o.text("#finish") == "Start with sample answers"
    assert not o.visible("#sheet")
    no_raw_keys(o)
    o.shot("30-onboarding-halo.png")
    o.page.hover('.node[data-task="mic"]')
    assert o.text("#say") == "Hold the shortcut and just talk to me."


def test_number_keys_open_a_task_and_escape_closes_it(browser, base):
    o = Onboarding(browser, base)
    o.page.keyboard.press("2")
    o.page.wait_for_selector('[data-panel="key"]:not([hidden])')
    assert o.text("#sheet-title") == "Connect your AI"
    assert o.page.evaluate("document.activeElement.id") == "key"
    assert o.page.evaluate("document.getElementById('ring').inert")
    o.page.keyboard.press("Escape")
    o.wait_closed()
    assert o.page.evaluate("document.activeElement.dataset.task") == "key"
    o.page.keyboard.press("4")
    assert o.visible('[data-panel="try"]')
    o.page.click("#close")
    o.wait_closed()


def test_language_saves_at_once_flips_rtl_and_fills_its_part(browser, base):
    o = Onboarding(browser, base)
    o.task("lang")
    o.page.click('[data-lang="ar"]')
    wait_for(o.page, "document.documentElement.dir === 'rtl'")
    assert o.calls("save_settings")[-1]["new"]["ui_lang"] == "ar"
    assert o.page.get_attribute('[data-lang="ar"]', "aria-pressed") == "true"
    o.wait_closed()
    assert o.is_ok("lang") and o.sub("lang") == "العربية"
    assert o.text("#count") == "1 من 4"
    no_raw_keys(o)
    o.shot("31-onboarding-language.png")


def test_right_to_left_mirrors_the_halo_so_task_1_starts_on_the_right(browser, base):
    o = Onboarding(browser, base)
    center = lambda sel: o.page.evaluate(f"(() => {{ const r = document.querySelector('{sel}').getBoundingClientRect(); return r.left + r.width / 2; }})()")
    assert center('.node[data-task="lang"]') < 320 < center('.node[data-task="key"]')
    o.task("lang")
    o.page.click('[data-lang="ar"]')
    o.wait_closed()
    o.page.wait_for_timeout(300)
    assert center('.node[data-task="lang"]') > 320 > center('.node[data-task="key"]')
    assert center('.node[data-task="try"]') > 320 > center('.node[data-task="mic"]')
    o.page.hover('.node[data-task="key"]')
    assert o.page.evaluate("document.getElementById('eyes').style.transform").startswith("translate(-")
    o.shot("31-onboarding-rtl.png")


def test_key_opens_ai_studio_checks_and_saves(browser, base):
    o = Onboarding(browser, base)
    o.task("key")
    o.page.click("#get-key")
    assert o.calls("open_target")[-1] == {"kind": "aistudio"}
    o.page.fill("#key", " AIza-live ")
    o.page.click("#key-check")
    o.page.wait_for_selector("#key-msg.ok")
    assert o.calls("validate_key")[-1] == {"provider": "gemini", "key": "AIza-live"}
    assert o.page.input_value("#key") == ""
    o.wait_closed()
    assert o.is_ok("key")
    assert o.text("#finish") == "Start using Teko" and "primary" in o.page.get_attribute("#finish", "class")


def test_a_pasted_key_checks_itself(browser, base):
    o = Onboarding(browser, base)
    o.task("key")
    o.page.evaluate("""() => {
      const k = document.getElementById('key');
      k.value = 'AIza-pasted';
      k.dispatchEvent(new InputEvent('input', { inputType: 'insertFromPaste', bubbles: true }));
    }""")
    o.page.wait_for_selector("#key-msg.ok")
    assert o.calls("validate_key")[-1]["key"] == "AIza-pasted"


def test_bad_key_stays_open_with_the_reason(browser, base):
    o = Onboarding(browser, base, validate_key={"reject": "Your AI key isn't working."})
    o.task("key")
    o.page.fill("#key", "typo")
    o.page.press("#key", "Enter")
    o.page.wait_for_selector("#key-msg.oops")
    assert o.text("#key-msg") == "Your AI key isn't working."
    assert o.page.get_attribute("#key", "class") == "bad"
    assert o.visible("#sheet") and not o.is_ok("key")
    assert not o.page.is_disabled("#key-check")
    o.shot("32-onboarding-bad-key.png")
    o.page.type("#key", "x")
    assert o.page.get_attribute("#key", "class") == ""


def test_mic_ok_fail_and_no_mic(browser, base):
    ok = Onboarding(browser, base, check_pc={"ok": True, "detail": "x"})
    ok.task("mic")
    ok.page.click("#mic-test")
    assert "talk" in ok.page.get_attribute("#kumo", "class")
    ok.page.wait_for_selector("#mic-msg.ok")
    assert ok.calls("check_pc")[-1] == {"name": "mic"}
    assert not ok.visible("#mic-open")
    ok.wait_closed()
    assert ok.is_ok("mic")

    bad = Onboarding(browser, base, check_pc={"ok": False, "detail": "no mic"})
    bad.task("mic")
    bad.page.click("#mic-test")
    bad.page.wait_for_selector("#mic-msg.oops")
    assert bad.visible("#mic-open") and not bad.is_ok("mic")
    bad.page.click("#mic-open")
    assert bad.calls("open_target")[-1] == {"kind": "mic"}
    bad.shot("33-onboarding-mic-fail.png")
    bad.page.click("#mic-none")
    bad.wait_closed()
    assert bad.sub("mic") == "Skipped" and not bad.is_ok("mic")


def test_first_try_streams_a_diff_and_never_touches_other_apps(browser, base):
    o = Onboarding(browser, base)
    o.task("try")
    assert SELECTION in o.text("#result")
    assert o.page.locator("#try-keys kbd").all_inner_texts() == ["Ctrl", "Alt", "Space"]
    o.page.click('[data-act="fix"]')
    run = o.calls("practice_run")[-1]
    assert run["action"] == {"kind": "run", "id": "fix"} and run["text"] == SELECTION
    o.emit("practice://delta", {"id": run["id"], "text": "Our meeting is moved "})
    assert o.text("#result") == "Our meeting is moved "
    o.emit("practice://delta", {"id": run["id"] + 99, "text": "stale"})
    assert "stale" not in o.text("#result")
    o.emit("practice://done", {"id": run["id"], "text": FIXED, "diff": diff_segs(SELECTION, FIXED)})
    assert o.page.locator("#result ins").all_inner_texts() == ["Thursday", "because", "can't", "Monday."]
    o.shot("34-onboarding-try.png")
    o.wait_closed()
    assert o.is_ok("try")
    o.task("try")
    o.page.click('[data-act="translate"]')
    assert o.calls("practice_run")[-1]["action"] == {"kind": "run", "id": "translate", "target_lang": "French"}
    used = {c for c, _ in o.page.evaluate("__calls")}
    assert used <= {"get_settings", "has_key", "save_settings", "practice_run"}, used


def test_first_try_without_key_shows_marked_examples(browser, base):
    o = Onboarding(browser, base, practice_run={"reject": "no_key"})
    o.task("try")
    o.page.click('[data-act="rewrite"]')
    o.page.wait_for_selector("#try-msg:has-text('Example only')")
    assert o.text("#result") == "The client can't make Monday, so we've moved our meeting to Thursday."
    o.page.click('[data-act="translate"]')
    assert o.text("#result").startswith("Notre réunion")
    o.shot("35-onboarding-example.png")


def test_ai_error_is_shown_and_can_retry(browser, base):
    o = Onboarding(browser, base)
    o.task("try")
    o.page.click('[data-act="fix"]')
    rid = o.calls("practice_run")[-1]["id"]
    o.emit("practice://error", {"id": rid, "message": "Can't reach the AI. Check your internet connection."})
    assert o.text("#try-msg") == "Can't reach the AI. Check your internet connection."
    assert not o.page.is_disabled('[data-act="fix"]') and not o.is_ok("try")


def test_a_saved_key_counts_when_replayed_from_settings(browser, base):
    o = Onboarding(browser, base, has_key=True)
    assert o.is_ok("key") and o.text("#count") == "1 of 4"
    assert o.calls("has_key")[-1] == {"provider": "gemini"}
    assert o.text("#finish") == "Start using Teko"


def test_a_full_halo_celebrates_and_finish_calls_the_command(browser, base):
    o = Onboarding(browser, base, has_key=True, check_pc={"ok": True, "detail": "x"}, practice_run={"reject": "no_key"})
    o.task("lang")
    o.page.click('[data-lang="en"]')
    o.wait_closed()
    o.task("mic")
    o.page.click("#mic-test")
    o.wait_closed()
    o.task("try")
    o.page.click('[data-act="fix"]')
    o.wait_closed()
    wait_for(o.page, "document.body.classList.contains('finale')")
    assert o.text("#count") == "All set"
    assert "Ctrl+Alt+Space" in o.text("#say")
    no_raw_keys(o)
    o.shot("36-onboarding-done.png")
    o.page.click("#finish")
    assert len(o.calls("finish_onboarding")) == 1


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
