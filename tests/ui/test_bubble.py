"""Bubble UI tests: src/ui/bubble.html with a stubbed window.__TAURI__, headless msedge.

Run: python tests/ui/test_bubble.py   (screenshots go to results/ui/)
"""
import functools
import http.server
import io
import os
import json
import pathlib
import re
import sys
import threading
import time

from playwright.sync_api import sync_playwright

ROOT = pathlib.Path(__file__).resolve().parents[2]
UI = ROOT / "src" / "ui"
OUT = ROOT / "results" / "ui"

STUB = """
window.__calls = [];
window.__handlers = {};
window.__responses = %s;
window.__TAURI__ = {
  core: { invoke(cmd, args) {
    __calls.push([cmd, args ?? null]);
    const r = __responses[cmd];
    if (r && r.reject !== undefined) return Promise.reject(r.reject);
    return Promise.resolve(r ?? null);
  } },
  event: {
    listen(name, cb) { (__handlers[name] ||= []).push(cb); return Promise.resolve(() => {}); },
    emit(name, payload) { (__handlers[name] || []).forEach((cb) => cb({ payload })); return Promise.resolve(); },
  },
};
window.__emit = (n, p) => window.__TAURI__.event.emit(n, p);
"""

# A small stand-in for the Rust language search (name, native name or exact code).
LANG_FAKE = """
(() => {
  const inner = window.__TAURI__.core.invoke;
  const L = [
    { code: 'ar', name: 'Arabic', native: 'العربية', rtl: true },
    { code: 'fr', name: 'French', native: 'Français', rtl: false },
    { code: 'de', name: 'German', native: 'Deutsch', rtl: false },
  ];
  window.__TAURI__.core.invoke = (cmd, args) => {
    if (cmd !== 'search_languages') return inner(cmd, args);
    __calls.push([cmd, args]);
    const q = args.query.trim().toLowerCase();
    return Promise.resolve(L.filter((l) => !q || l.name.toLowerCase().includes(q) || l.native.toLowerCase().includes(q) || l.code === q));
  };
})();
"""

# What the app's window code does for the menu: report the room around Pebble, then place a window
# of the asked size with Pebble's centre at (need left, need up).
MENU_FAKE = """
(() => {
  const inner = window.__TAURI__.core.invoke;
  window.__room = { left: 700, right: 700, up: 500, down: 500, half: 32 };
  window.__TAURI__.core.invoke = (cmd, args) => {
    if (cmd === 'bubble_menu_room') { __calls.push([cmd, null]); return Promise.resolve(window.__room); }
    if (cmd === 'bubble_menu_place') { __calls.push([cmd, args]); return Promise.resolve({ x: args.need[0], y: args.need[2] }); }
    return inner(cmd, args);
  };
})();
"""

# Stands in for whatever app is under the bubble, so screenshots show the real contrast.
BACKDROP = "html{height:100%;background:radial-gradient(120% 90% at 20% 10%,#2c3644,#161b22 70%)!important}"

SELECTION = "Our meeting is moved to thursday becuase the client cant come on monday."
FIXED = "Our meeting is moved to Thursday because the client can't come on Monday."


# Pages are served under the same content security policy the app ships with, so a page that
# breaks it (an inline script, a remote file) fails its test instead of the live app.
CSP = json.loads((ROOT / "src" / "app" / "tauri.conf.json").read_text(encoding="utf-8"))["app"]["security"]["csp"]
VIOLATIONS = []


def wait_for(page, expression, timeout=30000):
    """Waits until the JavaScript expression is truthy. Playwright's own wait_for_function
    evaluates a string, which the page's policy forbids, so this polls through the protocol."""
    deadline = time.time() + timeout / 1000
    while time.time() < deadline:
        if page.evaluate(expression):
            return
        time.sleep(0.05)
    raise TimeoutError(f"still false after {timeout} ms: {expression}")


def take_violations():
    """Policy violations the browser reported since the last call."""
    time.sleep(0.05)
    out, VIOLATIONS[:] = list(VIOLATIONS), []
    return [f"CSP violation: {v}" for v in out]


def serve():
    class Quiet(http.server.SimpleHTTPRequestHandler):
        def log_message(self, *args):
            pass

        def end_headers(self):
            # Tauri puts a nonce in style-src, and the browser then ignores 'unsafe-inline' there.
            policy = CSP.replace("style-src 'self'", "style-src 'self' 'nonce-harness'", 1)
            self.send_header("Content-Security-Policy", f"{policy}; report-uri /__csp")
            super().end_headers()

        def send_head(self):
            # Tauri also adds the nonce to every inline <style> in the pages it serves.
            path = self.translate_path(self.path)
            if not path.endswith(".html") or not os.path.isfile(path):
                return super().send_head()
            body = pathlib.Path(path).read_bytes().replace(b"<style", b'<style nonce="harness"')
            self.send_response(200)
            self.send_header("Content-Type", "text/html; charset=utf-8")
            self.send_header("Content-Length", str(len(body)))
            self.end_headers()
            return io.BytesIO(body)

        def do_POST(self):
            body = self.rfile.read(int(self.headers.get("Content-Length", 0)))
            VIOLATIONS.append(body.decode("utf-8", "replace")[:300])
            self.send_response(204)
            self.end_headers()

    handler = functools.partial(Quiet, directory=str(UI))
    srv = http.server.ThreadingHTTPServer(("127.0.0.1", 0), handler)
    threading.Thread(target=srv.serve_forever, daemon=True).start()
    return srv


def diff_segs(old, new):
    """Same shape as teko_core::diff::word_diff for this one-word-per-change sample."""
    a, b = old.split(" "), new.split(" ")
    segs = []
    for i, (x, y) in enumerate(zip(a, b)):
        sep = " " if i < len(a) - 1 else ""
        if x == y:
            segs.append({"kind": "same", "text": x + sep})
        else:
            segs += [{"kind": "del", "text": x}, {"kind": "ins", "text": y}, {"kind": "same", "text": sep}]
    return [s for s in segs if s["text"]]


