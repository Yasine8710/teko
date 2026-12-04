"""Guide overlay tests: src/ui/guide.html with a stubbed window.__TAURI__.

Run: python tests/ui/test_guide.py   (screenshots go to results/ui/)
"""
import json
import pathlib
import re
import sys

from playwright.sync_api import sync_playwright

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parent))
from test_bubble import OPEN, OUT, STUB, serve, take_violations, wait_for  # noqa: E402

SHOW = {"n": 2, "say": "Click Personalization, then Background.", "from": {"x": 150, "y": 560}, "to": {"x": 640, "y": 220, "w": 180, "h": 44}}
TEXT_ONLY = {"n": 3, "say": "Scroll down until you see Themes.", "from": None, "to": None}


class Guide:
    def __init__(self, browser, base, state=None, lang="en", reduced=False):
        OPEN.append(self)
        self.page = browser.new_page(viewport={"width": 1000, "height": 640}, reduced_motion="reduce" if reduced else "no-preference")
        self.errors = []
        self.page.on("pageerror", lambda e: self.errors.append(str(e)))
        res = {"get_settings": {"ui_lang": lang}, "guide_state": state}
        self.page.add_init_script(STUB % json.dumps(res))
        self.page.goto(f"{base}/guide.html")
        self.page.wait_for_selector("#tip", state="attached")
        self.page.wait_for_timeout(150)

    def emit(self, name, payload):
        self.page.evaluate("([n, p]) => __emit(n, p)", [name, payload])

    def on(self, sel):
        return self.page.evaluate("s => document.querySelector(s).classList.contains('on')", sel)

    def box(self, sel):
        return self.page.evaluate("s => { const r = document.querySelector(s).getBoundingClientRect(); return [r.x, r.y, r.width, r.height]; }", sel)


def test_a_step_lights_the_control_as_kumo_lands_beside_it(browser, base):
    g = Guide(browser, base)
    g.emit("guide://show", SHOW)
    assert not g.on("#ring"), "the control lights up when Kumo lands, not before"
    wait_for(g.page, "document.querySelector('#ring').classList.contains('on')")
    assert g.page.inner_text("#num") == "Step 2"
    assert g.page.inner_text("#say") == "Click Personalization, then Background."
    assert g.on("#tip")
    ring = [float(g.page.get_attribute("#ring", a)) for a in ("x", "y", "width", "height")]
    assert ring == [635, 215, 190, 54], ring  # the control with 5 px around it
    assert g.page.evaluate("getComputedStyle(document.querySelector('#ring')).animationName").startswith("lit")
    assert not g.page.query_selector("#curve") and not g.page.query_selector("#comet"), "Kumo flies there: no drawn line"
    assert not g.on("#frame"), "only Do it for me frames the window"
    g.page.wait_for_timeout(500)
    g.page.screenshot(path=str(OUT / "97-guide-step.png"))


def test_the_tip_sits_below_the_control_and_stays_on_screen(browser, base):
    g = Guide(browser, base)
    g.emit("guide://show", SHOW)
    wait_for(g.page, "document.querySelector('#tip').classList.contains('on')")
    tip = g.box("#tip")
    assert tip[1] + tip[3] <= 220, "above the control when the cursor is below it, so it never covers the line"
    assert tip[0] >= 0 and tip[0] + tip[2] <= 1000
    high = dict(SHOW, **{"from": {"x": 150, "y": 60}})
    g.emit("guide://show", high)
    wait_for(g.page, "document.querySelector('#tip').classList.contains('on')")
    assert g.box("#tip")[1] >= 220 + 44, "below the control when the cursor is above it"
    near_top = dict(SHOW, to={"x": 640, "y": 30, "w": 180, "h": 44})
    g.emit("guide://show", near_top)
    wait_for(g.page, "document.querySelector('#tip').classList.contains('on')")
    assert g.box("#tip")[1] >= 30 + 44, "below when there is no room above"
    low = dict(SHOW, to={"x": 900, "y": 590, "w": 90, "h": 40})
    g.emit("guide://show", low)
    wait_for(g.page, "document.querySelector('#tip').classList.contains('on')")
    tip = g.box("#tip")
    assert tip[1] + tip[3] <= 590, "above the control when it is near the bottom"
    assert tip[0] + tip[2] <= 1000


