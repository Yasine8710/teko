"""Settings window UI tests: src/ui/settings.html with a stubbed window.__TAURI__, headless msedge.

Run: python tests/ui/test_settings.py   (screenshots go to results/ui/)
"""
import json
import pathlib
import re
import sys

from playwright.sync_api import sync_playwright

sys.path.insert(0, str(pathlib.Path(__file__).parent))
from test_bubble import OPEN, OUT, STUB, serve  # noqa: E402

DEFAULTS = {
    "dock": "bottom_right", "show_pebble": True, "shortcut": "Ctrl+Shift+Space",
    "provider": "gemini", "model": "", "ui_lang": "en",
}
CHECKS = ["capture", "ocr", "mic", "speaker", "search", "provider", "internet"]

# save_settings echoes what it was given, like the real command, unless a response rejects it.
ECHO = """
const inner = window.__TAURI__.core.invoke;
window.__TAURI__.core.invoke = (cmd, args) => {
  if (cmd === 'save_settings' && __responses.save_settings === undefined) {
    __calls.push([cmd, args]);
    return Promise.resolve(args.new);
  }
  if (cmd === 'check_pc') {
    __calls.push([cmd, args]);
    const bad = (__responses.bad_checks || []).includes(args.name);
    return Promise.resolve({ ok: !bad, detail: bad ? 'Broken: ' + args.name : 'Fine: ' + args.name });
  }
  return inner(cmd, args);
};
"""


class Settings:
    def __init__(self, browser, base, settings=None, **responses):
        OPEN.append(self)
        self.page = browser.new_page(viewport={"width": 620, "height": 560}, device_scale_factor=2)
        self.errors = []
        self.page.on("pageerror", lambda e: self.errors.append(str(e)))
        res = {"get_settings": {**DEFAULTS, **(settings or {})}, "has_key": False}
        res.update(responses)
        self.page.add_init_script(STUB % json.dumps(res))
        self.page.add_init_script(ECHO)
        self.page.goto(f"{base}/settings.html")
        self.page.wait_for_selector("body[data-ready]")

    def calls(self, cmd):
        return [a for c, a in self.page.evaluate("__calls") if c == cmd]

    def tab(self, name):
        self.page.click(f'[data-tab="{name}"]')

    def shot(self, name):
        self.page.wait_for_timeout(150)
        self.page.screenshot(path=str(OUT / name))

    def text(self, sel):
        return self.page.inner_text(sel)

    def visible(self, sel):
        return self.page.is_visible(sel)


def no_raw_keys(s):
    raw = re.findall(r"\b[a-z]+\.[a-z_]+\b", s.page.inner_text("body"))
    assert not raw, f"untranslated keys: {raw}"


def test_five_tabs_and_general(browser, base):
    s = Settings(browser, base)
    assert s.page.locator("[data-tab]").all_inner_texts() == ["General", "AI", "Voice", "Pebble", "Privacy"]
    assert s.text("#shortcut") == "Ctrl+Shift+Space"
    assert s.page.input_value("#lang") == "en"
    no_raw_keys(s)
    s.shot("20-settings-general.png")
    for name in ["ai", "voice", "pebble", "privacy"]:
        s.tab(name)
        assert s.visible(f"#{name}") and not s.visible("#general")
        no_raw_keys(s)


def test_every_option_has_help_text(browser, base):
    s = Settings(browser, base)
    for name in ["general", "ai", "pebble", "privacy"]:
        s.tab(name)
        for row in s.page.locator(f"#{name} .row").all():
            assert row.locator(".help").inner_text().strip(), f"no help in {name}"


def test_dock_and_show_save_at_once(browser, base):
    s = Settings(browser, base)
    s.tab("pebble")
    s.page.select_option("#dock", "bottom_left")
    assert s.calls("save_settings")[-1]["new"]["dock"] == "bottom_left"
    assert s.text("#msg") == "Saved."
    s.page.uncheck("#show")
    assert s.calls("save_settings")[-1]["new"]["show_pebble"] is False
    s.shot("21-settings-pebble.png")