OPEN = []  # every Bubble of the current test, checked for page errors


class Bubble:
    def __init__(self, browser, base, state, menu=False, size=(420, 460), reduced=False, **responses):
        OPEN.append(self)
        self.page = browser.new_page(viewport={"width": size[0], "height": size[1]}, device_scale_factor=2,
                                     reduced_motion="reduce" if reduced else "no-preference")
        self.errors = []
        self.page.on("pageerror", lambda e: self.errors.append(str(e)))
        res = {"bubble_state": state, "bubble_resize": {"flip_x": False, "flip_y": False}}
        res.update(responses)
        self.page.add_init_script(STUB % json.dumps(res))
        self.page.add_init_script(LANG_FAKE)
        self.page.add_init_script(MENU_FAKE)
        self.page.goto(f"{base}/bubble.html")
        # A constructable stylesheet: the page's policy (with Tauri's nonce) blocks an injected <style>.
        self.page.evaluate("css => { const s = new CSSStyleSheet(); s.replaceSync(css); document.adoptedStyleSheets = [...document.adoptedStyleSheets, s]; }", BACKDROP)
        if not state.get("voice") and (state.get("mode") == "text" or (not state.get("shot") and not state.get("notice"))):
            # A selection opens the choice menu first. Tests about the card go through the Ask
            # choice, which leads to the card with nothing run yet.
            if not menu:
                self.to_card()
        if not menu:
            self.page.wait_for_selector(".bubble.shown")

    def to_card(self):
        """From the open menu to the card with nothing run: the last choice is Ask."""
        self.page.wait_for_selector(".mi.on")
        self.page.wait_for_timeout(700)  # the menu must be live before it takes keys
        self.page.keyboard.press("ArrowLeft")
        self.page.keyboard.press("Enter")
        self.page.wait_for_selector(".bubble.shown")

    def calls(self, cmd):
        return [a for c, a in self.page.evaluate("__calls") if c == cmd]

    def emit(self, name, payload):
        self.page.evaluate("([n, p]) => __emit(n, p)", [name, payload])

    def last_run_id(self):
        return self.calls("run_action")[-1]["id"]

    def shot(self, name):
        self.page.wait_for_timeout(350)  # entrance spring settles
        self.page.screenshot(path=str(OUT / name))

    def text(self, sel):
        return self.page.inner_text(sel)

    def visible(self, sel):
        return self.page.is_visible(sel)


KEYS = {"fix": "f", "rewrite": "r", "translate": "t", "explain": "e", "summarize": "s", "simplify": "i", "examples": "x", "synonyms": "y"}
KINDS = {"fix": "edit", "rewrite": "edit", "translate": "translate", "explain": "answer", "summarize": "answer",
         "simplify": "edit", "examples": "answer", "synonyms": "answer"}


def views(order=("fix", "rewrite", "translate", "explain", "summarize", "simplify", "examples", "synonyms"), custom=()):
    """The action list the app sends: best fit first, the first four are chips."""
    out = [{"id": i, "label": None, "key": KEYS[i], "kind": KINDS[i]} for i in order]
    out += [{"id": f"custom{n}", "label": name, "key": str(n), "kind": "edit"} for n, name in custom]
    for n, v in enumerate(out):
        v["primary"] = n < 4
    return out


def text_state(**kw):
    return {"lang": "en", "mode": "text", "selection": SELECTION, "notice": None, "actions": views(), **kw}


def ask_state(**kw):
    return {"lang": "en", "mode": "ask", "selection": "", "notice": None, "actions": views(), "finder": False, **kw}


def no_raw_keys(b):
    body = b.page.inner_text("#bubble")
    raw = re.findall(r"\b[a-z]+\.[a-z_]+\b", body)
    assert not raw, f"untranslated keys: {raw}"


def test_text_mode_open(browser, base):
    b = Bubble(browser, base, text_state())
    assert [b.visible(f'.chip[data-key="{k}"]') for k in "frte"] == [True] * 4
    assert b.text("#chips").replace("\n", " ").split() == ["F", "Fix", "R", "Rewrite", "T", "Translate", "▾", "E", "Explain", "More"]
    assert not b.visible("#more"), "the other actions wait behind More"
    assert SELECTION in b.text("#quote")
    assert b.page.evaluate("document.activeElement.id") == "ask"
    assert not b.visible(".actions") and not b.visible("#answer")
    sizes = b.calls("bubble_resize")
    assert sizes and sizes[-1]["w"] > 368 and sizes[-1]["h"] > 100, sizes
    assert "Continue" not in b.text("#bubble")
    no_raw_keys(b)
    b.shot("01-text-open.png")


def test_fix_streams_then_diff_then_tab_replaces(browser, base):
    b = Bubble(browser, base, text_state())
    b.page.keyboard.press("f")
    run = b.calls("run_action")[-1]
    assert run["action"] == {"kind": "run", "id": "fix"}, run
    assert b.page.input_value("#ask") == "", "F must not type into Ask"
    rid = run["id"]
    for piece in ["Our meeting is moved ", "to Thursday because ", "the client"]:
        b.emit("ai://delta", {"id": rid, "text": piece})
    assert b.text("#answer") == "Our meeting is moved to Thursday because the client"
    assert b.page.get_attribute("#bubble", "data-mood") == "thinking"
    assert "Thinking" in b.text("#status")
    assert not b.visible(".actions"), "no buttons while streaming"
    b.shot("02-fix-streaming.png")
    b.emit("ai://done", {"id": rid, "text": FIXED, "diff": diff_segs(SELECTION, FIXED)})
    # Before and after: your text shows what went out, the result shows only the new text.
    assert b.page.locator("#quote del").all_inner_texts() == ["thursday", "becuase", "cant", "monday."]
    assert b.page.locator("#answer ins").all_inner_texts() == ["Thursday", "because", "can't", "Monday."]
    assert b.text("#answer") == FIXED and b.page.locator("#answer del").count() == 0
    assert b.text("#you-lbl") == "Your text" and b.text("#result-lbl") == "Result"
    assert "primary" not in b.page.get_attribute("#copy", "class"), "Replace is the one primary button"
    assert b.visible("#replace") and b.visible("#copy")
    assert b.text("#status") == "Fixed"
    assert b.page.get_attribute("#bubble", "data-mood") == "happy"
    no_raw_keys(b)
    b.shot("03-fix-diff.png")
    b.page.keyboard.press("Tab")
    assert len(b.calls("bubble_replace")) == 1
    b.page.click("#copy")
    assert b.calls("copy_text")[-1] == {"text": FIXED}
    assert b.text("#copy") == "Copied"