def test_a_step_without_a_control_shows_only_the_tip(browser, base):
    g = Guide(browser, base)
    g.emit("guide://show", TEXT_ONLY)
    wait_for(g.page, "document.querySelector('#tip').classList.contains('on')")
    assert g.page.inner_text("#num") == "Step 3"
    assert not g.on("#ring")


def test_a_new_step_clears_the_old_one(browser, base):
    g = Guide(browser, base)
    g.emit("guide://show", SHOW)
    wait_for(g.page, "document.querySelector('#ring').classList.contains('on')")
    g.emit("guide://show", TEXT_ONLY)
    wait_for(g.page, "document.querySelector('#say').textContent.startsWith('Scroll')")
    assert not g.on("#ring")


def test_the_end_card_says_done_or_the_problem(browser, base):
    g = Guide(browser, base)
    g.emit("guide://end", {"ok": True, "text": "That's it. You're done."})
    wait_for(g.page, "document.querySelector('#end').classList.contains('on')")
    assert g.page.inner_text("#end-text") == "That's it. You're done."
    assert not g.page.evaluate("document.querySelector('#end').classList.contains('bad')")
    g.emit("guide://end", {"ok": False, "text": "I stopped waiting."})
    wait_for(g.page, "document.querySelector('#end').classList.contains('bad')")
    assert not g.on("#tip")


def test_a_page_that_loads_late_draws_the_last_event(browser, base):
    g = Guide(browser, base, state={"event": "guide://show", "payload": SHOW})
    wait_for(g.page, "document.querySelector('#tip').classList.contains('on')")
    assert g.page.inner_text("#say").startswith("Click Personalization")


def test_reduced_motion_lights_the_control_at_once_without_moving(browser, base):
    g = Guide(browser, base, reduced=True)
    g.emit("guide://show", {**SHOW, "frame": {"x": 400, "y": 120, "w": 560, "h": 460}})
    wait_for(g.page, "document.querySelector('#ring').classList.contains('on')")
    assert g.page.evaluate("getComputedStyle(document.querySelector('#ring')).animationName") == "none"
    assert g.page.evaluate("getComputedStyle(document.querySelector('#frame')).animationName") == "none"


def test_the_overlay_is_translated_and_has_no_raw_keys(browser, base):
    g = Guide(browser, base, lang="fr")
    g.emit("guide://show", SHOW)
    wait_for(g.page, "document.querySelector('#tip').classList.contains('on')")
    assert g.page.inner_text("#num") == "Étape 2"
    assert not re.findall(r"\bguide\.[a-z_.]+\b", g.page.inner_text("body"))


def test_only_the_choice_screen_and_the_confirm_card_take_clicks(browser, base):
    html = (pathlib.Path(__file__).parent.parent.parent / "src" / "ui" / "guide.html").read_text(encoding="utf-8")
    outside = re.sub(r'<div class="choose".*?\n  </div>\n', "", html, flags=re.S)
    outside = re.sub(r'<div class="confirm".*?\n  </div>\n', "", outside, flags=re.S)
    assert "pick-teko" in html and "pick-teko" not in outside
    assert "confirm-yes" in html and "confirm-yes" not in outside
    assert not re.search(r"<(input|button|a|textarea|select)\b", outside), "the rest of the overlay is drawn, never clicked"



def test_the_choice_deals_two_cards_and_sends_the_pick(browser, base):
    g = Guide(browser, base)
    g.emit("guide://choose", {"goal": "change my wallpaper"})
    wait_for(g.page, "document.querySelector('#choose').classList.contains('on')")
    assert g.on("#dim")
    g.page.wait_for_timeout(900)  # let the cards land (hidden text reads as empty)
    assert g.page.inner_text("#choose-q") == "How do you want to do it?"
    assert "change my wallpaper" in g.page.inner_text("#goal")
    assert "Show me" in g.page.inner_text("#pick-click") and "Do it for me" in g.page.inner_text("#pick-teko")
    g.page.screenshot(path=str(OUT / "97-guide-choose.png"))
    g.page.click("#always")
    g.page.click("#pick-teko")
    calls = [a for c, a in g.page.evaluate("__calls") if c == "guide_choice"]
    assert calls[0] == {"mode": "", "always": True}, calls
    assert calls[-1] == {"mode": "teko", "always": True}, calls


