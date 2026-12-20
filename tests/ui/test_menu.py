"""Choice menu UI tests (ring and dial) and Orbit's key rules, on src/ui/bubble.html.

Run: python tests/ui/test_menu.py   (screenshots go to results/ui/)
"""
import json
import pathlib
import sys
import time

from playwright.sync_api import sync_playwright

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parent))
from test_bubble import Bubble, OPEN, OUT, _answered, serve, take_violations, text_state, views, wait_for  # noqa: E402

SIZE = (900, 800)
LABELS = ["Fix", "Rewrite", "Translate", "Explain", "Summarize", "Simplify", "Examples", "Synonyms", "Screenshot", "Screen text", "Ask"]


def menu(browser, base, style="ring", custom=(), room=None, **kw):
    state = text_state(menu_style=style, actions=views(custom=custom))
    b = Bubble(browser, base, state, menu=True, size=SIZE, **kw)
    if room:
        b.page.evaluate("r => { window.__room = r; }", room)
        b.emit("bubble://open", state)
    b.page.wait_for_selector(".mi.on")
    b.page.wait_for_timeout(900)  # bloom done, menu live
    return b


def items(b):
    """Each choice: label, key badge, selected, visible box centre in window pixels."""
    return b.page.evaluate("""() => [...document.querySelectorAll('.mi')].map((el) => {
      const g = el.querySelector('.g').getBoundingClientRect();
      return { label: el.querySelector('.label').textContent, key: el.querySelector('.badge').textContent,
        on: el.classList.contains('on'), cx: g.left + g.width / 2, cy: g.top + g.height / 2, w: g.width, h: g.height,
        scale: getComputedStyle(el).scale };
    })""")


def anchor(b):
    return b.page.evaluate("""() => { const r = document.querySelector('.menu-stage').getBoundingClientRect(); return { x: r.left, y: r.top }; }""")


def selected(b):
    return [i["label"] for i in items(b) if i["on"]]


def runs(b):
    return [c["action"] for c in b.calls("run_action")]


def need_of(b):
    return b.calls("bubble_menu_place")[-1]["need"]


def test_ring_opens_with_the_best_fit_selected_and_ask_last(browser, base):
    b = menu(browser, base)
    got = items(b)
    assert [i["label"] for i in got] == LABELS
    assert selected(b) == ["Fix"], "Enter on a fresh menu picks the first choice, like Orbit"
    assert [i["key"] for i in got] == [str(n) for n in range(1, 10)] + ["", ""]
    assert b.page.evaluate("document.body.classList.contains('menu-phase')")
    assert b.page.evaluate("getComputedStyle(document.getElementById('bubble')).visibility") == "hidden"
    assert len(b.calls("bubble_menu_room")) == 1 and len(b.calls("bubble_menu_place")) == 1
    seen = len(b.calls("bubble_resize"))
    b.page.wait_for_timeout(300)
    assert len(b.calls("bubble_resize")) == seen, "the card does not move the window while the menu is up"
    assert runs(b) == []
    b.shot("70-menu-ring.png")


def sounds(b):
    return [a["name"] for a in b.calls("sfx")]


def test_the_menu_makes_its_sounds_once_each(browser, base):
    b = menu(browser, base)
    assert sounds(b) == ["bloom"], "opening blooms; the first highlight is silent"
    b.page.keyboard.press("ArrowDown")
    b.page.keyboard.press("ArrowDown")
    assert sounds(b) == ["bloom", "tick", "tick"]
    b.page.keyboard.press("ArrowUp")
    b.page.keyboard.press("ArrowUp")
    b.page.keyboard.press("ArrowUp")  # wraps to the last choice: still one tick per move
    assert sounds(b).count("tick") == 5
    b.page.keyboard.press("Enter")
    b.page.wait_for_selector(".bubble.shown")
    assert sounds(b)[-1] == "pick" and sounds(b).count("pick") == 1


def test_a_resting_pointer_and_a_repeated_pick_stay_silent(browser, base):
    b = menu(browser, base)
    got = items(b)
    b.page.mouse.move(got[2]["cx"], got[2]["cy"], steps=4)
    assert selected(b) == ["Translate"]
    before = sounds(b).count("tick")
    b.page.mouse.move(got[2]["cx"] + 1, got[2]["cy"], steps=2)
    b.page.mouse.move(got[2]["cx"] - 1, got[2]["cy"], steps=2)
    assert sounds(b).count("tick") == before, "moving within one choice does not tick again"
    b.page.keyboard.press("Digit3")
    b.page.keyboard.press("Digit3")
    wait_for(b.page, "window.__calls.some((c) => c[0] === 'run_action')")
    assert sounds(b).count("pick") == 1