def test_answers_render_markdown_as_safe_elements(browser, base):
    b = Bubble(browser, base, text_state(), size=(520, 820))
    b.page.keyboard.press("e")
    rid = b.last_run_id()
    md = (
        "A **CDN** keeps *copies* near you.\n\n### Why\n- **Faster** pages\n- Less load\n\n"
        "1. One\n2. Two\n\nRun `npm i` then:\n```\n<script>window.__pwned=1</script>\n```\n---\n<b>not bold</b>"
    )
    b.emit("ai://delta", {"id": rid, "text": md[:40]})
    assert b.page.locator("#answer strong").all_inner_texts() == ["CDN"], "markdown shows while streaming"
    b.emit("ai://done", {"id": rid, "text": md, "diff": None})
    b.page.wait_for_selector("#copy", state="visible")
    a = b.page.locator("#answer")
    assert a.locator("h4").all_inner_texts() == ["Why"]
    assert a.locator("ul li").all_inner_texts() == ["Faster pages", "Less load"]
    assert a.locator("ol li").all_inner_texts() == ["One", "Two"]
    assert a.locator("em").all_inner_texts() == ["copies"] and a.locator("p code").all_inner_texts() == ["npm i"]
    assert a.locator("pre code").inner_text() == "<script>window.__pwned=1</script>"
    assert a.locator("script, b").count() == 0 and "<b>not bold</b>" in b.text("#answer")
    assert b.page.evaluate("window.__pwned") is None
    assert "**" not in b.text("#answer") and "###" not in b.text("#answer")
    assert b.text("#result-lbl") == "Answer" and "primary" in b.page.get_attribute("#copy", "class")
    b.page.click("#copy")
    copied = b.calls("copy_text")[-1]
    assert copied["text"] == md, "Copy keeps the answer as written"
    assert "<strong>CDN</strong>" in copied["html"] and "<h4>Why</h4>" in copied["html"], "and as HTML for apps that paste formatting"
    assert "<script" not in copied["html"] and "class=" not in copied["html"]
    b.shot("05-markdown-answer.png")


def test_try_again_runs_the_same_request(browser, base):
    b = Bubble(browser, base, ask_state())
    b.page.fill("#ask", "what is a CDN?")
    b.page.press("#ask", "Enter")
    first = b.calls("run_action")[-1]
    assert b.text("#you-lbl") == "You asked" and b.text("#quote") == "what is a CDN?"
    with_text = Bubble(browser, base, text_state())
    with_text.page.fill("#ask", "what does it mean?")
    with_text.page.press("#ask", "Enter")
    assert with_text.text("#you-lbl") == "Your text" and with_text.text("#quote") == SELECTION.strip()
    assert not b.visible("#retry"), "nothing to try again while it streams"
    b.emit("ai://done", {"id": first["id"], "text": "A network.", "diff": None})
    b.page.click("#retry")
    again = b.calls("run_action")[-1]
    assert again["action"] == first["action"] and again["id"] != first["id"]
    assert b.text("#answer") == "" and b.text("#quote") == "what is a CDN?"


def test_continue_in_chat_appears_after_an_answer(browser, base):
    b = Bubble(browser, base, text_state())
    assert not b.visible("#to-chat"), "nothing to continue before an answer"
    b.page.keyboard.press("e")
    rid = b.last_run_id()
    assert not b.visible("#to-chat"), "not while streaming"
    b.emit("ai://done", {"id": rid, "text": "It means rescheduled.", "diff": None})
    b.page.wait_for_selector("#to-chat", state="visible")
    assert b.text("#to-chat") == "Continue in chat"
    b.shot("09-continue-in-chat.png")
    b.page.click("#to-chat")
    assert len(b.calls("continue_in_chat")) == 1


def test_more_expands_the_other_actions(browser, base):
    b = Bubble(browser, base, text_state())
    b.page.click(".more-btn")
    assert b.visible("#more") and b.page.get_attribute(".more-btn", "aria-expanded") == "true"
    assert b.text("#more").replace("\n", " ").split() == ["S", "Summarize", "I", "Simplify", "X", "Examples", "Y", "Synonyms"]
    b.shot("12-more-actions.png")
    b.page.click('#more .chip[data-id="summarize"]')
    assert b.calls("run_action")[-1]["action"] == {"kind": "run", "id": "summarize"}
    b.page.click(".more-btn")
    assert not b.visible("#more")


def test_only_visible_chips_have_keys(browser, base):
    b = Bubble(browser, base, text_state())
    b.page.keyboard.type("yes")
    assert b.page.input_value("#ask") == "yes" and b.calls("run_action") == [], "Y is a letter while More is closed"
    b = Bubble(browser, base, text_state())
    b.page.click(".more-btn")
    b.page.keyboard.press("y")
    assert b.calls("run_action")[-1]["action"] == {"kind": "run", "id": "synonyms"}
    assert b.page.locator('.chip[data-id="synonyms"].on').count() == 1


def test_chip_order_follows_the_list_and_custom_names_show(browser, base):
    word = views(order=("synonyms", "examples", "translate", "explain", "fix", "rewrite", "summarize", "simplify"),
                 custom=[(1, "Tweet")])
    b = Bubble(browser, base, text_state(selection="serendipity", actions=word))
    assert b.page.locator("#chips .chip[data-id]").evaluate_all("c => c.map(x => x.dataset.id)") == ["synonyms", "examples", "translate", "explain"]
    b.page.click(".more-btn")
    assert "Tweet" in b.text("#more") and b.visible('#more .chip[data-key="1"]')
    b.page.keyboard.press("1")
    assert b.calls("run_action")[-1]["action"] == {"kind": "run", "id": "custom1"}
    b.shot("13-word-actions.png")


