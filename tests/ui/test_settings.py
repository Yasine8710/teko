"""Settings window UI tests: src/ui/settings.html with a stubbed window.__TAURI__, headless msedge.

Run: python tests/ui/test_settings.py   (screenshots go to results/ui/)
"""
import json
import pathlib
import re
import sys

from playwright.sync_api import sync_playwright

sys.path.insert(0, str(pathlib.Path(__file__).parent))
from test_bubble import LANG_FAKE, OPEN, OUT, STUB, serve, take_violations, wait_for  # noqa: E402

DEFAULTS = {
    "dock": "bottom_right", "show_pebble": True, "shortcut": "Ctrl+Alt+Space",
    "tts_voice": "", "tts_speed": 1.0, "read_answers": False, "read_along": True, "guide_enabled": True, "guide_voice": False, "guide_mode": "ask", "guide_style": "comet", "guide_text": "stream",
    "chat_shortcut": "Alt+Q", "speak_shortcut": "Ctrl+Alt+R", "translate_shortcut": "Ctrl+Alt+T", "command_shortcut": "Ctrl+Alt+G", "command_enabled": True, "find_shortcut": "Ctrl+Alt+F", "find_enabled": True, "dictate_shortcut": "Ctrl+Alt+M", "dictate_enabled": True, "highlight_shortcut": "Ctrl+Alt+P", "highlight_mouse": "off", "memory_enabled": True, "theme": "system", "actions": {"overrides": {}, "custom": []}, "brook_shortcut": "Ctrl+Alt+J", "brook_folder": "", "brook_connections": 8, "brook_limit_kbps": 0, "brook_watch_clipboard": False,
    "voice_engine": "provider", "provider_voice": "", "sfx_enabled": True, "sfx_volume": 60,
    "pebble_mascot": "kumo", "pebble_life": {"personality": "playful", "custom": [], "energy": 6},
    "pebble_drop": False, "pebble_drop_catch": "mist", "pebble_drop_actions": ["chat", "shred", "tidy", "zip", "text"], "pebble_drop_undo": 5,
    "pebble_drop_own": [], "pebble_drop_names": {}, "pebble_drop_tidy_to": "",
    "convo_enabled": False, "convo_apps": [], "convo_style": "", "convo_note": True, "convo_note_text": "", "convo_tg_chat": 0,
    "provider": "gemini", "model": "", "provider_fallback": True, "clip_history": False, "usage_daily_limit": 0, "ui_lang": "en", "mic": "", "voice_input": "provider", "crash_reports": False, "rewrite_tone": "default", "translate_target": "", "auto_close_secs": 0,
}
MODELS = {"default": "gemini-3.8-flash", "models": ["gemini-3.8-flash", "gemini-3.8-pro"], "error": None}
PROVIDER_VOICES = {"provider": "Gemini", "available": True, "voices": ["Zephyr", "Puck", "Kore", "Fenrir"]}
def _preset(name, on, energy):
    return {"personality": name, "behaviors": on, "energy": energy}


MASCOTS = [
    {"id": i, "svg": f'<svg viewBox="0 0 100 100"><circle cx="50" cy="50" r="40" fill="{c}"/></svg>'}
    for i, c in [("kumo", "#eef2ff"), ("pebble", "#b9c6ff"), ("sprout", "#7ddc94"), ("nova", "#ff9142"), ("mochi", "#f3efe2")]
]

LIFE_PRESETS = [
    _preset("calm", ["blink"], 0),
    _preset("lively", ["float", "blink", "wander", "tilt", "notice", "poke", "think", "teko", "clock"], 5),
    _preset("playful", ["float", "blink", "wander", "tilt", "notice", "poke", "hop", "wiggle", "spin", "stretch", "giggle", "hum", "teko", "clock"], 6),
    _preset("curious", ["float", "blink", "wander", "tilt", "notice", "follow", "poke", "stretch", "giggle", "think", "butterfly", "stars", "teko", "clock"], 6),
    _preset("sleepy", ["float", "blink", "tilt", "notice", "sleepy", "stars", "teko", "clock"], 4),
    _preset("showtime", ["float", "blink", "wander", "tilt", "notice", "follow", "poke", "hop", "wiggle", "spin", "stretch", "giggle", "think", "sleepy", "silly", "butterfly", "bubble", "stars", "hum", "teko", "clock"], 9),
]
NO_VOICES = {"provider": "Claude", "available": False, "voices": []}
VOICES = [{"id": "en1", "name": "English voice", "lang": "en-US"}, {"id": "fr1", "name": "French voice", "lang": "fr-FR"}]
MICS = [{"id": "{0.0.1}.abc", "name": "Headset (USB)", "is_default": True}, {"id": "{0.0.1}.def", "name": "Webcam mic", "is_default": False}]
CHECKS = ["capture", "ocr", "mic", "speaker", "search", "provider", "internet"]