def test_only_the_first_nine_choices_have_numbers(browser, base):
    b = menu(browser, base, custom=[(1, "Tweet"), (2, "Email")])
    got = items(b)
    assert len(got) == 13 and [i["key"] for i in got][9:] == [""] * 4
    b.page.keyboard.press("Digit9")
    wait_for(b.page, "window.__calls.some((c) => c[0] === 'run_action')")
    assert runs(b) == [{"kind": "run", "id": "custom1"}], "9 picks the ninth choice"


def test_orbit_keys_pick_move_and_close(browser, base):
    b = menu(browser, base)
    b.page.keyboard.press("Enter")
    b.page.wait_for_selector(".bubble.shown")
    assert runs(b) == [{"kind": "run", "id": "fix"}]

    b = menu(browser, base)
    b.page.keyboard.press("3")
    wait_for(b.page, "window.__calls.some((c) => c[0] === 'run_action')")
    assert runs(b) == [{"kind": "run", "id": "translate"}]

    b = menu(browser, base)
    for key in ["ArrowDown", "ArrowRight", "ArrowUp"]:
        b.page.keyboard.press(key)
    assert selected(b) == ["Rewrite"], "down, right, up from the first: 1, 2, 1"
    b.page.keyboard.press("ArrowUp")
    b.page.keyboard.press("ArrowUp")
    assert selected(b) == ["Ask"], "up wraps from the first to the last"
    b.page.keyboard.press("ArrowLeft")
    assert selected(b) == ["Screen text"]
    b.page.keyboard.press("ArrowRight")
    b.page.keyboard.press("ArrowRight")
    assert selected(b) == ["Fix"], "down wraps from the last to the first"
    b.page.keyboard.press("ArrowUp")
    b.page.keyboard.press("Enter")
    b.page.wait_for_selector(".bubble.shown")
    assert runs(b) == [], "Ask opens the card and runs nothing"
    assert b.page.evaluate("document.activeElement.id") == "ask"

    b = menu(browser, base)
    b.page.keyboard.press("Escape")
    wait_for(b.page, "window.__calls.some((c) => c[0] === 'bubble_close')")
    assert runs(b) == []


def test_keys_orbit_does_not_have_do_nothing_in_the_menu(browser, base):
    b = menu(browser, base)
    for key in ["0", "f", "t", "Tab", "Control+Alt+V", "Control+Alt+C"]:
        b.page.keyboard.press(key)
    b.page.wait_for_timeout(300)
    assert runs(b) == [] and b.calls("bubble_close") == [] and b.calls("bubble_replace") == []
    assert selected(b) == ["Fix"] and len(items(b)) == 11


def test_digits_follow_the_physical_key_so_azerty_works(browser, base):
    b = menu(browser, base)
    # On AZERTY the unshifted top-row key 2 types "é"; Orbit's hotkey is the physical key.
    b.page.evaluate("document.dispatchEvent(new KeyboardEvent('keydown', { key: 'é', code: 'Digit2', bubbles: true }))")
    wait_for(b.page, "window.__calls.some((c) => c[0] === 'run_action')")
    assert runs(b) == [{"kind": "run", "id": "rewrite"}]


def test_ctrl_alt_d_dismisses_the_menu(browser, base):
    b = menu(browser, base)
    b.page.evaluate("document.dispatchEvent(new KeyboardEvent('keydown', { key: 'd', code: 'KeyD', ctrlKey: true, altKey: true, bubbles: true }))")
    wait_for(b.page, "window.__calls.some((c) => c[0] === 'bubble_close')")