def test_answer_actions_never_offer_replace_edit_actions_do(browser, base):
    b = Bubble(browser, base, text_state())
    b.page.click(".more-btn")
    b.page.keyboard.press("s")
    rid = b.last_run_id()
    b.emit("ai://done", {"id": rid, "text": "A short summary.", "diff": None})
    b.page.wait_for_selector("#copy", state="visible")
    assert not b.visible("#replace") and b.text("#status") == ""
    b.page.keyboard.press("i")
    rid = b.last_run_id()
    b.emit("ai://done", {"id": rid, "text": "Simple words.", "diff": diff_segs(SELECTION, FIXED)})
    b.page.wait_for_selector("#replace", state="visible")
    assert b.text("#status") == "Simplified"


def test_no_actions_in_ask_mode(browser, base):
    b = Bubble(browser, base, ask_state())
    assert b.page.locator("#chips .chip").count() == 0 and not b.visible("#more")
    b.page.keyboard.type("fresh")
    assert b.page.input_value("#ask") == "fresh" and b.calls("run_action") == []


def test_the_ring_opens_with_no_selection_with_the_same_actions_and_finder(browser, base):
    b = Bubble(browser, base, ask_state(finder=True), menu=True)
    b.page.wait_for_selector(".mi.on")
    labels = b.page.locator(".mi .label").all_inner_texts()
    with_text = Bubble(browser, base, text_state(finder=True), menu=True)
    with_text.page.wait_for_selector(".mi.on")
    assert labels == with_text.page.locator(".mi .label").all_inner_texts(), "same ring with or without a selection"
    assert labels[-4:] == ["Finder", "Screenshot", "Screen text", "Ask"]
    assert not b.visible("#ask"), "no text box until a choice is made"
    b.page.wait_for_timeout(700)
    for _ in range(4):
        b.page.keyboard.press("ArrowLeft")
    b.page.keyboard.press("Enter")
    wait_for(b.page, "window.__calls.some((c) => c[0] === 'finder_open')")
    assert b.calls("run_action") == []


def test_screenshot_and_screen_text_start_their_pickers_from_the_ring(browser, base):
    for steps, command in [(3, "screen_shot"), (2, "screen_pick")]:
        b = Bubble(browser, base, text_state(finder=True), menu=True)
        b.page.wait_for_selector(".mi.on")
        b.page.wait_for_timeout(700)
        for _ in range(steps):
            b.page.keyboard.press("ArrowLeft")
        b.page.keyboard.press("Enter")
        wait_for(b.page, f"window.__calls.some((c) => c[0] === '{command}')")
        assert b.calls("run_action") == []


def test_a_missing_windows_voice_names_the_language_and_opens_speech_settings(browser, base):
    b = Bubble(browser, base, text_state())
    b.emit("bubble://notice", "no_voice:ar")
    b.page.wait_for_selector(".notice.on")
    assert "Windows has no Arabic voice" in b.page.inner_text("#notice-text")
    b.page.click("#notice button")
    assert b.calls("open_target") == [{"kind": "speech"}]


def test_a_copied_screenshot_says_so_without_the_ring(browser, base):
    b = Bubble(browser, base, ask_state(notice="shot_copied"))
    b.page.wait_for_selector(".notice.on.ok")
    assert b.page.inner_text("#notice-text") == "Screenshot copied. Paste it anywhere."
    assert not b.visible(".mi")


def test_an_action_chosen_with_nothing_selected_waits_for_the_text(browser, base):
    b = Bubble(browser, base, ask_state(), menu=True)
    b.page.wait_for_selector(".mi.on")
    b.page.wait_for_timeout(700)
    b.page.keyboard.press("Enter")  # the first choice: Fix
    b.page.wait_for_selector(".bubble.shown")
    assert "Fix" in b.page.get_attribute("#ask", "placeholder") and b.calls("run_action") == []
    b.page.fill("#ask", "this are wrong")
    b.page.keyboard.press("Enter")
    wait_for(b.page, "window.__calls.some((c) => c[0] === 'run_action')")
    q = b.calls("run_action")[0]["action"]
    assert q["kind"] == "ask" and q["question"].startswith("Fix this text:") and q["question"].endswith("this are wrong")


def test_a_website_or_keys_action_runs_at_once_with_its_own_icon(browser, base):
    """#258 #259 #260: no AI, so nothing to type first; the menu draws the action's icon."""
    plain = {"id": "custom1", "label": "Search", "key": "1", "kind": "answer", "does": "website", "icon": "search", "primary": False}
    b = Bubble(browser, base, ask_state(actions=[plain, *views()]), menu=True)
    b.page.wait_for_selector(".mi.on")
    b.page.wait_for_timeout(700)
    d = b.page.evaluate("[...document.querySelectorAll('.mi')].find((e) => e.textContent.includes('Search')).querySelector('path').getAttribute('d')")
    assert d.startswith("M10 4a6 6 0 100 12 6 6 0 000-12zM15 15l5 5M8 10h4"), "the search icon, not the default sparkle"
    b.page.keyboard.press("Enter")  # the first choice: Search
    wait_for(b.page, "window.__calls.some((c) => c[0] === 'run_action')")
    assert b.calls("run_action")[0]["action"] == {"kind": "run", "id": "custom1"}


def test_translate_caret_picks_another_language_for_one_run(browser, base):
    b = Bubble(browser, base, text_state())
    assert b.visible(".chip.caret")
    b.page.click(".chip.caret")
    b.page.wait_for_selector("#lang-pop .langpick-item")
    assert b.page.locator("#lang-pop .langpick-item").all_inner_texts() == ["Arabic\nالعربية", "French\nFrançais", "German\nDeutsch"]
    b.page.fill("#lang-pop input", "f")
    assert b.calls("run_action") == [], "letters typed in the language box are not action keys"
    wait_for(b.page, "document.querySelectorAll('#lang-pop .langpick-item').length === 1")
    b.shot("14-translate-languages.png")
    b.page.keyboard.press("Enter")
    assert b.calls("run_action")[-1]["action"] == {"kind": "run", "id": "translate", "target_lang": "French"}
    assert not b.visible("#lang-pop")