def test_the_pick_animates_and_the_choice_goes_away(browser, base):
    g = Guide(browser, base)
    g.emit("guide://choose", {"goal": "x"})
    wait_for(g.page, "document.querySelector('#choose').classList.contains('on')")
    g.emit("guide://picked", {"mode": "click"})
    assert g.page.evaluate("document.querySelector('#pick-click').classList.contains('picked')")
    assert g.page.evaluate("document.querySelector('#pick-teko').classList.contains('gone')")
    wait_for(g.page, "!document.querySelector('#choose').classList.contains('on') && !document.querySelector('#dim').classList.contains('on')")


def test_a_late_page_shows_the_choice(browser, base):
    g = Guide(browser, base, state={"event": "guide://choose", "payload": {"goal": "x"}})
    wait_for(g.page, "document.querySelector('#choose').classList.contains('on')")


def test_a_step_left_to_the_person_says_your_turn(browser, base):
    g = Guide(browser, base)
    g.emit("guide://show", {**SHOW, "by": "yours"})
    wait_for(g.page, "document.querySelector('#tip').classList.contains('on')")
    assert g.page.inner_text("#badge-text") == "Your turn"
    assert g.page.evaluate("document.querySelector('#badge').classList.contains('yours')")
    g.emit("guide://show", SHOW)
    assert not g.on("#badge"), "Show me steps have no badge"


WIN = {"x": 400, "y": 120, "w": 560, "h": 460}
DRIVE = {**SHOW, "by": "teko", "drive": True, "read": 0, "frame": WIN}


def glide(g, style, to=(730, 242), ms=300):
    g.emit("guide://move", {"from": {"x": 150, "y": 560}, "to": {"x": to[0], "y": to[1]}, "ctrl": {"x": 400, "y": 450}, "ms": ms, "style": style})


def fx(g, expr):
    return g.page.evaluate(f"(() => {{ const f = window.__fx; return {expr}; }})()")


def test_do_it_for_me_frames_the_window_and_lights_the_control_at_once(browser, base):
    g = Guide(browser, base)
    g.emit("guide://show", {**DRIVE, "style": "comet"})
    assert g.on("#ring"), "Kumo stays put in Do it for me: the control lights at once"
    assert g.on("#frame")
    assert g.box("#frame") == [400, 120, 560, 460]
    assert g.page.inner_text("#frame") == "Teko is doing it · Esc to stop"
    assert not g.page.is_visible("#badge"), "no countdown bar: the glide shows what comes"
    assert g.page.evaluate("document.body.dataset.style") == "comet"
    g.emit("guide://show", {**DRIVE, "style": "comet"})
    assert g.on("#frame"), "the frame stays between steps"
    g.emit("guide://end", {"ok": True, "text": "That's it. You're done."})
    assert not g.on("#frame"), "the frame goes when Teko is done"


def test_a_caption_shows_only_while_its_step_runs(browser, base):
    g = Guide(browser, base)
    g.emit("guide://think", {"at": {"x": 150, "y": 560}, "style": "comet"})
    assert g.on("#looking") and not g.on("#tip"), "no caption while Teko reads the window"
    assert g.page.inner_text("#looking") == "Looking at the window…"
    x, y, w, h = g.box("#looking")
    assert 150 < x and x + w <= 1000 and y + h <= 640, "beside the pointer, on screen"
    g.emit("guide://show", {**DRIVE, "style": "comet"})
    wait_for(g.page, "document.querySelector('#tip').classList.contains('on')")
    assert not g.on("#looking"), "the caption comes with its step"
    assert not g.page.evaluate("document.querySelector('#tip').classList.contains('done')")
    g.emit("guide://tap", {"at": {"x": 730, "y": 242}, "n": 2, "style": "comet"})
    assert g.page.evaluate("document.querySelector('#tip').classList.contains('done')"), "a tick when the click lands"
    assert "✓" in g.page.evaluate("getComputedStyle(document.querySelector('#num'), '::after').content")
    g.emit("guide://think", {"at": {"x": 730, "y": 242}, "style": "comet"})
    assert not g.on("#tip"), "the done step's caption goes while Teko looks again"
    assert g.on("#frame"), "the window frame stays"
    g.emit("guide://show", {**DRIVE, "n": 3, "style": "comet"})
    assert not g.page.evaluate("document.querySelector('#tip').classList.contains('done')"), "a new step starts without a tick"
    g.emit("guide://end", {"ok": True, "text": "That's it. You're done."})
    assert not g.on("#looking")