def test_ring_geometry_keeps_clear_of_pebble_and_each_other(browser, base):
    for custom in [(), [(1, "Tweet"), (2, "Email"), (3, "Reply"), (4, "Slack")]]:
        b = menu(browser, base, custom=custom)
        a, got = anchor(b), items(b)
        need = need_of(b)
        for i in got:
            assert ((i["cx"] - a["x"]) ** 2 + (i["cy"] - a["y"]) ** 2) ** 0.5 >= 32 + 23, f"{i['label']} touches Pebble"
            assert -1 <= i["cx"] - i["w"] / 2 and i["cx"] + i["w"] / 2 <= need[0] + need[1] + 1, "inside the window"
            assert -1 <= i["cy"] - i["h"] / 2 and i["cy"] + i["h"] / 2 <= need[2] + need[3] + 1
        for n, x in enumerate(got):
            y = got[(n + 1) % len(got)]
            assert ((x["cx"] - y["cx"]) ** 2 + (x["cy"] - y["cy"]) ** 2) ** 0.5 >= 46, f"{x['label']} overlaps {y['label']}"


def test_ring_pointer_waits_for_real_movement_then_picks_by_direction(browser, base):
    b = menu(browser, base)
    a, got = anchor(b), items(b)
    # The pointer is already near Pebble when the menu opens: resting there must not change the pick.
    b.page.mouse.move(a["x"] + 50, a["y"])
    b.page.mouse.move(a["x"] + 53, a["y"] + 2)
    assert selected(b) == ["Fix"]
    target = got[2]
    b.page.mouse.move(target["cx"], target["cy"], steps=4)
    assert selected(b) == ["Translate"]
    b.page.mouse.click(target["cx"], target["cy"])
    wait_for(b.page, "window.__calls.some((c) => c[0] === 'run_action')")
    assert runs(b) == [{"kind": "run", "id": "translate"}]


CORNERS = {
    "bottom-right": {"left": 1800, "right": 60, "up": 960, "down": 60, "half": 32},
    "top-left": {"left": 60, "right": 1800, "up": 60, "down": 960, "half": 32},
    "bottom-left": {"left": 60, "right": 1800, "up": 960, "down": 60, "half": 32},
    "right-edge": {"left": 1800, "right": 60, "up": 480, "down": 480, "half": 32},
}


def test_every_choice_stays_on_screen_when_pebble_sits_in_a_corner(browser, base):
    for style in ["ring", "dial"]:
        for where, room in CORNERS.items():
            b = menu(browser, base, style, room=room)
            need = need_of(b)
            assert need[0] <= room["left"] and need[1] <= room["right"] and need[2] <= room["up"] and need[3] <= room["down"], (style, where, need)
            a = anchor(b)
            shown = [i for i in items(b) if i["scale"] in ("none", "") or float(i["scale"]) > 0.01]
            for i in shown:
                # window edges are the screen edges here: the window is exactly `need` around Pebble
                assert i["cx"] - i["w"] / 2 >= a["x"] - need[0] - 1 and i["cx"] + i["w"] / 2 <= a["x"] + need[1] + 1, (style, where, i)
                assert i["cy"] - i["h"] / 2 >= a["y"] - need[2] - 1 and i["cy"] + i["h"] / 2 <= a["y"] + need[3] + 1, (style, where, i)
                assert ((i["cx"] - a["x"]) ** 2 + (i["cy"] - a["y"]) ** 2) ** 0.5 >= 32 + 23, f"{style} {where}: {i['label']} touches Pebble"
            if style != "arc":
                for n, x in enumerate(shown):
                    for y in shown[n + 1:]:
                        assert ((x["cx"] - y["cx"]) ** 2 + (x["cy"] - y["cy"]) ** 2) ** 0.5 >= 46 * 0.72, f"{style} {where}: {x['label']} overlaps {y['label']}"
                say = b.page.evaluate("() => { const r = document.querySelector('.menu-say').getBoundingClientRect(); return [r.left, r.top, r.right, r.bottom]; }")
                assert say[0] >= a["x"] - need[0] - 1 and say[2] <= a["x"] + need[1] + 1, (style, where, say)
                assert say[1] >= a["y"] - need[2] - 1 and say[3] <= a["y"] + need[3] + 1, (style, where, say)
                for i in shown:
                    clear = say[2] <= i["cx"] - i["w"] / 2 or say[0] >= i["cx"] + i["w"] / 2 or say[3] <= i["cy"] - i["h"] / 2 or say[1] >= i["cy"] + i["h"] / 2
                    assert clear, f"{style} {where}: the name covers {i['label']}"
            if where == "bottom-right":
                b.shot(f"73-menu-{style}-corner.png")
            b.page.close()
            OPEN.remove(b)