def test_esc_in_the_language_box_closes_only_the_box(browser, base):
    b = Bubble(browser, base, text_state())
    b.page.click(".chip.caret")
    b.page.wait_for_selector("#lang-pop .langpick-item")
    b.page.keyboard.press("Escape")
    assert not b.visible("#lang-pop") and b.calls("bubble_close") == []
    b.page.keyboard.press("Escape")
    assert len(b.calls("bubble_close")) == 1


def test_no_caret_when_translate_is_hidden(browser, base):
    b = Bubble(browser, base, text_state(actions=views(order=("fix", "rewrite", "explain"))))
    assert not b.visible(".chip.caret")


def _answered(b, text="Our meeting is on Thursday.", key="e"):
    b.page.keyboard.press(key)
    rid = b.last_run_id()
    b.emit("ai://done", {"id": rid, "text": text, "diff": None})
    b.page.wait_for_selector("#copy", state="visible")
    return rid


def test_follow_up_after_an_answer_is_its_own_kind(browser, base):
    b = Bubble(browser, base, text_state())
    b.page.fill("#ask", "plain question")
    b.page.press("#ask", "Enter")
    assert b.calls("run_action")[-1]["action"] == {"kind": "ask", "question": "plain question"}, "no answer yet: a normal ask"
    rid = b.last_run_id()
    b.emit("ai://done", {"id": rid, "text": "An answer.", "diff": None})
    b.page.wait_for_selector("#copy", state="visible")
    assert b.page.get_attribute("#ask", "placeholder") == "Ask a follow-up…"
    b.page.fill("#ask", "and in French?")
    b.page.press("#ask", "Enter")
    assert b.calls("run_action")[-1]["action"] == {"kind": "follow_up", "question": "and in French?"}
    assert b.text("#answer") == "", "the new answer replaces the old one"
    b.shot("15-follow-up.png")


def test_esc_empties_a_started_follow_up_before_closing(browser, base):
    b = Bubble(browser, base, text_state())
    _answered(b)
    b.page.fill("#ask", "half a question")
    b.page.press("#ask", "Escape")
    assert b.page.input_value("#ask") == "" and b.calls("bubble_close") == []
    b.page.press("#ask", "Escape")
    assert len(b.calls("bubble_close")) == 1


def test_long_answers_collapse_and_expand(browser, base):
    b = Bubble(browser, base, text_state())
    _answered(b, text="\n".join(f"Line {n} of a long answer" for n in range(1, 25)))
    assert b.visible("#expand") and b.text("#expand") == "Show full answer"
    assert "collapsed" in b.page.get_attribute("#answer", "class")
    b.shot("16-collapsed-answer.png")
    b.page.click("#expand")
    assert "collapsed" not in b.page.get_attribute("#answer", "class") and b.text("#expand") == "Show less"
    b.page.click("#expand")
    assert "collapsed" in b.page.get_attribute("#answer", "class")
    short = Bubble(browser, base, text_state())
    _answered(short)
    assert not short.visible("#expand")


def test_copy_has_a_shortcut_once_there_is_an_answer(browser, base):
    b = Bubble(browser, base, text_state())
    b.page.keyboard.press("Control+Alt+C")
    assert b.calls("copy_text") == [], "nothing to copy yet"
    _answered(b, text="Copy me.")
    b.page.keyboard.press("Control+Alt+C")
    assert b.calls("copy_text")[-1] == {"text": "Copy me.", "html": "<p>Copy me.</p>"}
    assert b.page.get_attribute("#copy", "title") == "Copy (Ctrl+Alt+C)"


SELECT_JS = """([a, b]) => {
  const root = document.getElementById('answer');
  const walk = document.createTreeWalker(root, NodeFilter.SHOW_TEXT);
  const at = (n) => { walk.currentNode = root; for (let t; (t = walk.nextNode()); ) { if (n <= t.length) return [t, n]; n -= t.length; } };
  const r = document.createRange(); r.setStart(...at(a)); r.setEnd(...at(b));
  getSelection().removeAllRanges(); getSelection().addRange(r);
}"""


def _select(b, word, nth=0):
    text = b.page.evaluate("document.getElementById('answer').textContent")
    at = text.index(word) if nth == 0 else [i for i in range(len(text)) if text.startswith(word, i)][nth]
    b.page.evaluate(SELECT_JS, [at, at + len(word)])
    wait_for(b.page, "!document.getElementById('fmt-bar').hidden")