def test_the_looking_note_reads_in_french(browser, base):
    g = Guide(browser, base, lang="fr")
    g.emit("guide://think", {"at": {"x": 950, "y": 620}, "style": "halo"})
    assert g.page.inner_text("#looking") == "Je regarde la fenêtre…"
    x, y, w, h = g.box("#looking")
    assert x + w <= 1000 and y + h <= 640, "kept on screen near the corner"


def test_comet_draws_a_tail_along_the_glide_and_a_ring_on_each_click(browser, base):
    g = Guide(browser, base)
    g.emit("guide://think", {"at": {"x": 150, "y": 560}, "style": "comet"})
    assert fx(g, "f.think && f.think.x") == 150, "the spinning arc waits on the pointer"
    g.emit("guide://show", {**DRIVE, "style": "comet"})
    glide(g, "comet")
    assert fx(g, "f.think") is None, "the arc goes when the pointer moves"
    g.page.wait_for_timeout(120)
    mid = fx(g, "f.last")
    assert 150 < mid["x"] < 730 and mid["y"] != 560, f"half way along the arc: {mid}"
    assert fx(g, "f.trail.length") > 2, "a tail follows the pointer"
    g.page.screenshot(path=str(OUT / "98-guide-comet.png"))
    wait_for(g.page, "window.__fx.glide === null")
    assert fx(g, "f.last") == {"x": 730, "y": 242}, "it ends exactly on the control"
    g.emit("guide://tap", {"at": {"x": 730, "y": 242}, "n": 1, "style": "comet"})
    assert fx(g, "f.rings.length") == 1
    assert fx(g, "f.stops.length") == 0, "numbered stops are Route map's"
    wait_for(g.page, "window.__fx.rings.length === 0 && window.__fx.trail.length === 0")


def test_route_map_keeps_the_path_and_numbers_each_stop(browser, base):
    g = Guide(browser, base)
    g.emit("guide://show", {**DRIVE, "style": "route"})
    glide(g, "route", ms=120)
    wait_for(g.page, "window.__fx.glide === null")
    g.emit("guide://tap", {"at": {"x": 730, "y": 242}, "n": 1, "style": "route"})
    glide(g, "route", to=(520, 400), ms=120)
    wait_for(g.page, "window.__fx.glide === null")
    g.emit("guide://tap", {"at": {"x": 520, "y": 400}, "n": 2, "style": "route"})
    g.page.wait_for_timeout(700)
    assert [s["n"] for s in fx(g, "f.stops")] == [1, 2]
    assert fx(g, "f.route.length") > 4, "the path stays drawn after the glide"
    assert g.page.evaluate("getComputedStyle(document.querySelector('#ring')).fill") == "none", "an outline only"
    g.page.screenshot(path=str(OUT / "98-guide-route.png"))
    g.emit("guide://end", {"ok": True, "text": "That's it. You're done."})
    assert g.page.evaluate("document.querySelector('#trail').classList.contains('fade')"), "the map fades out at the end"
    wait_for(g.page, "window.__fx.stops.length === 0 && window.__fx.route.length === 0")


def test_halo_rides_on_the_pointer_with_a_name_tag(browser, base):
    g = Guide(browser, base)
    g.emit("guide://show", {**DRIVE, "style": "halo"})
    glide(g, "halo", ms=150)
    wait_for(g.page, "window.__fx.glide === null && document.querySelector('#halo').classList.contains('on')")
    g.page.wait_for_timeout(250)
    assert g.page.evaluate("getComputedStyle(document.querySelector('#halo')).transform") == "matrix(1, 0, 0, 1, 730, 242)"
    assert g.page.inner_text("#halo .tag") == "Teko"
    g.emit("guide://tap", {"at": {"x": 730, "y": 242}, "n": 1, "style": "halo"})
    assert g.page.evaluate("document.querySelector('#halo').classList.contains('tap')"), "the glow squeezes on a click"
    g.page.screenshot(path=str(OUT / "98-guide-halo.png"))
    g.emit("guide://show", {**DRIVE, "style": "comet"})
    glide(g, "comet", ms=50)
    g.page.wait_for_timeout(100)
    assert not g.page.evaluate("document.querySelector('#halo').classList.contains('on')"), "only Halo shows the tag"