def test_a_corner_ring_still_picks_by_direction(browser, base):
    b = menu(browser, base, room=CORNERS["bottom-right"])
    a, got = anchor(b), items(b)
    assert all(i["cx"] <= a["x"] + 30 and i["cy"] <= a["y"] + 30 for i in got), "the ring fans up and to the left"
    b.page.mouse.move(a["x"] - 50, a["y"] - 50)
    b.page.mouse.move(a["x"] - 53, a["y"] - 52)
    target = got[4]
    b.page.mouse.move(target["cx"], target["cy"], steps=4)
    assert selected(b) == [target["label"]]


def test_arrows_move_the_way_they_point_when_the_ring_is_a_fan(browser, base):
    """Owner report 2026-12-12: with Kumo at an edge the ring fans in rows and Right jumped
    up and back by list order. Each arrow now goes to a choice on that side, or stays."""
    step = {"ArrowRight": (1, 0), "ArrowLeft": (-1, 0), "ArrowUp": (0, -1), "ArrowDown": (0, 1)}
    for where in ["bottom-left", "bottom-right"]:
        b = menu(browser, base, room=CORNERS[where])
        for k in ["ArrowRight", "ArrowRight", "ArrowUp", "ArrowLeft", "ArrowDown", "ArrowUp", "ArrowUp"]:
            before = next(i for i in items(b) if i["on"])
            b.page.keyboard.press(k)
            after = next(i for i in items(b) if i["on"])
            dx, dy = step[k]
            moved = (after["cx"] - before["cx"]) * dx + (after["cy"] - before["cy"]) * dy
            assert after["label"] == before["label"] or moved > 4, f"{where} {k}: {before['label']} -> {after['label']} went the wrong way"
            side = (after["cx"] - before["cx"]) * dy - (after["cy"] - before["cy"]) * dx
            assert abs(side) <= max(abs(moved), 1) * 1.5, f"{where} {k}: {before['label']} -> {after['label']} mostly sideways"
        b.page.close()
        OPEN.remove(b)


def test_the_wheel_steps_round_the_ring_and_wraps(browser, base):
    """#254: the mouse wheel steps the Ring selection; a click still runs the choice."""
    b = menu(browser, base)
    first = selected(b)
    a = anchor(b)
    b.page.mouse.move(a["x"], a["y"])  # over Kumo: the pointer itself picks nothing
    b.page.mouse.wheel(0, 120)
    b.page.wait_for_timeout(200)
    order = [i["label"] for i in items(b)]
    assert selected(b) == [order[(order.index(first[0]) + 1) % len(order)]]
    b.page.mouse.wheel(0, -120)
    b.page.mouse.wheel(0, -120)
    b.page.wait_for_timeout(200)
    assert selected(b) == [order[(order.index(first[0]) - 1) % len(order)]], "up goes back and wraps"
    assert not b.errors


def test_dial_shows_five_turns_with_arrows_and_wheel(browser, base):
    b = menu(browser, base, "dial")
    visible = lambda: [i["label"] for i in items(b) if float(i["scale"] or 0) > 0.01]
    assert sorted(visible()) == sorted(["Screen text", "Ask", "Fix", "Rewrite", "Translate"]), "two each side of the notch"
    assert selected(b) == ["Fix"]
    b.page.keyboard.press("ArrowRight")
    b.page.wait_for_timeout(500)
    assert selected(b) == ["Rewrite"]
    assert b.text(".menu-say").startswith("Rewrite")
    a = anchor(b)
    rewrite = [i for i in items(b) if i["label"] == "Rewrite"][0]
    assert rewrite["cy"] < a["y"] - 60 and abs(rewrite["cx"] - a["x"]) < 6, "the selected choice sits at the notch above Kumo"
    b.page.mouse.move(a["x"] + 200, a["y"])
    b.page.mouse.wheel(0, 120)
    b.page.wait_for_timeout(500)
    assert selected(b) == ["Translate"]
    b.page.mouse.wheel(0, -120)
    b.page.mouse.wheel(0, -120)
    b.page.wait_for_timeout(500)
    assert selected(b) == ["Fix"]
    b.page.keyboard.press("ArrowLeft")
    b.page.wait_for_timeout(500)
    assert selected(b) == ["Ask"], "Left turns back, wrapping"
    b.shot("72-menu-dial.png")
    b.page.keyboard.press("5")
    wait_for(b.page, "window.__calls.some((c) => c[0] === 'run_action')")
    assert runs(b) == [{"kind": "run", "id": "summarize"}], "a digit picks that numbered choice even when it is hidden"