def test_formatting_toolbar_on_selected_result_words(browser, base):
    b = Bubble(browser, base, text_state())
    b.page.keyboard.press("f")
    rid = b.last_run_id()
    b.emit("ai://done", {"id": rid, "text": FIXED, "diff": diff_segs(SELECTION, FIXED)})
    b.page.wait_for_selector("#replace", state="visible")
    assert not b.visible("#fmt-bar"), "nothing selected: no toolbar"
    _select(b, "Thursday")
    bar = b.page.locator("#fmt-bar button")
    assert [bar.nth(i).get_attribute("aria-label") for i in range(5)] == ["Bold", "Italic", "List", "Heading", "Clear formatting"]
    sel_top = b.page.evaluate("getSelection().getRangeAt(0).getBoundingClientRect().top")
    box = b.page.locator("#fmt-bar").bounding_box()
    assert box["y"] + box["height"] <= sel_top + 1, "the toolbar sits above the words"
    b.shot("40-format-toolbar.png")
    b.page.click("#fmt-bar [data-fmt=bold]")
    assert b.page.locator("#answer strong").all_inner_texts() == ["Thursday"]
    assert b.page.evaluate("getSelection().toString()") == "Thursday", "the words stay selected"
    assert b.text("#answer") == FIXED, "formatting never changes the words"
    b.page.click("#fmt-bar [data-fmt=bold]")
    assert b.page.locator("#answer strong").count() == 0, "a second Bold takes it off"
    b.page.click("#fmt-bar [data-fmt=italic]")
    assert b.page.locator("#answer em").all_inner_texts() == ["Thursday"]
    b.page.click("#copy")
    copied = b.calls("copy_text")[-1]
    assert copied["text"] == FIXED and "<em>Thursday</em>" in copied["html"] and "<ins>" not in copied["html"]
    b.page.keyboard.press("Tab")
    replaced = b.calls("bubble_replace")[-1]
    assert replaced["text"] == FIXED and "<em>Thursday</em>" in replaced["html"]
    _select(b, "client")
    b.page.click("#fmt-bar [data-fmt=list]")
    assert b.page.locator("#answer ul li").count() == 1
    b.page.click("#copy")
    assert b.calls("copy_text")[-1]["text"] == "- " + FIXED
    b.page.click("#fmt-bar [data-fmt=list]")
    assert b.page.locator("#answer ul").count() == 0, "a second List turns it back"
    b.page.click("#fmt-bar [data-fmt=heading]")
    assert b.page.locator("#answer h4").count() == 1
    b.page.click("#fmt-bar [data-fmt=clear]")
    assert b.page.locator("#answer h4, #answer em, #answer strong").count() == 0
    assert b.text("#answer") == FIXED
    b.page.evaluate("getSelection().removeAllRanges()")
    wait_for(b.page, "document.getElementById('fmt-bar').hidden")
    no_raw_keys(b)


def test_formatting_touches_only_the_lines_selected(browser, base):
    b = Bubble(browser, base, text_state())
    _answered(b, text="First line\n\n- one\n- two\n\nLast line")
    _select(b, "two")
    b.page.click("#fmt-bar [data-fmt=heading]")
    a = b.page.locator("#answer")
    assert a.locator("h4").all_inner_texts() == ["two"] and a.locator("li").all_inner_texts() == ["one"]
    _select(b, "First")
    b.page.click("#fmt-bar [data-fmt=list]")
    assert a.locator("ul li").all_inner_texts() == ["First line", "one"], "neighbouring items join one list"
    b.page.click("#copy")
    assert b.calls("copy_text")[-1]["text"] == "- First line\n- one\ntwo\nLast line"
    b.page.click("#fmt-bar [data-fmt=bold]")
    assert a.locator("strong").all_inner_texts() == ["First"]


def test_auto_close_waits_for_quiet(browser, base):
    b = Bubble(browser, base, text_state(auto_close=1))
    _answered(b)
    b.page.wait_for_timeout(300)
    assert b.calls("bubble_close") == []
    wait_for(b.page, "window.__calls.some((c) => c[0] === 'bubble_close')", timeout=3000)
    typing = Bubble(browser, base, text_state(auto_close=1))
    _answered(typing)
    typing.page.fill("#ask", "a follow-up I am typing")
    typing.page.wait_for_timeout(1800)
    assert typing.calls("bubble_close") == [], "typing keeps it open"
    never = Bubble(browser, base, text_state(auto_close=0))
    _answered(never)
    never.page.wait_for_timeout(1500)
    assert never.calls("bubble_close") == []


def test_the_content_security_policy_is_enforced_by_the_harness(browser, base):
    b = Bubble(browser, base, text_state())
    take_violations()
    b.page.evaluate("""() => { const s = document.createElement('script'); s.textContent = 'window.__injected = 1'; document.head.append(s); }""")
    assert b.page.evaluate("window.__injected") is None, "an inline script must not run"
    found = take_violations()
    assert found and "script-src" in found[0], found
    b.errors.clear()


PIXEL = "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNkYPhfDwAChwGA60e6kgAAAABJRU5ErkJggg=="


def test_screen_tool_in_the_ask_box(browser, base):
    b = Bubble(browser, base, ask_state())
    assert b.visible("#tools") and b.text("#tools").replace(chr(10), " ") == "Alt+S Screen"
    b.page.click('#tools .chip[data-tool="screen"]')
    assert len(b.calls("screen_pick")) == 1
    b.page.keyboard.press("Alt+s")
    assert len(b.calls("screen_pick")) == 2, "Alt+S starts the picker"
    typing = Bubble(browser, base, ask_state())
    typing.page.keyboard.type("ssh keys")
    assert typing.page.input_value("#ask") == "ssh keys" and typing.calls("screen_pick") == []
    for st in [text_state(), ask_state(voice=3), ask_state(shot=PIXEL, source="screen")]:
        assert not Bubble(browser, base, st).visible("#tools")


def test_text_read_from_the_screen_has_no_replace_and_shows_the_picture(browser, base):
    b = Bubble(browser, base, text_state(selection="Error 404: page not found", source="screen", shot=PIXEL))
    assert b.visible("#shot") and b.page.get_attribute("#shot-img", "src") == PIXEL
    assert "Error 404" in b.text("#quote")
    b.page.keyboard.press("f")
    rid = b.last_run_id()
    b.emit("ai://done", {"id": rid, "text": "Error 404: page not found.", "diff": diff_segs("Error 404: page not found", "Error 404: page not found.")})
    b.page.wait_for_selector("#copy", state="visible")
    assert not b.visible("#replace"), "there is no window to paste screen text back into"
    b.shot("17-screen-text.png")


def test_the_picture_is_asked_about_only_when_the_button_is_pressed(browser, base):
    b = Bubble(browser, base, text_state(selection="Error 404", source="screen", shot=PIXEL))
    assert b.calls("run_action") == [], "opening the bubble sends nothing"
    b.page.fill("#ask", "what does this error mean?")
    b.page.click("#ask-picture")
    assert b.calls("run_action")[-1]["action"] == {"kind": "ask_picture", "question": "what does this error mean?"}
    plain = Bubble(browser, base, text_state(selection="Error 404", source="screen", shot=PIXEL))
    plain.page.click("#ask-picture")
    assert plain.calls("run_action")[-1]["action"] == {"kind": "ask_picture", "question": ""}, "an empty box asks what is in it"