# save_settings echoes what it was given, like the real command, unless a response rejects it.
ECHO = """
const inner = window.__TAURI__.core.invoke;
window.__TAURI__.core.invoke = (cmd, args) => {
  if (cmd === 'save_settings' && __responses.save_settings === undefined) {
    __calls.push([cmd, args]);
    return Promise.resolve(args.new);
  }
  // Start with Windows: the "registry" is a variable, unless a response rejects the change.
  if (cmd === 'set_autostart' && !(__responses.set_autostart && __responses.set_autostart.reject !== undefined)) {
    __calls.push([cmd, args]);
    window.__auto = args.on;
    return Promise.resolve(null);
  }
  if (cmd === 'get_autostart' && window.__auto !== undefined) return Promise.resolve(window.__auto);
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
        self.page = browser.new_page(viewport={"width": 840, "height": 620}, device_scale_factor=2)
        self.errors = []
        self.page.on("pageerror", lambda e: self.errors.append(str(e)))
        res = {"get_settings": {**DEFAULTS, **(settings or {})}, "has_key": False, "provider_models": MODELS, "list_mics": MICS, "get_autostart": False, "list_voices": VOICES, "provider_voices": PROVIDER_VOICES, "life_presets": LIFE_PRESETS, "mascot_previews": MASCOTS}
        res.update(responses)
        self.page.add_init_script(STUB % json.dumps(res))
        self.page.add_init_script(LANG_FAKE)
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


def test_eleven_tabs_and_general(browser, base):
    s = Settings(browser, base)
    assert s.page.locator("[data-tab]").all_inner_texts() == ["General", "AI", "Voice", "Kumo", "Actions", "Conversations", "Brook", "Memory", "History", "Privacy", "About"]
    assert s.text("#shortcut") == "Ctrl+Alt+Space"
    assert s.page.input_value("#lang") == "en"
    no_raw_keys(s)
    s.shot("20-settings-general.png")
    for name in ["ai", "voice", "pebble", "actions", "convo", "brook", "memory", "history", "privacy", "about"]:
        s.tab(name)
        assert s.visible(f"#{name}") and not s.visible("#general")
        no_raw_keys(s)


def test_every_option_has_help_text(browser, base):
    s = Settings(browser, base)
    for name in ["general", "ai", "pebble", "actions", "memory", "history", "privacy", "about"]:
        s.tab(name)
        for row in s.page.locator(f"#{name} .row").all():
            assert row.locator(".help").inner_text().strip(), f"no help in {name}"


def test_screenshot_saving_files_is_off_until_switched_on(browser, base):
    s = Settings(browser, base)
    s.tab("general")
    assert not s.page.is_checked("#screenshot_save")
    s.page.check("#screenshot_save")
    assert s.calls("save_settings")[-1]["new"]["screenshot_save"] is True


def test_brook_has_its_own_tab_with_every_download_setting(browser, base):
    s = Settings(browser, base)
    s.tab("brook")
    assert s.visible("#brook") and not s.visible("#general")
    assert not s.page.locator("#general #brook_folder").count(), "not left in General"
    assert s.text("#brook_shortcut") == "Ctrl+Alt+J"
    assert s.page.input_value("#brook_connections") == "8"
    s.page.fill("#brook_folder", r"D:\Downloads")
    s.page.keyboard.press("Tab")
    assert s.calls("save_settings")[-1]["new"]["brook_folder"] == r"D:\Downloads"
    s.page.fill("#brook_limit_kbps", "500")
    s.page.keyboard.press("Tab")
    assert s.calls("save_settings")[-1]["new"]["brook_limit_kbps"] == 500
    s.page.check("#brook_watch_clipboard")
    assert s.calls("save_settings")[-1]["new"]["brook_watch_clipboard"] is True
    s.page.fill("#brook_limit_kbps", "-5")
    s.page.keyboard.press("Tab")
    assert s.calls("save_settings")[-1]["new"]["brook_limit_kbps"] == 0
    s.shot("21-settings-brook.png")


def test_menu_style_saves_and_the_orbit_keys_are_listed(browser, base):
    s = Settings(browser, base)
    s.tab("pebble")
    assert s.page.input_value("#menu_style") == "ring"
    for style in ["arc", "dial", "ring"]:
        s.page.select_option("#menu_style", style)
        assert s.calls("save_settings")[-1]["new"]["menu_style"] == style
    s.tab("general")
    keys = s.page.locator("#keylist dt").all_inner_texts()
    flat = " ".join(keys)
    for chord in ["Ctrl+Alt+V", "Ctrl+Alt+C", "Ctrl+Alt+D", "Ctrl+Alt+S", "Ctrl+Enter", "Esc", "Enter"]:
        assert chord in flat, chord
    assert not [d for d in s.page.locator("#keylist dd").all_inner_texts() if re.fullmatch(r"[a-z]+\.[a-z_]+", d.strip())], "no raw i18n keys"


def test_provider_voice_is_the_default_and_says_the_text_leaves_the_pc(browser, base):
    s = Settings(browser, base)
    s.tab("voice")
    assert s.page.input_value("#voice_engine") == "provider"
    assert s.page.locator("#voice_engine option").all_inner_texts() == ["My AI provider (Gemini)", "Windows voices"]
    assert s.visible("#provider-voice-row") and not s.visible("#windows-voice-row")
    help_text = s.text("#engine-help")
    assert "sent to Gemini" in help_text and "Windows voices to keep it on this PC" in help_text
    assert s.page.locator("#provider_voice option").all_inner_texts() == ["Automatic (Gemini default)", "Zephyr", "Puck", "Kore", "Fenrir"]
    s.page.select_option("#provider_voice", "Kore")
    assert s.calls("save_settings")[-1]["new"]["provider_voice"] == "Kore"
    assert not s.page.is_disabled("#tts-preview")
    s.page.click("#tts-preview")
    assert s.calls("preview_speech"), "the preview goes through the engine in force"
    s.shot("80-settings-provider-voice.png")


def test_windows_voices_stay_available_and_keep_the_text_local(browser, base):
    s = Settings(browser, base)
    s.tab("voice")
    s.page.select_option("#voice_engine", "windows")
    assert s.calls("save_settings")[-1]["new"]["voice_engine"] == "windows"
    wait_for(s.page, "document.getElementById('provider-voice-row').hidden")
    assert s.visible("#windows-voice-row") and not s.visible("#provider-voice-row")
    assert "Nothing leaves this PC" in s.text("#engine-help")
    assert s.page.locator("#tts_voice option").count() == 3, "automatic plus the two Windows voices"
    s.page.select_option("#tts_voice", "fr1")
    assert s.calls("save_settings")[-1]["new"]["tts_voice"] == "fr1"
    s.page.select_option("#voice_engine", "provider")
    wait_for(s.page, "!document.getElementById('provider-voice-row').hidden")
    assert s.calls("save_settings")[-1]["new"]["voice_engine"] == "provider"
    s.shot("81-settings-windows-voice.png")


def test_a_provider_without_a_voice_says_windows_is_used(browser, base):
    s = Settings(browser, base, provider_voices=NO_VOICES)
    s.tab("voice")
    assert not s.visible("#provider-voice-row") and s.visible("#windows-voice-row")
    assert s.text("#engine-help") == "Claude has no voices yet, so Teko reads with a Windows voice."
    assert not s.page.is_disabled("#tts-preview")


def test_sound_effects_switch_volume_and_test_button(browser, base):
    s = Settings(browser, base)
    s.tab("pebble")
    assert s.page.is_checked("#sfx_enabled") and s.page.input_value("#sfx_volume") == "60"
    assert s.text("#sfx-volume-value") == "60%"
    s.page.uncheck("#sfx_enabled")
    assert s.calls("save_settings")[-1]["new"]["sfx_enabled"] is False
    s.page.evaluate("() => { const r = document.getElementById('sfx_volume'); r.value = 30; r.dispatchEvent(new Event('input', { bubbles: true })); r.dispatchEvent(new Event('change', { bubbles: true })); }")
    assert s.text("#sfx-volume-value") == "30%"
    assert s.calls("save_settings")[-1]["new"]["sfx_volume"] == 30
    s.page.click("#sfx-test")
    assert s.calls("sfx_preview")[-1] == {"volume": 30}, "the test plays at the slider's volume even with the switch off"
    s.shot("82-settings-sound.png")


def test_pebble_personality_is_playful_by_default_and_each_one_shows_its_switches(browser, base):
    s = Settings(browser, base)
    s.tab("pebble")
    assert s.page.input_value("#life_personality") == "playful"
    assert s.page.locator("#life_personality option").count() == 7
    assert "hops" in s.text("#life-help")
    checked = lambda: sorted(s.page.eval_on_selector_all("[data-life]:checked", "els => els.map(e => e.dataset.life)"))
    assert checked() == sorted(LIFE_PRESETS[2]["behaviors"])
    assert s.page.locator("[data-life]").count() == 21
    s.page.select_option("#life_personality", "calm")
    assert s.calls("save_settings")[-1]["new"]["pebble_life"]["personality"] == "calm"
    s.page.select_option("#life_personality", "showtime")
    assert s.calls("save_settings")[-1]["new"]["pebble_life"]["personality"] == "showtime"


def test_changing_a_switch_makes_the_personality_your_own(browser, base):
    s = Settings(browser, base)
    s.tab("pebble")
    s.page.click("#life-adv summary")
    s.page.uncheck('[data-life="hop"]')
    life = s.calls("save_settings")[-1]["new"]["pebble_life"]
    assert life["personality"] == "custom" and "hop" not in life["custom"] and "hum" in life["custom"] and life["energy"] == 6
    assert len(life["custom"]) == len(LIFE_PRESETS[2]["behaviors"]) - 1


def test_energy_slider_and_picking_your_own_keep_the_current_switches(browser, base):
    s = Settings(browser, base, settings={"pebble_life": {"personality": "custom", "custom": ["blink", "hop"], "energy": 3}})
    s.tab("pebble")
    assert s.page.input_value("#life_personality") == "custom"
    assert s.page.eval_on_selector_all("[data-life]:checked", "els => els.map(e => e.dataset.life).sort()") == ["blink", "hop"]
    assert s.page.input_value("#life_energy") == "3"
    s.page.evaluate("() => { const r = document.getElementById('life_energy'); r.value = 8; r.dispatchEvent(new Event('change', { bubbles: true })); }")
    life = s.calls("save_settings")[-1]["new"]["pebble_life"]
    assert life == {"personality": "custom", "custom": ["blink", "hop"], "energy": 8}


def test_show_me_buttons_play_every_move_by_name(browser, base):
    s = Settings(browser, base)
    s.tab("pebble")
    names = s.page.eval_on_selector_all("[data-move]", "els => els.map(e => e.dataset.move)")
    assert len(names) == 37 and len(set(names)) == 37
    for n in ["hop", "hearts", "butterfly", "answer"]:
        s.page.click(f'[data-move="{n}"]')
    assert [c["name"] for c in s.calls("pebble_play")] == ["hop", "hearts", "butterfly", "answer"]
    assert not re.search(r"\b(gesture|life)\.[a-z_]+\b", s.text("#life-moves")), "no raw keys"
    s.shot("83-settings-pebble-life.png")


def test_kumo_drop_is_off_until_switched_on_then_saves_the_catch(browser, base):
    s = Settings(browser, base)
    s.tab("pebble")
    assert not s.page.is_checked("#pebble_drop")
    assert s.page.eval_on_selector_all(".drop-more", "els => els.every(e => e.hidden)"), "details hide while off"
    s.page.click("#pebble_drop")
    s.page.wait_for_function("() => [...document.querySelectorAll('.drop-more')].every(e => !e.hidden)")
    assert s.calls("save_settings")[-1]["new"]["pebble_drop"] is True
    # The stub's get_settings never changes, so the rest starts from a file with drop already on.
    s = Settings(browser, base, {"pebble_drop": True})
    s.tab("pebble")
    s.page.select_option("#pebble_drop_catch", "inhale")
    assert s.calls("save_settings")[-1]["new"]["pebble_drop_catch"] == "inhale"


def seats(s):
    return s.page.eval_on_selector_all("#drop-seats .seat", "els => els.map(e => e.querySelector('.nm').textContent + (e.disabled ? ' (off)' : ''))")


def last_save(s, n=1):
    wait_for(s.page, f"__calls.filter(c => c[0] === 'save_settings').length >= {n}")
    return s.calls("save_settings")[-1]["new"]


def test_the_ring_is_six_seats_and_a_seventh_action_never_fits(browser, base):
    s = Settings(browser, base, {"pebble_drop": True})
    s.tab("pebble")
    assert seats(s) == ["Ask anything", "Shred", "Tidy up", "Zip", "Extract text", "Add"], seats(s)
    assert "5 of 6" in s.text("#drop-meter"), s.text("#drop-meter")
    s.page.click('#drop-seats [data-free="5"]')
    picks = s.page.eval_on_selector_all("#drop-panel .pickgrid button", "els => els.map(e => e.textContent.trim())")
    assert picks == ["Copy path", "Read aloud", "New: Ask AI", "New: Open with a program"]
    s.page.click('[data-add="read"]')
    assert last_save(s)["pebble_drop_actions"] == ["chat", "shred", "tidy", "zip", "text", "read"]
    wait_for(s.page, "document.getElementById('drop-meter').textContent.includes('6 of 6')")
    assert s.page.locator("#drop-seats .seat.free").count() == 0, "no seat left to add to"
    assert s.page.locator("#drop-panel .pickgrid").count() == 0
    s.shot("84-settings-kumo-drop.png")


def test_a_built_in_seat_renames_moves_and_keeps_its_own_settings(browser, base):
    s = Settings(browser, base, {"pebble_drop": True})
    s.tab("pebble")
    s.page.click('#drop-seats [data-seat="0"]')
    assert s.text("#drop-panel h3") == "Seat 1: Ask anything"
    assert s.page.locator("#seat-out").count() == 0, "Ask anything is always in the ring"
    s.page.click('#drop-seats [data-seat="1"]')
    assert s.text("#drop-panel h3") == "Seat 2: Shred"
    assert s.text('#pebble_drop_undo option[value="0"]') == "None, delete at once"
    s.page.fill("#seat-name", "Destroy")
    s.page.select_option("#pebble_drop_undo", "10")
    s.page.click("#seat-save")
    new = last_save(s)
    assert new["pebble_drop_names"] == {"shred": "Destroy"} and new["pebble_drop_undo"] == 10
    wait_for(s.page, "document.querySelector('#drop-seats [data-seat=\"1\"] .nm').textContent === 'Destroy'")
    s.page.click("#seat-original")
    assert last_save(s, 2)["pebble_drop_names"] == {}
    s.page.click('#drop-seats [data-seat="2"]')
    s.page.fill("#seat-tidy", r"D:\Sorted")
    s.page.click("#seat-save")
    assert last_save(s, 3)["pebble_drop_tidy_to"] == r"D:\Sorted"
    s.page.click("#seat-left")
    assert last_save(s, 4)["pebble_drop_actions"][:3] == ["chat", "tidy", "shred"]
    wait_for(s.page, "document.querySelector('#drop-panel h3').textContent === 'Seat 2: Tidy up'")
    s.page.click("#seat-out")
    assert "Take Tidy up out of the ring?" in s.text("#drop-panel .confirm")
    s.page.click("#seat-yes")
    assert "tidy" not in last_save(s, 5)["pebble_drop_actions"]


def test_own_actions_are_made_checked_saved_and_deleted(browser, base):
    s = Settings(browser, base, {"pebble_drop": True})
    s.tab("pebble")
    s.page.click('#drop-seats [data-free="5"]')
    s.page.click('[data-new="ai"]')
    assert seats(s)[5] == "New action"
    s.page.click("#seat-save")
    assert s.text("#seat-err") == "Give it a name."
    s.page.fill("#seat-name", "3-line summary")
    s.page.click("#seat-save")
    assert s.text("#seat-err") == "Write a prompt."
    assert not s.calls("save_settings"), "nothing half-made is saved"
    s.page.fill("#seat-prompt", "Summarize this file in 3 bullets.")
    s.page.click("#seat-save")
    new = last_save(s)
    assert new["pebble_drop_own"] == [{"id": "own1", "name": "3-line summary", "kind": "ai", "prompt": "Summarize this file in 3 bullets.", "program": ""}]
    assert new["pebble_drop_actions"][-1] == "own1"
    wait_for(s.page, "document.querySelector('#drop-seats [data-seat=\"5\"] .own')?.textContent === 'Yours'")
    s.shot("85-settings-kumo-own.png")
    # switch it to Open with a program
    s.page.click('#drop-seats [data-seat="5"]')
    s.page.click('[data-kind="open"]')
    assert s.page.locator("#seat-program").count() == 1
    s.page.fill("#seat-program", "code")
    s.page.click("#seat-save")
    assert last_save(s, 2)["pebble_drop_own"][0]["kind"] == "open"
    s.page.click('#drop-seats [data-seat="5"]')
    s.page.click("#seat-out")
    assert "Delete 3-line summary?" in s.text("#drop-panel .confirm")
    s.page.click("#seat-yes")
    new = last_save(s, 3)
    assert new["pebble_drop_own"] == [] and "own1" not in new["pebble_drop_actions"]


def test_reset_asks_twice_then_brings_back_the_default_ring(browser, base):
    own = [{"id": "own1", "name": "Sum", "kind": "ai", "prompt": "Sum it.", "program": ""}]
    s = Settings(browser, base, {"pebble_drop": True, "pebble_drop_actions": ["own1", "zip"], "pebble_drop_own": own})
    s.tab("pebble")
    assert seats(s)[:2] == ["Sum", "Zip"]
    s.page.click("#drop-reset")
    assert s.text("#drop-reset") == "Click again: your own actions will be deleted"
    assert not s.calls("save_settings")
    s.page.click("#drop-reset")
    new = last_save(s)
    assert new["pebble_drop_actions"] == ["chat", "shred", "tidy", "zip", "text"] and new["pebble_drop_own"] == []

def test_mascot_tiles_show_every_mascot_and_save_the_pick(browser, base):
    s = Settings(browser, base)
    s.tab("pebble")
    ids = s.page.eval_on_selector_all("[data-mascot]", "els => els.map(e => e.dataset.mascot)")
    assert ids == ["kumo", "pebble", "sprout", "nova", "mochi"]
    assert s.page.get_attribute('[data-mascot="kumo"]', "aria-checked") == "true"
    assert s.page.get_attribute('[data-mascot="mochi"]', "aria-checked") == "false"
    assert s.page.locator('[data-mascot="nova"] svg').count() == 1
    assert s.text('[data-mascot="sprout"]').startswith("Sprout"), "named in words, not keys"
    assert "mascot." not in s.text("#mascots")
    s.page.click('[data-mascot="sprout"]')
    s.page.wait_for_function("() => document.querySelector('[data-mascot=sprout]').getAttribute('aria-checked') === 'true'")
    assert s.calls("save_settings")[-1]["new"]["pebble_mascot"] == "sprout"
    assert s.page.get_attribute('[data-mascot="pebble"]', "aria-checked") == "false"
    s.shot("mascot-tiles.png")


def test_dock_and_show_save_at_once(browser, base):
    s = Settings(browser, base)
    s.tab("pebble")
    s.page.select_option("#dock", "bottom_left")
    assert s.calls("save_settings")[-1]["new"]["dock"] == "bottom_left"
    assert s.text("#msg") == "Saved."
    s.page.uncheck("#show")
    assert s.calls("save_settings")[-1]["new"]["show_pebble"] is False
    s.shot("21-settings-pebble.png")


def test_save_starts_from_fresh_settings_not_a_stale_copy(browser, base):
    s = Settings(browser, base)
    s.tab("pebble")
    # The tray hides Pebble while this window is open.
    s.page.evaluate("__responses.get_settings = {...__responses.get_settings, show_pebble: false}")
    s.page.select_option("#dock", "top_right")
    new = s.calls("save_settings")[-1]["new"]
    assert new["dock"] == "top_right" and new["show_pebble"] is False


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
    assert r.text("#shortcut") == "Ctrl+Alt+Space", "old shortcut stays on screen"
    r.shot("22-shortcut-taken.png")


def test_shortcut_needs_a_modifier_and_escape_cancels(browser, base):
    s = Settings(browser, base)
    s.page.click("#shortcut")
    s.page.keyboard.press("k")
    assert "Ctrl, Alt, Shift or Win" in s.text("#msg")
    assert s.calls("save_settings") == []
    s.page.keyboard.press("Escape")
    assert s.text("#shortcut") == "Ctrl+Alt+Space"


def test_start_with_windows_reads_and_writes_the_real_state(browser, base):
    s = Settings(browser, base)
    assert not s.page.is_checked("#autostart")
    s.page.check("#autostart")
    assert s.calls("set_autostart")[-1] == {"on": True}
    s.page.wait_for_selector(".msg.ok")
    on = Settings(browser, base, get_autostart=True)
    assert on.page.is_checked("#autostart")
    on.page.uncheck("#autostart")
    assert on.calls("set_autostart")[-1] == {"on": False}


def test_start_with_windows_failure_is_shown_and_the_box_shows_the_truth(browser, base):
    s = Settings(browser, base, set_autostart={"reject": "Windows would not change the startup entry."})
    s.page.click("#autostart")
    s.page.wait_for_selector(".msg.oops")
    assert s.text("#msg") == "Windows would not change the startup entry."
    assert not s.page.is_checked("#autostart"), "the box goes back to what Windows has"


def test_auto_close_choices_save_seconds(browser, base):
    s = Settings(browser, base)
    assert s.page.locator("#autoclose option").all_inner_texts() == [
        "Never", "After 5 seconds", "After 10 seconds", "After 15 seconds", "After 30 seconds", "After 60 seconds", "After 120 seconds"]
    assert s.page.input_value("#autoclose") == "0"
    s.page.select_option("#autoclose", "30")
    assert s.calls("save_settings")[-1]["new"]["auto_close_secs"] == 30
    assert s.page.input_value("#autoclose") == "30"


def test_rewrite_tone_saves(browser, base):
    s = Settings(browser, base)
    assert s.page.input_value("#tone") == "default"
    s.page.select_option("#tone", "formal")
    assert s.calls("save_settings")[-1]["new"]["rewrite_tone"] == "formal"
    assert s.page.locator("#tone option").all_inner_texts() == ["Natural", "Formal", "Casual", "Shorter"]


def test_translate_target_picker_searches_and_saves_the_english_name(browser, base):
    s = Settings(browser, base)
    assert s.text("#target") == "Same as my language"
    s.page.click("#target")
    s.page.wait_for_selector("#target-pop .langpick-item")
    assert s.page.locator("#target-pop .langpick-item").first.inner_text() == "Same as my language"
    s.page.fill("#target-pop input", "deu")
    wait_for(s.page, "document.querySelectorAll('#target-pop .langpick-item').length === 1")
    s.shot("29-settings-translate-target.png")
    s.page.click("#target-pop .langpick-item")
    assert s.calls("save_settings")[-1]["new"]["translate_target"] == "German"
    assert s.text("#target") == "German" and not s.visible("#target-pop")


def test_translate_target_can_go_back_to_my_language_and_esc_closes(browser, base):
    s = Settings(browser, base, settings={"translate_target": "French"})
    assert s.text("#target") == "French"
    s.page.click("#target")
    s.page.wait_for_selector("#target-pop .langpick-item")
    s.page.keyboard.press("Escape")
    assert not s.visible("#target-pop") and s.calls("save_settings") == []
    s.page.click("#target")
    s.page.wait_for_selector("#target-pop .langpick-item")
    s.page.keyboard.press("Enter")
    assert s.calls("save_settings")[-1]["new"]["translate_target"] == ""
    assert s.text("#target") == "Same as my language"


def test_language_switch_relabels(browser, base):
    s = Settings(browser, base)
    s.page.select_option("#lang", "fr")
    for _ in range(30):
        if s.page.evaluate("document.documentElement.lang") == "fr":
            break
        s.page.wait_for_timeout(100)
    assert s.calls("save_settings")[-1]["new"]["ui_lang"] == "fr"


def test_key_is_validated_before_it_is_saved(browser, base):
    s = Settings(browser, base)
    s.tab("ai")
    assert "No key yet" in s.text("#key-help")
    s.page.fill("#key", "  AIza-test  ")
    s.page.click("#key-save")
    s.page.wait_for_selector(".msg.ok")
    assert s.calls("validate_key")[-1] == {"provider": "gemini", "key": "AIza-test"}
    assert s.calls("set_key") == [], "only validate_key stores, and only on success"
    assert s.page.input_value("#key") == "", "the key never stays in the field"
    s.shot("23-settings-ai.png")

    bad = Settings(browser, base, validate_key={"reject": "Your AI key isn't working."})
    bad.tab("ai")
    bad.page.fill("#key", "typo")
    bad.page.click("#key-save")
    bad.page.wait_for_selector(".msg.oops")
    assert bad.text("#msg") == "Your AI key isn't working."
    assert bad.page.input_value("#key") == "typo", "kept so the user can fix it"


def test_test_key_uses_the_saved_key(browser, base):
    s = Settings(browser, base, has_key=True)
    s.tab("ai")
    s.page.click("#key-test")
    s.page.wait_for_selector(".msg.ok")
    assert s.calls("validate_key")[-1] == {"provider": "gemini", "key": None}
    assert s.text("#msg") == "The key works."


def test_providers_other_than_gemini_are_advanced(browser, base):
    s = Settings(browser, base)
    s.tab("ai")
    assert s.page.locator("#provider > option").evaluate_all("o => o.map(x => x.value)") == ["gemini"]
    assert s.page.locator("#advanced option").evaluate_all("o => o.map(x => x.value)") == ["anthropic", "openai", "ollama"]
    assert s.page.get_attribute("#advanced", "label") == "Advanced"


def test_ollama_needs_no_key(browser, base):
    s = Settings(browser, base)
    s.tab("ai")
    s.page.select_option("#provider", "ollama")
    assert s.calls("save_settings")[-1]["new"]["provider"] == "ollama"
    assert s.calls("save_settings")[-1]["new"]["model"] == "", "a new provider starts on its default model"
    assert not s.visible("#key-row"), "Ollama needs no key"


def test_model_picker_lists_live_models_and_saves(browser, base):
    s = Settings(browser, base)
    s.tab("ai")
    assert s.page.locator("#model option").all_inner_texts() == [
        "Default (gemini-3.8-flash)", "gemini-3.8-flash", "gemini-3.8-pro"]
    assert not s.visible("#model-text")
    s.page.select_option("#model", "gemini-3.8-pro")
    assert s.calls("save_settings")[-1]["new"]["model"] == "gemini-3.8-pro"
    assert s.page.input_value("#model") == "gemini-3.8-pro"
    s.shot("25-model-picker.png")


def test_saved_model_missing_from_list_is_still_shown(browser, base):
    s = Settings(browser, base, settings={"model": "my-tuned-model"})
    s.tab("ai")
    assert s.page.input_value("#model") == "my-tuned-model"


def test_model_list_failure_falls_back_to_free_text(browser, base):
    err = {"default": "gemini-3.8-flash", "models": [], "error": "Your AI key isn't working."}
    s = Settings(browser, base, provider_models=err)
    s.tab("ai")
    assert not s.visible("#model") and s.visible("#model-text")
    assert s.page.get_attribute("#model-text", "placeholder") == "gemini-3.8-flash"
    assert s.text("#model-help") == "Your AI key isn't working."
    s.page.fill("#model-text", " custom-model ")
    s.page.press("#model-text", "Tab")
    assert s.calls("save_settings")[-1]["new"]["model"] == "custom-model"
    s.shot("26-model-free-text.png")


def test_check_my_pc_runs_in_order_and_marks_failures(browser, base):
    s = Settings(browser, base, bad_checks=["mic"])
    s.page.click("#check-run")
    wait_for(s.page, "document.querySelectorAll('#checks .check.ok, #checks .check.bad').length === 7")
    assert [c["name"] for c in s.calls("check_pc")] == CHECKS
    assert s.page.locator("#checks .check.bad .name").all_inner_texts() == ["Microphone"]
    assert "Broken: mic" in s.text("#checks .check.bad .detail")
    assert not s.page.is_disabled("#check-run"), "button comes back after the run"
    s.shot("24-check-my-pc.png")


def test_microphone_picker_lists_windows_devices_and_saves(browser, base):
    s = Settings(browser, base)
    s.tab("voice")
    assert s.page.locator("#mic option").all_inner_texts() == ["Windows default", "Headset (USB)", "Webcam mic"]
    s.page.select_option("#mic", "{0.0.1}.def")
    assert s.calls("save_settings")[-1]["new"]["mic"] == "{0.0.1}.def"
    assert s.page.input_value("#mic") == "{0.0.1}.def"
    s.shot("27-settings-voice.png")


def test_speech_to_text_on_this_pc_downloads_saves_and_removes(browser, base):
    s = Settings(browser, base, local_voice_state={"ready": False, "installing": False, "size_mb": 68})
    s.tab("voice")
    assert s.page.input_value("#voice_input") == "provider"
    assert s.text("#voice-local-get") == "Download (68 MB)"
    assert s.page.is_hidden("#voice-local-remove")
    s.page.select_option("#voice_input", "local")
    assert s.calls("save_settings")[-1]["new"]["voice_input"] == "local"
    wait_for(s.page, "document.querySelector('#voice-input-help').textContent.startsWith('Download the voice engine first')")
    s.page.click("#voice-local-get")
    wait_for(s.page, "__calls.some(([c]) => c === 'local_voice_install')")
    wait_for(s.page, "!document.querySelector('#voice-local-remove').hidden")
    assert s.page.is_hidden("#voice-local-get")
    assert s.text("#voice-input-help").startswith("Your voice stays on this PC")
    s.shot("27b-settings-voice-local.png")
    s.page.click("#voice-local-remove")
    wait_for(s.page, "__calls.some(([c]) => c === 'local_voice_remove')")
    wait_for(s.page, "!document.querySelector('#voice-local-get').hidden")


def test_a_failed_voice_engine_download_says_so(browser, base):
    s = Settings(browser, base, local_voice_state={"ready": False, "installing": False, "size_mb": 68}, local_voice_install={"reject": "checksum"})
    s.tab("voice")
    s.page.click("#voice-local-get")
    wait_for(s.page, "document.querySelector('#msg').textContent.startsWith('The download failed')")
    assert not s.page.is_disabled("#voice-local-get")


def test_send_feedback_in_about_opens_the_issue_and_shows_a_failure(browser, base):
    s = Settings(browser, base)
    s.tab("about")
    assert s.text("#feedback") == "Send feedback"
    s.page.click("#feedback")
    wait_for(s.page, "__calls.some(([c]) => c === 'feedback_send')")
    f = Settings(browser, base, feedback_send={"reject": "Windows could not open your browser."})
    f.tab("about")
    f.page.click("#feedback")
    wait_for(f.page, "document.querySelector('#msg').textContent === 'Windows could not open your browser.'")


def test_backup_export_and_import_preview_then_apply(browser, base):
    s = Settings(browser, base, backup_export="C:\\Users\\x\\Documents\\Teko backup 2026-12-01.json",
                 backup_preview={"changed": ["rewrite_tone", "theme"], "new_memory": 2},
                 backup_import={**DEFAULTS, "rewrite_tone": "short"})
    s.tab("privacy")
    s.page.click("#backup-export")
    wait_for(s.page, "document.querySelector('#msg').textContent.startsWith('Saved to C:')")
    s.page.set_input_files("#backup-file", files=[{"name": "b.json", "mimeType": "application/json", "buffer": b'{"app":"teko"}'}])
    wait_for(s.page, "!document.querySelector('#backup-preview').hidden")
    assert s.calls("backup_preview")[-1]["text"] == '{"app":"teko"}'
    items = s.page.locator("#backup-changes li").all_inner_texts()
    assert items[-1] == "2 new memory lines (nothing is removed)" and len(items) == 3, items
    assert "rewrite_tone" not in items and "_" not in "".join(items), items
    assert s.calls("backup_import") == []
    s.shot("28-settings-backup.png")
    s.page.click("#backup-apply")
    wait_for(s.page, "document.querySelector('#msg').textContent === 'Imported. Your settings are updated.'")
    assert s.calls("backup_import")[-1]["text"] == '{"app":"teko"}'
    assert s.page.is_hidden("#backup-preview")


def test_a_file_that_is_not_a_backup_is_refused_without_changes(browser, base):
    s = Settings(browser, base, backup_preview={"reject": "not_teko"})
    s.tab("privacy")
    s.page.set_input_files("#backup-file", files=[{"name": "x.json", "mimeType": "application/json", "buffer": b"{}"}])
    wait_for(s.page, "document.querySelector('#msg').textContent === 'That file is not a Teko backup.'")
    assert s.page.is_hidden("#backup-preview") and s.calls("backup_import") == []


def test_usage_today_lists_providers_and_the_limit_warns_at_80_percent(browser, base):
    per = {"gemini": {"requests": 41, "tokens": 12345}, "openai": {"requests": 2, "tokens": 80}}
    s = Settings(browser, base, settings={"usage_daily_limit": 50}, usage_today=per)
    s.tab("ai")
    wait_for(s.page, "document.querySelector('#usage-today').textContent.includes('Gemini')")
    text = s.text("#usage-today")
    assert "Gemini: 41 requests, about 12,345 tokens" in text and "OpenAI: 2 requests" in text, text
    assert "82% of your daily limit" in text
    assert "warn" in s.page.get_attribute("#usage-today", "class")
    s.page.fill("#usage_daily_limit", "1000")
    s.page.dispatch_event("#usage_daily_limit", "change")
    wait_for(s.page, "__calls.some(([c, a]) => c === 'save_settings' && a.new.usage_daily_limit === 1000)")
    n = Settings(browser, base, usage_today={})
    n.tab("ai")
    wait_for(n.page, "document.querySelector('#usage-today').textContent.startsWith('No AI requests yet today')")


def test_an_action_can_be_bound_to_programs(browser, base):
    s = Settings(browser, base, actions_info=BUILTINS)
    s.tab("actions")
    s.page.locator("#actions-builtin .action-edit").nth(1).click()
    s.page.fill("#action-apps", "code.exe, Outlook.exe code.exe")
    s.page.click("#action-save")
    assert last_actions(s)["overrides"]["rewrite"]["apps"] == ["code.exe", "Outlook.exe"]


def test_clipboard_history_is_off_by_default_and_wipes_in_one_click(browser, base):
    s = Settings(browser, base)
    s.tab("privacy")
    assert not s.page.is_checked("#clip_history")
    s.page.check("#clip_history")
    assert s.calls("save_settings")[-1]["new"]["clip_history"] is True
    s.page.click("#clip-wipe")
    wait_for(s.page, "document.querySelector('#msg').textContent === 'Clipboard history deleted.'")
    assert len(s.calls("clip_wipe")) == 1


def test_unplugged_saved_microphone_stays_listed_and_no_mics_says_so(browser, base):
    s = Settings(browser, base, settings={"mic": "{gone}"})
    s.tab("voice")
    assert s.page.input_value("#mic") == "{gone}"
    n = Settings(browser, base, list_mics=[])
    n.tab("voice")
    assert n.text("#mic-help") == "No microphone found."
    assert n.page.locator("#mic option").all_inner_texts() == ["Windows default"]


def test_crash_reports_are_off_by_default_and_toggle_saves(browser, base):
    s = Settings(browser, base)
    s.tab("privacy")
    assert not s.page.is_checked("#crash")
    s.page.check("#crash")
    assert s.calls("save_settings")[-1]["new"]["crash_reports"] is True
    assert s.page.is_checked("#crash")
    on = Settings(browser, base, settings={"crash_reports": True})
    on.tab("privacy")
    assert on.page.is_checked("#crash")
    on.shot("28-settings-privacy.png")


def test_delete_history_needs_two_clicks(browser, base):
    s = Settings(browser, base)
    s.tab("privacy")
    s.page.click("#history-delete")
    assert s.text("#history-delete") == "Click again to delete"
    assert s.calls("chat_wipe") == []
    s.page.click("#history-delete")
    s.page.wait_for_selector(".msg.ok")
    assert len(s.calls("chat_wipe")) == 1
    assert s.text("#msg") == "History deleted." and s.text("#history-delete") == "Delete history"


def test_delete_key_in_privacy(browser, base):
    s = Settings(browser, base, has_key=True)
    s.tab("privacy")
    s.page.click("#key-delete")
    assert s.calls("delete_key")[-1] == {"provider": "gemini"}
    assert s.text("#msg") == "Key deleted."


def test_four_shortcuts_share_capture(browser, base):
    s = Settings(browser, base)
    for field, keys, value in [("chat_shortcut", "F8", "F8"), ("speak_shortcut", "Control+Alt+Y", "Ctrl+Alt+Y"), ("translate_shortcut", "Control+Alt+U", "Ctrl+Alt+U"), ("command_shortcut", "Control+Alt+J", "Ctrl+Alt+J"), ("find_shortcut", "Control+Alt+K", "Ctrl+Alt+K")]:
        s.page.click(f"#{field}")
        s.page.press(f"#{field}", keys)
        s.page.wait_for_function("!document.querySelector('.listening')")
        assert s.calls("save_settings")[-1]["new"][field] == value
    no_raw_keys(s)


def test_extra_shortcut_rejection_and_cancel(browser, base):
    s = Settings(browser, base, save_settings={"reject": "Choose a different shortcut for each action."})
    s.page.click("#speak_shortcut")
    s.page.press("#speak_shortcut", "Escape")
    assert not s.calls("save_settings")
    s.page.click("#speak_shortcut")
    s.page.press("#speak_shortcut", "r")
    assert not s.calls("save_settings")
    s.page.press("#speak_shortcut", "Escape")
    assert s.text("#speak_shortcut") == "Ctrl+Alt+R"
    s.page.click("#speak_shortcut")
    s.page.press("#speak_shortcut", "Alt+Q")
    s.page.wait_for_selector(".msg.oops")
    assert s.text("#speak_shortcut") == "Ctrl+Alt+R"
    assert "different shortcut" in s.text("#msg")


def test_voice_settings_save_and_preview(browser, base):
    s = Settings(browser, base, settings={"voice_engine": "windows"})
    s.tab("voice")
    assert not s.page.is_checked("#read_answers")
    assert s.page.input_value("#tts_speed") == "1"
    s.page.select_option("#tts_voice", "fr1")
    assert s.calls("save_settings")[-1]["new"]["tts_voice"] == "fr1"
    s.page.locator("#tts_speed").fill("1.5")
    s.page.locator("#tts_speed").dispatch_event("change")
    s.page.wait_for_function("__calls.filter(c => c[0] === 'save_settings').at(-1)[1].new.tts_speed === 1.5")
    assert s.text("#tts-speed-value") == "1.5x"
    s.page.check("#read_answers")
    assert s.calls("save_settings")[-1]["new"]["read_answers"] is True
    assert s.page.is_checked("#read_along"), "the read-along card is on by default"
    s.page.uncheck("#read_along")
    assert s.calls("save_settings")[-1]["new"]["read_along"] is False
    s.page.click("#tts-preview")
    assert "Teko" in s.calls("preview_speech")[-1]["text"]
    no_raw_keys(s)


def test_guide_settings_default_on_with_voice_off_and_save(browser, base):
    s = Settings(browser, base)
    s.tab("voice")
    assert s.page.is_checked("#guide_enabled") and not s.page.is_checked("#guide_voice")
    s.page.click("#guide_voice")
    assert s.calls("save_settings")[-1]["new"]["guide_voice"] is True
    s.page.click("#guide_enabled")
    assert s.calls("save_settings")[-1]["new"]["guide_enabled"] is False
    body = s.page.inner_text("#voice")
    assert "names of the visible buttons" in body and "never password fields" in body, "says what is sent"
    assert "picture of that one window" in body, "Do it for me also sends the window's picture: say so"
    no_raw_keys(s)


def test_guide_mode_asks_by_default_and_saves_a_choice(browser, base):
    s = Settings(browser, base)
    s.tab("voice")
    assert s.page.get_attribute('#guide_mode [data-mode="ask"]', "aria-pressed") == "true"
    assert "Ask each time" in s.text("#guide_mode") and "Teko does it" in s.text("#guide_mode")
    s.page.click('#guide_mode [data-mode="teko"]')
    assert s.calls("save_settings")[-1]["new"]["guide_mode"] == "teko"
    s.page.wait_for_selector('#guide_mode [data-mode="teko"][aria-pressed="true"]')
    assert "always wait for your yes" in s.text("#voice"), "says what Teko never presses alone"
    assert "picture of that one window" in s.text("#voice"), "says what Do it for me sends"
    no_raw_keys(s)


def test_do_it_for_me_looks_like_a_comet_by_default_and_saves_a_pick(browser, base):
    s = Settings(browser, base)
    s.tab("voice")
    assert s.page.get_attribute('#guide_style [data-style="comet"]', "aria-pressed") == "true"
    assert [s.page.inner_text(f'#guide_style [data-style="{k}"]') for k in ("comet", "route", "halo")] == ["Comet", "Route map", "Halo"]
    s.page.click('#guide_style [data-style="route"]')
    assert s.calls("save_settings")[-1]["new"]["guide_style"] == "route"
    s.page.wait_for_selector('#guide_style [data-style="route"][aria-pressed="true"]')
    assert s.page.get_attribute('#guide_style [data-style="comet"]', "aria-pressed") == "false"
    no_raw_keys(s)


def test_step_text_is_glow_stream_by_default_and_a_pick_saves_and_plays(browser, base):
    s = Settings(browser, base)
    s.tab("voice")
    assert s.page.get_attribute('#guide_text [data-text="stream"]', "aria-pressed") == "true"
    names = [s.page.inner_text(f'#guide_text [data-text="{k}"]') for k in ("stream", "typewriter", "words", "decode")]
    assert names == ["Glow stream", "Typewriter", "Word glow", "Decode"], names
    demo = "Issues: the to-do list. Report a bug or ask for a feature here."
    assert s.page.text_content("#guide_text_demo") == demo, "the sample line shows before any pick"
    s.page.click('#guide_text [data-text="typewriter"]')
    assert s.calls("save_settings")[-1]["new"]["guide_text"] == "typewriter"
    s.page.wait_for_selector('#guide_text [data-text="typewriter"][aria-pressed="true"]')
    assert s.page.get_attribute('#guide_text [data-text="stream"]', "aria-pressed") == "false"
    assert s.page.is_visible("#guide_text_demo .caret"), "the preview plays the picked way"
    s.page.wait_for_timeout(1700)
    assert s.page.text_content("#guide_text_demo") == demo
    no_raw_keys(s)


def test_voice_list_missing_empty_and_error(browser, base):
    missing = Settings(browser, base, settings={"tts_voice": "gone", "voice_engine": "windows"})
    missing.tab("voice")
    assert missing.page.input_value("#tts_voice") == "gone"
    assert "unavailable" in missing.text("#tts_voice")
    empty = Settings(browser, base, settings={"voice_engine": "windows"}, list_voices=[])
    empty.tab("voice")
    assert empty.page.is_disabled("#tts-preview")
    assert "No Windows voices" in empty.text("#tts-voice-help")
    bad = Settings(browser, base, settings={"voice_engine": "windows"}, list_voices={"reject": "Windows could not list voices."})
    bad.tab("voice")
    assert bad.page.is_disabled("#tts-preview")
    assert "could not list" in bad.text("#tts-voice-help")


def test_voice_save_failure_restores_controls(browser, base):
    s = Settings(browser, base, settings={"voice_engine": "windows"}, save_settings={"reject": "Windows could not save your settings."})
    s.tab("voice")
    s.page.click("#read_answers")
    s.page.wait_for_selector(".msg.oops")
    assert not s.page.is_checked("#read_answers")
    s.page.select_option("#tts_voice", "fr1")
    s.page.wait_for_function("document.querySelector('#tts_voice').value === ''")
    assert "could not save" in s.text("#msg")


def test_the_header_names_the_panel_and_the_sidebar_pill_follows(browser, base):
    s = Settings(browser, base)
    assert s.text("#ptitle") == "General" and s.text("#pdesc") == "Shortcuts and everyday behaviour."
    top = lambda: s.page.evaluate("getComputedStyle(document.querySelector('nav .pill')).transform")
    first = top()
    s.tab("voice")
    assert s.text("#ptitle") == "Voice" and s.text("#pdesc") == "Listening and reading aloud."
    s.page.wait_for_timeout(700)
    assert top() != first, "the highlight slid to the new tab"
    s.shot("97-settings-voice.png")


def test_search_looks_through_every_section_and_esc_clears_it(browser, base):
    s = Settings(browser, base)
    s.page.fill("#q", "voice")
    assert s.text("#ptitle") == "Search" and "voice" in s.text("#pdesc")
    shown = s.page.evaluate("[...document.querySelectorAll('section')].filter((x) => !x.hidden).map((x) => x.id)")
    assert "general" in shown and "voice" in shown and "privacy" not in shown, shown
    assert s.visible("#command_shortcut"), "a match deep inside General shows"
    assert not s.visible("#autostart"), "a row that does not match steps aside"
    s.shot("98-settings-search.png")
    s.page.press("#q", "Escape")
    assert s.page.input_value("#q") == "" and s.text("#ptitle") == "General" and s.visible("#autostart")


def test_a_search_with_no_match_says_so(browser, base):
    s = Settings(browser, base)
    s.page.fill("#q", "zzzzqq")
    assert "Nothing matches" in s.text("#nores-text") and not s.visible("#autostart")
    s.page.keyboard.press("Control+k")
    assert s.page.evaluate("document.activeElement.id") == "q"


MEM = [
    {"id": 3, "text": "My manager is Sara Dupont", "enabled": False, "uses": 0},
    {"id": 2, "text": "Use British spelling", "enabled": True, "uses": 11},
    {"id": 1, "text": "I sign emails Best, Yassine", "enabled": True, "uses": 1},
]


def test_memory_tab_lists_adds_edits_pauses_deletes_and_forgets(browser, base):
    s = Settings(browser, base, memory_list=MEM, memory_add=MEM[:1], memory_update=MEM[1:], memory_enable=MEM, memory_delete=MEM[1:])
    s.tab("memory")
    assert s.text("#memory-count").lower() == "3 memories"
    rows = s.page.locator("#memory-list .row")
    assert rows.count() == 3
    assert "Paused" in rows.nth(0).inner_text() and "Used 11 times" in rows.nth(1).inner_text() and "Used once" in rows.nth(2).inner_text()
    assert s.page.is_checked("#memory_enabled")
    s.page.uncheck("#memory_enabled")
    assert s.calls("save_settings")[-1]["new"]["memory_enabled"] is False
    s.page.fill("#memory-new", "  I write warmly ")
    s.page.click("#memory-add")
    assert s.calls("memory_add")[-1] == {"text": "I write warmly"}
    assert s.page.input_value("#memory-new") == ""
    s.page.fill("#memory-new", "   ")
    s.page.click("#memory-add")
    assert len(s.calls("memory_add")) == 1, "an empty line is not sent"
    s.page.locator("#memory-list .memory-on").nth(0).click()
    assert s.calls("memory_enable")[-1] == {"id": 3, "on": True}
    s.page.locator("#memory-list .memory-edit").nth(1).click()
    s.page.fill(".memory-text", "Use American spelling")
    s.page.keyboard.press("Enter")
    assert s.calls("memory_update")[-1] == {"id": 2, "text": "Use American spelling"}
    s.page.locator("#memory-list .memory-delete").nth(0).click()
    assert s.calls("memory_delete")[-1] == {"id": 2}
    s.page.click("#memory-wipe")
    assert s.calls("memory_wipe") == [], "the first click only arms"
    s.page.click("#memory-wipe")
    assert len(s.calls("memory_wipe")) == 1
    assert s.text("#memory-count").lower() == "0 memories" and "Nothing remembered" in s.text("#memory-list")
    s.shot("29-settings-memory.png")


def test_memory_tab_is_empty_without_memories(browser, base):
    s = Settings(browser, base)
    s.tab("memory")
    assert "Nothing remembered" in s.text("#memory-list")



REMINDERS = [{"id": 1, "text": "call Karim", "at": 1767290400, "app": None}, {"id": 2, "text": "show my todo", "at": None, "app": "VS Code"}]


def test_voice_tab_lists_and_deletes_reminders(browser, base):
    s = Settings(browser, base, remind_list=REMINDERS, remind_delete=REMINDERS[1:])
    s.tab("voice")
    rows = s.page.locator("#remind-list .row")
    assert rows.count() == 2
    assert "call Karim" in rows.nth(0).inner_text()
    assert "When VS Code is open" in rows.nth(1).inner_text()
    s.page.locator("#remind-list .remind-delete").nth(0).click()
    assert s.calls("remind_delete")[-1] == {"id": 1}
    assert s.page.locator("#remind-list .row").count() == 1


def test_voice_tab_says_how_to_add_a_reminder(browser, base):
    s = Settings(browser, base)
    s.tab("voice")
    assert "No reminders" in s.text("#remind-list")

BUILTINS = [
    {"id": i, "prompt": p}
    for i, p in [("fix", "You fix spelling."), ("rewrite", "You rewrite text."), ("translate", "You translate text into {language}."), ("explain", "You explain."), ("summarize", "You summarize."), ("simplify", "You simplify."), ("examples", "Examples."), ("synonyms", "Synonyms.")]
]


def last_actions(s):
    return s.calls("save_settings")[-1]["new"]["actions"]


def test_actions_tab_edit_hide_restore_reset_and_custom(browser, base):
    s = Settings(browser, base, actions_info=BUILTINS)
    s.tab("actions")
    assert s.page.locator("#actions-builtin .row").count() == 8
    assert "Fix" in s.text("#actions-builtin .row >> nth=0")
    # hide, then restore: only the difference is stored, and nothing at all once restored
    s.page.locator("#actions-builtin .action-on").nth(4).click()
    assert last_actions(s)["overrides"] == {"summarize": {"hidden": True}}
    s.page.locator("#actions-builtin .action-on").nth(4).click()
    assert last_actions(s)["overrides"]["summarize"] == {"hidden": False}
    # edit a built-in: a new name and prompt are stored, the unchanged ones are not
    s.page.locator("#actions-builtin .action-edit").nth(1).click()
    assert s.visible("#actions-editor") and s.page.input_value("#action-name") == "Rewrite"
    assert s.page.input_value("#action-prompt") == "You rewrite text."
    s.page.fill("#action-name", "Polish")
    s.page.fill("#action-model", "gemini-2.5-pro")
    s.page.click("#action-save")
    o = last_actions(s)["overrides"]["rewrite"]
    assert o == {"hidden": False, "name": "Polish", "prompt": None, "provider": None, "model": "gemini-2.5-pro", "apps": []}
    assert not s.visible("#actions-editor")
    s.page.locator("#actions-builtin .action-edit").nth(1).click()
    s.page.click("#action-reset")
    assert "rewrite" not in last_actions(s)["overrides"], "reset stores nothing"
    # custom actions: add, edit, delete, renumber, limit
    s.page.click("#action-new")
    s.page.fill("#action-name", "Reply")
    s.page.fill("#action-prompt", "Write a polite reply in {language}.")
    s.page.uncheck("#action-replaces")
    s.page.select_option("#action-provider", "anthropic")
    s.page.click("#action-save")
    c = last_actions(s)["custom"]
    assert c == [{"id": "custom1", "name": "Reply", "prompt": "Write a polite reply in {language}.", "edit": False, "provider": "anthropic", "model": None, "apps": []}]
    s.page.locator("#actions-custom .action-delete").nth(0).click()
    assert last_actions(s)["custom"] == []
    s.shot("30-settings-actions.png")


def test_actions_custom_limit_and_refusal(browser, base):
    four = [{"id": f"custom{i}", "name": f"A{i}", "prompt": "p", "edit": True, "provider": None, "model": None} for i in range(1, 5)]
    s = Settings(browser, base, settings={"actions": {"overrides": {}, "custom": four}}, actions_info=BUILTINS)
    s.tab("actions")
    assert s.page.is_disabled("#action-new"), "four is the limit"
    s.page.locator("#actions-custom .action-delete").nth(1).click()
    assert [x["id"] for x in last_actions(s)["custom"]] == ["custom1", "custom2", "custom3"], "ids are renumbered"


THREADS = [
    {"id": 7, "title": "Invoice wording", "created": 1700000000000, "updated": 1700000500000, "model": ""},
    {"id": 5, "title": "Russian verbs", "created": 1699000000000, "updated": 1699000500000, "model": ""},
]


def test_history_tab_lists_searches_opens_deletes_and_wipes(browser, base):
    hits = [{"thread_id": 5, "message_id": 1, "thread_title": "Russian verbs", "snippet": "the \u0002verb\u0003 forms", "created": 1}] * 2
    s = Settings(browser, base, chat_threads=THREADS, chat_search=hits)
    s.tab("history")
    rows = s.page.locator("#history-list .row")
    assert rows.count() == 2 and "Invoice wording" in rows.nth(0).inner_text()
    s.page.locator("#history-list .history-open").nth(1).click()
    assert s.calls("open_chat_thread")[-1] == {"id": 5}
    s.page.fill("#history-q", "verb")
    s.page.wait_for_timeout(200)
    assert s.page.locator("#history-list .row").count() == 1, "one row per chat, not per message"
    assert "the verb forms" in s.text("#history-list")
    s.page.fill("#history-q", "")
    s.page.wait_for_timeout(200)
    s.page.locator("#history-list .history-delete").nth(0).click()
    assert s.calls("chat_delete")[-1] == {"id": 7}
    s.page.click("#history-wipe")
    assert s.calls("chat_wipe") == [], "the first click only arms"
    s.page.click("#history-wipe")
    assert len(s.calls("chat_wipe")) == 1
    s.shot("31-settings-history.png")


def test_history_tab_is_empty_without_chats(browser, base):
    s = Settings(browser, base)
    s.tab("history")
    assert "No chats yet" in s.text("#history-list")


def test_about_tab_shows_version_and_replays_the_tutorial(browser, base):
    s = Settings(browser, base, about_version="0.11.0")
    s.tab("about")
    assert "0.11.0" in s.text("#about-version")
    assert "does not update itself" in s.text("#about")
    assert "SIL Open Font License" in s.text("#about")
    s.page.click("#tutorial")
    assert len(s.calls("replay_tutorial")) == 1
    s.shot("32-settings-about.png")


def test_theme_choice_saves_and_applies_to_the_page(browser, base):
    s = Settings(browser, base, settings={"theme": "dark"})
    assert s.visible("#theme"), "the theme choice is at the top of General, not below the fold"
    assert s.page.get_attribute("#theme [data-theme=dark]", "aria-pressed") == "true"
    for _ in range(20):
        if s.page.evaluate("document.documentElement.dataset.theme") == "dark":
            break
        s.page.wait_for_timeout(100)
    assert s.page.evaluate("document.documentElement.dataset.theme") == "dark"
    s.page.click("#theme [data-theme=light]")
    assert s.calls("save_settings")[-1]["new"]["theme"] == "light"
    s.page.evaluate("window.__emit('theme://changed', 'light')")
    s.page.wait_for_timeout(100)
    assert s.page.evaluate("document.documentElement.dataset.theme") == "light", "a change from the tray or another window arrives live"


def test_conversations_rules_quiet_hours_and_digest(browser, base):
    s = Settings(browser, base, {"convo_enabled": True, "convo_always": ["whatsapp|mom"], "convo_never": [], "convo_auto_from": "", "convo_auto_to": "", "convo_digest_at": "21:00"}, tg_status={"linked": False, "bot": "", "paired": False, "code": "1"})
    s.tab("convo")
    rows = s.page.locator("#rule-list .rule")
    assert rows.count() == 1
    assert "mom" in rows.nth(0).inner_text() and "WhatsApp \u00b7 Always answer" in rows.nth(0).inner_text()
    assert s.page.input_value("#convo_digest_at") == "21:00"
    s.page.select_option("#rule-app", "telegram")
    s.page.fill("#rule-name", "  Karim   B ")
    s.page.select_option("#rule-kind", "never")
    s.page.click("#rule-add")
    saved = last_save(s, 1)
    assert saved["convo_never"] == ["telegram|karim b"] and saved["convo_always"] == ["whatsapp|mom"]
    s.page.fill("#convo_auto_from", "23:00")
    s.page.dispatch_event("#convo_auto_from", "change")
    assert last_save(s, 2)["convo_auto_from"] == "23:00"
    s.page.locator("#rule-list .rule-delete").nth(0).click()
    assert last_save(s, 3)["convo_always"] == []


def test_conversations_drafts_for_everyone_or_one_person(browser, base):
    s = Settings(browser, base, {"convo_enabled": True, "convo_always": ["whatsapp|sara"], "convo_never": [], "convo_draft_for": []}, tg_status={"linked": False, "bot": "", "paired": False, "code": "1"})
    s.tab("convo")
    assert not s.page.is_checked("#convo_draft")
    s.page.click("#convo_draft")
    assert last_save(s, 1)["convo_draft"] is True
    assert s.page.is_checked("#convo_media"), "voice notes and photos are understood by default"
    # One rule per person: a draft rule replaces Sara's "always".
    s.page.select_option("#rule-app", "whatsapp")
    s.page.fill("#rule-name", "Sara")
    s.page.select_option("#rule-kind", "draft")
    s.page.wait_for_timeout(900)  # the tab fades in
    s.page.locator(".rule-add:has(#rule-add)").scroll_into_view_if_needed()
    s.shot("convo-rule-add.png")
    assert s.page.locator(".rule-add:has(#rule-add) .help").bounding_box()["height"] < 40, "the help is not squeezed"
    add, card = s.page.locator("#rule-add").bounding_box(), s.page.locator(".rule-add:has(#rule-add)").bounding_box()
    assert add["x"] + add["width"] <= card["x"] + card["width"], "Add stays inside the card"
    s.page.click("#rule-add")
    saved = last_save(s, 2)
    assert saved["convo_draft_for"] == ["whatsapp|sara"] and saved["convo_always"] == []
    assert "WhatsApp \u00b7 Draft first" in s.text("#rule-list")
    s.page.locator("#rule-list .rule-delete").nth(0).click()
    assert last_save(s, 3)["convo_draft_for"] == []


CONVO_LOG = [
    {"id": 2, "at": 1767290400, "app": "whatsapp", "name": "Sara", "summary": "She'll call tomorrow.", "sent": ["hey!", "sure, tomorrow works"]},
    {"id": 1, "at": 1767200400, "app": "telegram", "name": "Karim", "summary": "You stopped Teko.", "sent": ["one sec"]},
]


def test_conversations_log_shows_what_teko_said_and_deletes(browser, base):
    s = Settings(browser, base, {"convo_enabled": True}, tg_status={"linked": False, "bot": "", "paired": False, "code": "1"}, convo_log=CONVO_LOG, convo_log_delete=CONVO_LOG[1:])
    s.tab("convo")
    rows = s.page.locator("#convo-log .convo-log-row")
    assert rows.count() == 2
    first = rows.nth(0).inner_text()
    assert "Sara \u00b7 WhatsApp" in first and "She'll call tomorrow." in first and "2 messages" in first
    assert "1 message" in rows.nth(1).inner_text()
    rows.nth(0).locator("summary").click()
    assert rows.nth(0).locator("li").all_inner_texts() == ["hey!", "sure, tomorrow works"]
    s.page.wait_for_timeout(900)  # the tab fades in
    rows.nth(0).scroll_into_view_if_needed()
    s.shot("convo-log.png")
    s.page.locator("#convo-log .convo-log-delete").nth(0).click()
    assert s.calls("convo_log_delete")[-1] == {"id": 2}
    assert s.page.locator("#convo-log .convo-log-row").count() == 1
    s.page.click("#convo-log-wipe")
    assert s.calls("convo_log_delete")[-1] == {"id": None}


def test_conversations_log_says_it_is_empty(browser, base):
    s = Settings(browser, base, {"convo_enabled": True}, tg_status={"linked": False, "bot": "", "paired": False, "code": "1"})
    s.tab("convo")
    assert "No conversations yet" in s.text("#convo-log")
    assert not s.page.is_visible("#convo-log-wipe")


def test_conversations_style_for_one_person(browser, base):
    s = Settings(browser, base, {"convo_enabled": True, "convo_person_styles": [{"key": "telegram|boss", "style": "formal, French"}]}, tg_status={"linked": False, "bot": "", "paired": False, "code": "1"})
    s.tab("convo")
    rows = s.page.locator("#pstyle-list .pstyle")
    assert rows.count() == 1 and "boss \u00b7 Telegram" in rows.nth(0).inner_text() and "formal, French" in rows.nth(0).inner_text()
    s.page.select_option("#pstyle-app", "whatsapp")
    s.page.fill("#pstyle-name", "  Mom ")
    s.page.fill("#pstyle-style", "warm, short, Darija")
    s.page.press("#pstyle-style", "Enter")
    assert last_save(s, 1)["convo_person_styles"] == [{"key": "telegram|boss", "style": "formal, French"}, {"key": "whatsapp|mom", "style": "warm, short, Darija"}]
    s.page.wait_for_timeout(900)  # the tab fades in
    s.page.locator("#pstyle-list").scroll_into_view_if_needed()
    s.shot("convo-person-style.png")
    s.page.locator("#pstyle-list .pstyle-delete").nth(0).click()
    assert last_save(s, 2)["convo_person_styles"] == [{"key": "whatsapp|mom", "style": "warm, short, Darija"}]


def test_conversations_calendar_links_and_forgets(browser, base):
    s = Settings(browser, base, {"convo_enabled": True}, tg_status={"linked": False, "bot": "", "paired": False, "code": "1"}, cal_status=False, cal_set=4, cal_forget=None)
    s.tab("convo")
    assert "Not linked" in s.text("label[for=cal-url]") and not s.page.is_visible("#cal-forget")
    assert s.page.get_attribute("#cal-url", "type") == "password", "the address is a secret"
    s.page.fill("#cal-url", "webcal://calendar.example.com/private/basic.ics")
    s.page.click("#cal-save")
    assert s.calls("cal_set") == [{"url": "webcal://calendar.example.com/private/basic.ics"}]
    s.page.wait_for_function("document.body.innerText.includes('4 busy times')")
    assert s.page.input_value("#cal-url") == ""
    s.page.wait_for_timeout(900)  # the tab fades in
    s.page.locator("#cal-url").scroll_into_view_if_needed()
    s.shot("convo-calendar.png")


def test_conversations_rules_say_teko_asks_without_any(browser, base):
    s = Settings(browser, base, {"convo_enabled": True}, tg_status={"linked": False, "bot": "", "paired": False, "code": "1"})
    s.tab("convo")
    assert "asks you about everyone" in s.text("#rule-list")


def test_conversations_tab_apps_style_and_phone(browser, base):
    s = Settings(browser, base, tg_status={"linked": False, "bot": "", "paired": False, "code": "4821"})
    s.tab("convo")
    assert s.page.is_checked("#convo_enabled") is False
    assert not s.visible("#convo-apps"), "the rest waits for the switch"
    s.page.click("#convo_enabled")
    assert last_save(s, 1)["convo_enabled"] is True
    s.page.evaluate("__responses.get_settings = {...__responses.get_settings, convo_enabled: true}")
    s.page.wait_for_selector("#convo-apps [data-convo-app]")
    names = s.page.locator("#convo-apps .label").all_inner_texts()
    assert names == ["WhatsApp", "Instagram", "Messenger", "Telegram"]
    assert "lock accounts" in s.text("#convo-apps")
    s.page.check("#convo-app-telegram")
    assert last_save(s, 2)["convo_apps"] == ["telegram"]
    s.page.evaluate("__responses.get_settings = {...__responses.get_settings, convo_apps: ['telegram']}")
    s.page.check("#convo-app-whatsapp")
    assert last_save(s, 3)["convo_apps"] == ["whatsapp", "telegram"], "kept in app order"
    s.page.fill("#convo_style", "short and warm")
    s.page.press("#convo_style", "Tab")
    assert last_save(s, 4)["convo_style"] == "short and warm"
    s.page.uncheck("#convo_note")
    assert last_save(s, 5)["convo_note"] is False
    # The phone: no token yet, so no pairing row; an empty Link says what to do.
    assert not s.visible("#tg-pair-row")
    s.page.click("#tg-save")
    assert not s.calls("tg_set_token")
    s.page.evaluate("__responses.tg_set_token = 'teko_rafet_bot'; __responses.tg_status = {linked: true, bot: 'teko_rafet_bot', paired: false, code: '4821'}")
    s.page.fill("#tg-token", "123:abc")
    s.page.click("#tg-save")
    s.page.wait_for_selector("#tg-pair-row:not([hidden])")
    assert s.calls("tg_set_token") == [{"token": "123:abc"}]
    assert s.page.input_value("#tg-token") == "", "the token never stays on screen"
    assert "/start 4821" in s.text("#tg-pair") and "@teko_rafet_bot" in s.text("#tg-pair")
    assert s.page.is_disabled("#tg-test")
    s.page.evaluate("__responses.tg_status = {linked: true, bot: 'teko_rafet_bot', paired: true, code: '4821'}")
    wait_for(s.page, "!document.getElementById('tg-test').disabled")
    assert s.text("#tg-state") == "Your phone is linked"
    s.page.click("#tg-test")
    assert s.calls("tg_test") == [None]
    no_raw_keys(s)
    s.shot("20-settings-convo.png")
    assert not s.errors, s.errors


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
                errs += take_violations()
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


def test_dictation_shortcut_and_switch_are_in_general(browser, base):
    s = Settings(browser, base)
    s.tab("general")
    assert s.text("#dictate_shortcut") == "Ctrl+Alt+M"
    assert s.page.is_checked("#dictate_enabled")
    s.page.uncheck("#dictate_enabled")
    assert s.calls("save_settings")[-1]["new"]["dictate_enabled"] is False


def test_highlight_shortcut_and_mouse_button_are_in_general(browser, base):
    s = Settings(browser, base)
    s.tab("general")
    assert s.text("#highlight_shortcut") == "Ctrl+Alt+P"
    assert s.page.input_value("#highlight_mouse") == "off"
    s.page.select_option("#highlight_mouse", "back")
    assert s.calls("save_settings")[-1]["new"]["highlight_mouse"] == "back"
    assert "side button" in s.page.inner_text("body").lower()


if __name__ == "__main__":
    main()