def test_shortcut_capture_saves_and_refusal_reverts(browser, base):
    s = Settings(browser, base)
    s.page.click("#shortcut")
    assert s.text("#shortcut") == "Press the keys…"
    s.page.keyboard.press("Control+Alt+K")
    assert s.calls("save_settings")[-1]["new"]["shortcut"] == "Ctrl+Alt+K"
    assert s.text("#shortcut") == "Ctrl+Alt+K"

    r = Settings(browser, base, save_settings={"reject": "Ctrl+Alt+K is used by another app. Pick another shortcut."})
    r.page.click("#shortcut")
    r.page.keyboard.press("Control+Alt+K")
    r.page.wait_for_selector(".msg.oops")
    assert "used by another app" in r.text("#msg")
    assert r.text("#shortcut") == "Ctrl+Shift+Space", "old shortcut stays on screen"
    r.shot("22-shortcut-taken.png")


def test_shortcut_needs_a_modifier_and_escape_cancels(browser, base):
    s = Settings(browser, base)
    s.page.click("#shortcut")
    s.page.keyboard.press("k")
    assert "Ctrl, Alt, Shift or Win" in s.text("#msg")
    assert s.calls("save_settings") == []
    s.page.keyboard.press("Escape")
    assert s.text("#shortcut") == "Ctrl+Shift+Space"


def test_language_switch_relabels(browser, base):
    s = Settings(browser, base)
    s.page.select_option("#lang", "fr")
    assert s.calls("save_settings")[-1]["new"]["ui_lang"] == "fr"
    assert s.page.evaluate("document.documentElement.lang") == "fr"


def test_key_row_and_ollama(browser, base):
    s = Settings(browser, base)
    s.tab("ai")
    assert "No key yet" in s.text("#key-help")
    s.page.fill("#key", "  AIza-test  ")
    s.page.click("#key-save")
    assert s.calls("set_key")[-1] == {"provider": "gemini", "key": "AIza-test"}
    assert s.page.input_value("#key") == "", "the key never stays in the field"
    s.shot("23-settings-ai.png")
    s.page.select_option("#provider", "ollama")
    assert s.calls("save_settings")[-1]["new"]["provider"] == "ollama"
    assert not s.visible("#key-row"), "Ollama needs no key"


def test_check_my_pc_runs_in_order_and_marks_failures(browser, base):
    s = Settings(browser, base, bad_checks=["mic"])
    s.page.click("#check-run")
    s.page.wait_for_function("document.querySelectorAll('#checks .check.ok, #checks .check.bad').length === 7")
    assert [c["name"] for c in s.calls("check_pc")] == CHECKS
    assert s.page.locator("#checks .check.bad .name").all_inner_texts() == ["Microphone"]
    assert "Broken: mic" in s.text("#checks .check.bad .detail")
    assert not s.page.is_disabled("#check-run"), "button comes back after the run"
    s.shot("24-check-my-pc.png")


def test_delete_key_in_privacy(browser, base):
    s = Settings(browser, base, has_key=True)
    s.tab("privacy")
    s.page.click("#key-delete")
    assert s.calls("delete_key")[-1] == {"provider": "gemini"}
    assert s.text("#msg") == "Key deleted."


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
                errs = [e for s in OPEN for e in s.errors]
                assert not errs, f"page errors: {errs}"
                print(f"ok   {fn.__name__}")
            except Exception as e:  # noqa: BLE001 - report every test, then fail the run
                failed += 1
                print(f"FAIL {fn.__name__}: {e!r}")
            for s in OPEN:
                s.page.close()
        browser.close()
    srv.shutdown()
    print(f"{len(tests) - failed} passed, {failed} failed")
    sys.exit(1 if failed else 0)


if __name__ == "__main__":
    main()