def test_an_area_without_text_offers_the_picture_alone(browser, base):
    b = Bubble(browser, base, ask_state(shot=PIXEL, source="screen", notice="no_text"))
    assert "No text found in that area" in b.text("#notice-text")
    assert b.visible("#shot") and not b.visible("#chips") and not b.visible("#tools")
    b.shot("18-screen-no-text.png")
    for code, words in [("ocr_language", "no text-reading language"), ("ocr_failed", "could not read"), ("screen_failed", "could not take a picture")]:
        assert words in Bubble(browser, base, ask_state(notice=code)).text("#notice-text"), code


def test_no_picture_row_for_ordinary_selections(browser, base):
    assert not Bubble(browser, base, text_state()).visible("#shot")


def test_a_busy_model_is_named_in_the_status_line(browser, base):
    b = Bubble(browser, base, text_state())
    b.page.keyboard.press("f")
    rid = b.last_run_id()
    b.emit("ai://done", {"id": rid, "text": FIXED, "diff": diff_segs(SELECTION, FIXED), "note": "gemini-flash-latest"})
    b.page.wait_for_selector("#copy", state="visible")
    assert b.text("#status") == "Fixed · Answered by gemini-flash-latest (yours was busy)"
    plain = Bubble(browser, base, text_state())
    plain.page.keyboard.press("f")
    rid = plain.last_run_id()
    plain.emit("ai://done", {"id": rid, "text": FIXED, "diff": diff_segs(SELECTION, FIXED), "note": None})
    plain.page.wait_for_selector("#copy", state="visible")
    assert plain.text("#status") == "Fixed"


def test_paste_failure_says_copied(browser, base):
    b = Bubble(browser, base, text_state(), bubble_replace={"reject": "copied"})
    b.page.keyboard.press("r")
    rid = b.last_run_id()
    assert b.calls("run_action")[-1]["action"] == {"kind": "run", "id": "rewrite"}
    b.emit("ai://done", {"id": rid, "text": FIXED, "diff": diff_segs(SELECTION, FIXED)})
    b.page.keyboard.press("Tab")
    b.page.wait_for_selector(".notice.on")
    assert b.text("#notice-text") == "Copied. Paste it with Ctrl+V"
    assert b.visible("#bubble"), "bubble stays"
    b.shot("04-paste-failed.png")


def test_ask_mode_types_letters_and_sends(browser, base):
    b = Bubble(browser, base, ask_state())
    assert not b.visible("#chips") and not b.visible("#quote")
    for k in ["D", "C"]:
        assert f"{k}\n" not in b.text("#bubble"), "D and C stay hidden until Find and the agent exist"
    b.page.keyboard.type("find my notes")
    assert b.page.input_value("#ask") == "find my notes"
    assert b.calls("run_action") == []
    b.page.keyboard.press("Enter")
    run = b.calls("run_action")[-1]
    assert run["action"] == {"kind": "ask", "question": "find my notes"}
    b.emit("ai://delta", {"id": run["id"], "text": "Try Find (D) once it ships. For now, open File Explorer and search \"notes\"."})
    b.emit("ai://done", {"id": run["id"], "text": "Try Find (D) once it ships. For now, open File Explorer and search \"notes\".", "diff": None})
    assert not b.visible("#replace"), "Ask answers are not pasted over anything"
    assert b.visible("#copy")
    b.shot("05-ask-answer.png")


def test_typing_first_makes_frte_letters(browser, base):
    b = Bubble(browser, base, text_state())
    b.page.keyboard.type("xf")
    assert b.page.input_value("#ask") == "xf"
    assert b.calls("run_action") == []
    b.page.fill("#ask", "")
    b.page.keyboard.press("e")
    assert b.calls("run_action")[-1]["action"] == {"kind": "run", "id": "explain"}


def test_no_key_offers_add_key(browser, base):
    b = Bubble(browser, base, text_state(), run_action={"reject": "no_key"})
    b.page.keyboard.press("t")
    b.page.wait_for_selector(".notice.on button")
    assert b.text("#notice-text") == "Teko needs your AI key to answer."
    assert b.page.get_attribute("#bubble", "data-mood") == "oops"
    b.shot("06-no-key.png")
    b.page.click(".notice button")
    assert len(b.calls("open_settings")) == 1


def test_spoken_question_waits_for_the_transcript_then_asks(browser, base):
    b = Bubble(browser, base, ask_state(voice=7))
    assert b.text("#status") == "Listening to what you said…"
    assert b.page.get_attribute("#bubble", "data-mood") == "thinking"
    b.emit("voice://text", {"id": 99, "text": "stale"})
    assert b.calls("run_action") == [], "another recording's text is ignored"
    b.emit("voice://text", {"id": 7, "text": "what is two plus two"})
    run = b.calls("run_action")[-1]
    assert run["action"] == {"kind": "ask", "question": "what is two plus two"}
    assert b.page.input_value("#ask") == "what is two plus two"
    b.shot("10-voice-asking.png")


def test_voice_errors_show_plain_words(browser, base):
    b = Bubble(browser, base, ask_state(voice=3))
    b.emit("voice://error", {"id": 3, "message": "too_short"})
    assert b.text("#notice-text") == "That was too short. Hold the shortcut while you speak."
    assert b.page.get_attribute("#bubble", "data-mood") == "oops" and b.text("#status") == ""
    b = Bubble(browser, base, ask_state(voice=4))
    b.emit("voice://error", {"id": 4, "message": "Can't reach the AI. Check your internet connection."})
    assert b.text("#notice-text") == "Can't reach the AI. Check your internet connection."
    b.shot("11-voice-error.png")


def test_spoken_request_about_the_selection_runs_the_named_action(browser, base):
    b = Bubble(browser, base, ask_state(voice=8))
    # Rust found a selection the sentence points at and sends the open card with it, then the text.
    b.emit("bubble://open", text_state(voice=8))
    b.emit("voice://text", {"id": 8, "text": "fix this text", "action": "fix"})
    run = b.calls("run_action")[-1]
    assert run["action"] == {"kind": "run", "id": "fix"}
    assert b.text("#quote") == SELECTION.strip()