def test_a_risky_button_waits_for_a_yes_on_a_card_beside_it(browser, base):
    g = Guide(browser, base)
    g.emit("guide://show", {**DRIVE, "say": "Submit the lab", "style": "comet"})
    g.emit("guide://confirm", {"name": "Submit lab", "to": {"x": 640, "y": 220, "w": 180, "h": 44}})
    assert g.on("#confirm")
    wait_for(g.page, "document.querySelector('#confirm-q').innerText.length > 0")  # it fades in
    assert g.page.inner_text("#confirm-q") == "Press “Submit lab”?"
    assert "never sends, submits, pays or deletes without you" in g.page.inner_text("#confirm")
    x, y, w, h = g.box("#confirm")
    assert x >= 820 + 14 and x + w <= 1000 or x + w <= 640 - 14, f"beside the button, not over it: {x, w}"
    assert 0 <= y and y + h <= 640
    assert fx(g, "f.attn") is not None, "the pulse says: your turn"
    g.page.screenshot(path=str(OUT / "98-guide-confirm.png"))
    g.page.click("#confirm-yes")
    g.page.click("#confirm-no")
    calls = [a for c, a in g.page.evaluate("__calls") if c == "guide_confirm"]
    assert calls == [{"yes": True}, {"yes": False}], calls
    g.emit("guide://confirmed", {})
    assert not g.on("#confirm")
    assert fx(g, "f.attn") is None


def test_the_confirm_card_reads_in_french(browser, base):
    g = Guide(browser, base, lang="fr")
    g.emit("guide://confirm", {"name": "Envoyer", "to": {"x": 640, "y": 220, "w": 180, "h": 44}})
    wait_for(g.page, "document.querySelector('#confirm-q').innerText.length > 0")
    assert g.page.inner_text("#confirm-q") == "Appuyer sur « Envoyer » ?"
    assert "Pas maintenant" in g.page.inner_text("#confirm-no")


def test_tour_text_writes_itself_in_each_picked_way_within_its_time(browser, base):
    g = Guide(browser, base)
    say = "Issues: the to-do list. Report a bug here."
    for kind, mark in (("stream", ".ts"), ("typewriter", ".caret"), ("words", ".tw"), ("decode", ".td")):
        g.emit("guide://show", {**DRIVE, "say": say, "style": "comet", "text": kind, "type_ms": 600})
        assert g.page.evaluate("document.querySelector('#say').dataset.text") == kind
        assert g.page.evaluate(f"!!document.querySelector('#say {mark}')"), f"{kind} draws its own way"
        if kind == "typewriter":
            g.page.wait_for_timeout(120)
            got = g.page.evaluate("document.querySelector('#say').textContent")
            assert 0 < len(got) < len(say), f"typewriter is part way after 120 ms: {got!r}"
        g.page.wait_for_timeout(750)
        assert g.page.evaluate("document.querySelector('#say').textContent") == say, f"{kind} done in type_ms"
        if kind == "words":
            assert g.page.evaluate("[...document.querySelectorAll('#say .tw')].every(w => w.classList.contains('in'))")
        if kind == "decode":
            assert not g.page.evaluate("!!document.querySelector('#say .scramble')"), "every letter locked"
    g.emit("guide://show", {**DRIVE, "say": say, "style": "comet", "text": "nonsense", "type_ms": 300})
    assert g.page.evaluate("document.querySelector('#say').dataset.text") == "stream", "unknown is the default"


def test_a_new_step_stops_the_old_text_writing(browser, base):
    g = Guide(browser, base)
    g.emit("guide://show", {**DRIVE, "say": "A long first stop that is still writing", "text": "typewriter", "type_ms": 2000})
    g.page.wait_for_timeout(100)
    g.emit("guide://show", {**DRIVE, "say": "Second.", "text": "typewriter", "type_ms": 200})
    g.page.wait_for_timeout(2100)
    assert g.page.evaluate("document.querySelector('#say').textContent") == "Second.", "the old writer never comes back"


def test_reduced_motion_writes_the_text_at_once(browser, base):
    g = Guide(browser, base, reduced=True)
    g.emit("guide://show", {**DRIVE, "say": "At once.", "text": "decode", "type_ms": 2000})
    assert g.page.evaluate("document.querySelector('#say').textContent") == "At once."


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