def test_a_corner_dial_turns_away_from_the_edge_and_arrows_still_turn_it(browser, base):
    b = menu(browser, base, "dial", room=CORNERS["bottom-right"])
    first = selected(b)
    b.page.keyboard.press("ArrowRight")
    b.page.wait_for_timeout(450)
    assert selected(b) != first, "arrows turn a corner dial too (it is never a fan)"


def test_removed_or_unknown_styles_fall_back_to_the_ring(browser, base):
    for wanted in ["arc", "hexagon"]:
        b = menu(browser, base, wanted)
        assert b.page.get_attribute(".menu-stage", "data-style") == "ring", wanted
        b.page.close()
        OPEN.remove(b)


def test_a_pick_hands_the_window_to_the_card(browser, base):
    b = menu(browser, base)
    resizes = len(b.calls("bubble_resize"))
    b.page.keyboard.press("Enter")
    b.page.wait_for_selector(".bubble.shown")
    assert not b.page.evaluate("document.body.classList.contains('menu-phase')")
    assert b.page.evaluate("document.querySelector('.menu-stage').children.length") == 0
    assert len(b.calls("bubble_resize")) > resizes and b.calls("bubble_resize")[-1]["w"] > 368
    assert "Thinking" in b.text("#status") and SELECTION_IN_QUOTE in b.text("#quote")


def test_reduced_motion_still_works_and_is_quick(browser, base):
    b = menu(browser, base, reduced=True)
    t0 = time.time()
    b.page.keyboard.press("Enter")
    wait_for(b.page, "window.__calls.some((c) => c[0] === 'run_action')", timeout=2000)
    assert time.time() - t0 < 1.0


def test_untouched_menu_closes_itself_after_ten_seconds(browser, base):
    b = menu(browser, base)
    b.page.clock.install()
    b.emit("bubble://open", text_state())  # reopen under the fake clock
    b.page.wait_for_selector(".mi.on")
    b.page.clock.run_for(9000)
    assert b.calls("bubble_close") == []
    b.page.clock.run_for(2000)
    assert len(b.calls("bubble_close")) == 1


def test_answer_box_chords_are_orbits(browser, base):
    b = Bubble(browser, base, text_state(notice="no_key"))
    b.page.keyboard.press("Control+Alt+S")
    assert len(b.calls("open_settings")) == 1, "Ctrl+Alt+S opens Settings when the notice offers the fix"
    ok = Bubble(browser, base, text_state())
    ok.page.keyboard.press("Control+Alt+S")
    assert ok.calls("open_settings") == [], "and does nothing otherwise"
    _answered(ok, text="Copy me.", key="f")
    ok.page.keyboard.press("Control+Alt+C")
    assert ok.calls("copy_text")[-1] == {"text": "Copy me."}
    ok.page.keyboard.press("Control+Alt+V")
    assert len(ok.calls("bubble_replace")) == 1
    ok.page.keyboard.press("Tab")
    assert len(ok.calls("bubble_replace")) == 2, "Tab stays as a quiet extra"
    # by physical key: AltGr layouts report another character for the same key
    ok.page.evaluate("document.dispatchEvent(new KeyboardEvent('keydown', { key: '©', code: 'KeyC', ctrlKey: true, altKey: true, bubbles: true }))")
    assert len(ok.calls("copy_text")) == 2
    foot = ok.text(".foot")
    assert "Ctrl+Alt+V" in foot and "Ctrl+Alt+C" in foot and "Esc" in ok.text("header"), "Esc lives in the header"
    ok.page.keyboard.press("Control+Alt+D")
    assert len(ok.calls("bubble_close")) == 1


def test_ctrl_enter_sends_a_typed_question(browser, base):
    b = Bubble(browser, base, text_state())
    b.page.fill("#ask", "what does it mean?")
    b.page.keyboard.press("Control+Enter")
    assert runs(b)[-1] == {"kind": "ask", "question": "what does it mean?"}


SELECTION_IN_QUOTE = "Our meeting is moved"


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