def test_spoken_request_without_a_known_verb_asks_about_the_selection(browser, base):
    b = Bubble(browser, base, ask_state(voice=9))
    b.emit("bubble://open", text_state(voice=9))
    b.emit("voice://text", {"id": 9, "text": "make this shorter", "action": None})
    assert b.calls("run_action")[-1]["action"] == {"kind": "ask", "question": "make this shorter"}
    assert b.text("#quote") == SELECTION.strip()


def test_a_hidden_action_falls_back_to_ask(browser, base):
    shown = [v for v in views() if v["id"] != "fix"]
    b = Bubble(browser, base, ask_state(voice=10))
    b.emit("bubble://open", text_state(voice=10, actions=shown))
    b.emit("voice://text", {"id": 10, "text": "fix this", "action": "fix"})
    assert b.calls("run_action")[-1]["action"] == {"kind": "ask", "question": "fix this"}


def test_esc_stops_the_voice_wait_first_and_a_second_esc_closes(browser, base):
    b = Bubble(browser, base, ask_state(voice=11))
    assert b.text("#status") == "Listening to what you said…"
    b.page.keyboard.press("Escape")
    b.page.wait_for_timeout(150)
    assert b.text("#status") == "", "the wait for the transcript is over"
    assert b.calls("bubble_close") == [], "the first Esc only stopped the voice"
    b.emit("voice://text", {"id": 11, "text": "late words"})
    assert b.calls("run_action") == [], "a late transcript of a stopped request is dropped"
    b.page.keyboard.press("Escape")
    wait_for(b.page, "__calls.some(c => c[0] === 'bubble_close')")


def test_microphone_notices_on_open(browser, base):
    for code, words in [("no_mic", "No microphone found"), ("mic_blocked", "Windows blocks the microphone"),
                        ("voice_provider", "Voice needs Gemini"), ("mic_failed", "did not work")]:
        b = Bubble(browser, base, ask_state(notice=code))
        assert words in b.text("#notice-text"), code
        no_raw_keys(b)


def test_elevated_notice_on_open(browser, base):
    b = Bubble(browser, base, ask_state(notice="elevated"))
    assert b.text("#notice-text") == "Teko can't read apps running as administrator."
    b.shot("07-elevated.png")


def test_ai_error_and_stale_events(browser, base):
    b = Bubble(browser, base, text_state())
    b.page.keyboard.press("f")
    old = b.last_run_id()
    b.page.keyboard.press("Escape")
    assert len(b.calls("bubble_close")) == 1
    b.emit("ai://delta", {"id": old, "text": "late"})
    assert b.text("#answer") == "", "events after close are ignored"
    b.emit("bubble://open", text_state())
    b.to_card()
    b.page.keyboard.press("r")
    rid = b.last_run_id()
    assert rid != old
    b.emit("ai://delta", {"id": old, "text": "stale"})
    b.emit("ai://error", {"id": rid, "message": "Can't reach the AI. Check your internet connection."})
    assert b.text("#notice-text") == "Can't reach the AI. Check your internet connection."
    assert b.page.get_attribute("#bubble", "data-mood") == "oops"
    assert "stale" not in b.text("#bubble")
    b.shot("08-offline.png")


def test_flip_classes_follow_placement(browser, base):
    b = Bubble(browser, base, text_state(), bubble_resize={"flip_x": True, "flip_y": False})
    wait_for(b.page, "document.getElementById('bubble').classList.contains('flip-x')")
    assert "flip-y" not in b.page.get_attribute("#bubble", "class")


def test_escape_stops_speech_before_closing(browser, base):
    b = Bubble(browser, base, text_state(), stop_speech=True)
    b.page.keyboard.press("Escape")
    b.page.wait_for_function("__calls.some(c => c[0] === 'stop_speech')")
    assert not b.calls("bubble_close")
    b.page.evaluate("__responses.stop_speech = false")
    b.page.keyboard.press("Escape")
    b.page.wait_for_function("__calls.some(c => c[0] === 'bubble_close')")
    assert len(b.calls("bubble_close")) == 1


def test_held_escape_does_not_close_after_stopping(browser, base):
    b = Bubble(browser, base, text_state(), stop_speech=True)
    b.page.keyboard.down("Escape")
    b.page.wait_for_function("__calls.some(c => c[0] === 'stop_speech')")
    b.page.evaluate("__responses.stop_speech = false")
    b.page.keyboard.down("Escape")
    b.page.keyboard.up("Escape")
    assert len(b.calls("stop_speech")) == 1
    assert not b.calls("bubble_close")


def test_used_memories_line_shows_after_the_answer_and_opens(browser, base):
    b = Bubble(browser, base, text_state())
    b.page.keyboard.press("f")
    rid = b.last_run_id()
    assert not b.visible("#used")
    b.emit("ai://memories", {"id": rid, "items": ["I sign emails Best", "My manager is Sara"]})
    b.emit("ai://done", {"id": rid, "text": "Done.", "diff": None})
    b.page.wait_for_selector("#used", state="visible")
    assert b.text("#used-sum") == "Used 2 memories"
    assert not b.visible("#used-list")
    b.page.click("#used-sum")
    assert "My manager is Sara" in b.text("#used-list")
    b.page.click("#used-manage")
    assert len(b.calls("open_settings")) == 1
    b2 = Bubble(browser, base, text_state())
    b2.page.keyboard.press("f")
    b2.emit("ai://done", {"id": b2.last_run_id(), "text": "Done.", "diff": None})
    assert not b2.visible("#used"), "no memories used, no line"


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


def test_a_spoken_question_about_the_screen_opens_the_area_picker(browser, base):
    b = Bubble(browser, base, ask_state(voice=11))
    b.emit("voice://text", {"id": 11, "text": "what is on my screen", "action": "screentext"})
    assert len(b.calls("screen_pick")) == 1
    assert b.calls("run_action") == [], "nothing is asked or sent before the area is chosen"


if __name__ == "__main__":
    main()
