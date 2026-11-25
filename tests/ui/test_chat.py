"""Chat window UI tests: src/ui/chat.html with a stubbed window.__TAURI__ and a small fake store.

Run: python tests/ui/test_chat.py   (screenshots go to results/ui/)
"""
import json
import pathlib
import re
import sys

from playwright.sync_api import sync_playwright

sys.path.insert(0, str(pathlib.Path(__file__).parent))
from test_bubble import OPEN, OUT, STUB, serve, take_violations, wait_for  # noqa: E402

SETTINGS = {
    "dock": "bottom_right", "show_pebble": True, "shortcut": "Ctrl+Alt+Space",
    "provider": "gemini", "model": "", "ui_lang": "en", "onboarded": True,
}
MODELS = {"default": "gemini-3.8-flash", "models": ["gemini-3.8-flash", "gemini-3.8-pro"], "error": None}

# A fake of the chat commands that keeps threads in memory. Answers are not automatic: tests
# emit chat://delta|done|error themselves, so they control the timing.
FAKE = """
const inner = window.__TAURI__.core.invoke;
const db = window.__db = { next: 100, threads: [], messages: {} };
for (const t of __SEED__) {
  db.threads.push({ id: t.id, title: t.title, created: 1, updated: t.updated ?? 1, model: t.model ?? '' });
  db.messages[t.id] = t.msgs.map(([role, content, attachments], i) => ({ id: db.next++, role, content, attachments: attachments ?? [], created: i }));
}
window.__TAURI__.core.invoke = (cmd, args) => {
  const r = window.__responses || {};
  const log = () => __calls.push([cmd, args ?? null]);
  const find = (id) => db.threads.find((x) => x.id === id);
  switch (cmd) {
    case 'chat_threads': log(); return Promise.resolve([...db.threads].sort((a, b) => b.updated - a.updated));
    case 'chat_open': { log(); const t = find(args.id); return t ? Promise.resolve({ thread: t, messages: db.messages[t.id] || [] }) : Promise.reject('gone'); }
    case 'chat_search': {
      log(); const q = args.query.toLowerCase(); const hits = [];
      for (const t of db.threads) for (const m of db.messages[t.id] || []) {
        const i = m.content.toLowerCase().indexOf(q);
        if (i >= 0) hits.push({ thread_id: t.id, message_id: m.id, thread_title: t.title, created: m.created,
          snippet: m.content.slice(0, i) + '\\u0002' + m.content.slice(i, i + q.length) + '\\u0003' + m.content.slice(i + q.length) });
      }
      return Promise.resolve(hits);
    }
    case 'chat_send': {
      log();
      if (r.chat_send && r.chat_send.reject !== undefined) return Promise.reject(r.chat_send.reject);
      const q = args.req;
      let t = q.thread == null ? null : find(q.thread);
      if (!t) { t = { id: db.next++, title: q.text.slice(0, 48) || 'New chat', created: 1, updated: Date.now(), model: q.model || '' }; db.threads.push(t); db.messages[t.id] = []; }
      db.messages[t.id].push({ id: db.next++, role: 'user', content: q.text, created: 1,
        attachments: q.attachments.map((a) => a.kind === 'text' ? { kind: 'text', name: a.name, text: a.data } : { kind: 'image', name: a.name }) });
      t.updated = Date.now();
      return Promise.resolve(t.id);
    }
    case 'chat_rename': log(); find(args.id).title = args.title; return Promise.resolve(null);
    case 'chat_delete': log(); db.threads = db.threads.filter((x) => x.id !== args.id); return Promise.resolve(null);
    case 'chat_wipe': log(); db.threads = []; db.messages = {}; return Promise.resolve(null);
    case 'chat_set_model': log(); find(args.id).model = args.model; return Promise.resolve(null);
    default: return inner(cmd, args);
  }
};
window.__answer = (run, thread, text, stopped = false) => {
  if (text) db.messages[thread].push({ id: db.next++, role: 'assistant', content: text, attachments: [], created: 2 });
  return __emit('chat://done', { run, thread, text, stopped });
};
"""

TRIP = {"id": 1, "title": "Trip to Rome", "updated": 50, "msgs": [
    ["user", "Plan three days in Rome", []],
    ["assistant", "Day 1: Colosseum.\n```python\nprint('ciao')\n```\nEnjoy!", []],
]}
BUG = {"id": 2, "title": "Fix my script", "updated": 40, "msgs": [
    ["user", "why does this crash", [{"kind": "text", "name": "main.py", "text": "x"}]],
    ["assistant", "Because of a <img src=x onerror=window.__pwn=1> typo.", []],
]}


class Chat:
    def __init__(self, browser, base, threads=(), **responses):
        OPEN.append(self)
        self.page = browser.new_page(viewport={"width": 940, "height": 660}, device_scale_factor=2)
        self.errors = []
        self.page.on("pageerror", lambda e: self.errors.append(str(e)))
        res = {"get_settings": SETTINGS, "provider_models": MODELS, "chat_initial": None}
        res.update(responses)
        self.page.add_init_script(STUB % json.dumps(res))
        self.page.add_init_script(FAKE.replace("__SEED__", json.dumps(list(threads))))
        self.page.goto(f"{base}/chat.html")
        self.page.wait_for_selector("body[data-ready]")

    def calls(self, cmd):
        return [a for c, a in self.page.evaluate("__calls") if c == cmd]

    def emit(self, name, payload):
        self.page.evaluate("([n, p]) => __emit(n, p)", [name, payload])

    def answer(self, run, thread, text, stopped=False):
        self.page.evaluate("([r, t, x, s]) => __answer(r, t, x, s)", [run, thread, text, stopped])

    def shot(self, name):
        self.page.wait_for_timeout(150)
        self.page.screenshot(path=str(OUT / name))

    def text(self, sel):
        return self.page.inner_text(sel)

    def visible(self, sel):
        return self.page.is_visible(sel)

    def type_send(self, text):
        self.page.fill("#input", text)
        self.page.press("#input", "Enter")

    def drop(self, name, mime, content):
        """Drops one file on the window, like dragging it from Explorer."""
        self.page.evaluate(
            """([n, m, c]) => {
              const dt = new DataTransfer();
              dt.items.add(new File([c], n, { type: m }));
              window.dispatchEvent(new DragEvent('drop', { dataTransfer: dt, bubbles: true, cancelable: true }));
            }""", [name, mime, content])

    def titles(self):
        return self.page.locator("#list .item .t").all_inner_texts()


def no_raw_keys(c):
    raw = re.findall(r"\b[a-z]+\.[a-z_]+\b", c.page.inner_text("body"))
    assert not raw, f"untranslated keys: {raw}"


def test_empty_state_and_thread_list(browser, base):
    c = Chat(browser, base)
    assert c.visible(".welcome") and c.text("#title") == "New chat"
    assert c.text("#list") == "Your chats will appear here."
    assert not c.visible("#delete") and not c.visible("#rename")
    no_raw_keys(c)
    c = Chat(browser, base, threads=[BUG, TRIP])
    assert c.titles() == ["Trip to Rome", "Fix my script"], "newest first"
    c.shot("40-chat-empty.png")


def test_open_thread_renders_text_code_and_never_markup(browser, base):
    c = Chat(browser, base, threads=[TRIP, BUG])
    c.page.click('.item[data-id="1"]')
    c.page.wait_for_selector(".msg.assistant pre")
    assert c.page.locator(".msg.user").inner_text() == "Plan three days in Rome"
    assert c.text("#msgs pre") == "print('ciao')"
    assert c.text("#title") == "Trip to Rome" and c.visible("#delete")
    assert c.page.get_attribute('.item[data-id="1"]', "aria-current") == "true"
    c.shot("41-chat-thread.png")
    c.page.click('.item[data-id="2"]')
    c.page.wait_for_selector(".chip")
    assert "<img src=x" in c.text(".msg.assistant"), "markup is shown as text"
    assert c.page.locator("#msgs img").count() == 0
    assert c.page.evaluate("window.__pwn") is None
    assert c.text(".msg.user .chip").endswith("main.py")


def test_send_streams_then_second_message_reuses_the_thread(browser, base):
    c = Chat(browser, base)
    c.type_send("hello there")
    req = c.calls("chat_send")[-1]["req"]
    assert req["thread"] is None and req["text"] == "hello there" and req["attachments"] == [] and req["model"] == ""
    assert c.visible("#stop") and not c.visible("#send") and c.page.is_disabled("#input")
    run = req["run"]
    c.emit("chat://delta", {"run": run, "text": "Hi! "})
    c.emit("chat://delta", {"run": run + 5, "text": "STALE"})
    c.emit("chat://delta", {"run": run, "text": "How can I help?"})
    assert c.text(".msg.assistant") == "Hi! How can I help?"
    assert c.page.locator(".msg.assistant.streaming").count() == 1
    c.shot("42-chat-streaming.png")
    c.answer(run, 100, "Hi! How can I help?")
    c.page.wait_for_selector("#send:not([hidden])")
    assert c.page.locator(".msg.assistant.streaming").count() == 0
    assert c.titles() == ["hello there"] and c.text("#title") == "hello there"
    assert not c.page.is_disabled("#input") and c.page.input_value("#input") == ""
    c.type_send("and more")
    req2 = c.calls("chat_send")[-1]["req"]
    assert req2["thread"] == 100 and req2["model"] is None and req2["run"] != run


def test_enter_sends_shift_enter_adds_a_line_and_empty_sends_nothing(browser, base):
    c = Chat(browser, base)
    c.page.press("#input", "Enter")
    assert c.calls("chat_send") == []
    c.page.fill("#input", "a")
    c.page.press("#input", "Shift+Enter")
    c.page.keyboard.type("b")
    assert c.page.input_value("#input") == "a\nb"
    assert c.calls("chat_send") == []


def test_stop_keeps_the_partial_answer(browser, base):
    c = Chat(browser, base)
    c.type_send("write a long story")
    run = c.calls("chat_send")[-1]["req"]["run"]
    c.emit("chat://delta", {"run": run, "text": "Once upon"})
    c.page.click("#stop")
    assert c.calls("chat_stop")[-1] == {"run": run}
    c.answer(run, 100, "Once upon", True)
    c.page.wait_for_selector(".note")
    assert c.text(".note") == "Stopped." and c.text(".msg.assistant") == "Once upon"
    assert c.visible("#send")


def test_ai_error_keeps_the_question_and_allows_retry(browser, base):
    c = Chat(browser, base)
    c.type_send("hello")
    run = c.calls("chat_send")[-1]["req"]["run"]
    c.emit("chat://error", {"run": run, "message": "Can't reach the AI. Check your internet connection."})
    c.page.wait_for_selector(".note.oops")
    assert c.text(".note.oops") == "Can't reach the AI. Check your internet connection."
    assert c.page.locator(".msg.assistant").count() == 0 and c.page.locator(".msg.user").count() == 1
    assert c.visible("#send") and not c.page.is_disabled("#input")
    c.shot("43-chat-error.png")


def test_no_key_offers_add_key(browser, base):
    c = Chat(browser, base, chat_send={"reject": "no_key"})
    c.type_send("hello")
    c.page.wait_for_selector(".note.oops button")
    assert c.text(".note.oops").startswith("Teko needs your AI key")
    assert c.page.input_value("#input") == "hello", "the text is kept"
    c.page.click(".note.oops button")
    assert len(c.calls("open_settings")) == 1


def test_attachments_text_image_limits_and_unsupported(browser, base):
    c = Chat(browser, base)
    c.drop("notes.txt", "text/plain", "buy milk")
    c.page.wait_for_selector("#attached .chip")
    assert c.text("#attached .chip").startswith("📄 notes.txt")
    c.page.evaluate("""() => {
      const png = new File([new Uint8Array([137, 80, 78, 71])], 'pic.png', { type: 'image/png' });
      const dt = new DataTransfer(); dt.items.add(png);
      document.getElementById('input').dispatchEvent(new ClipboardEvent('paste', { clipboardData: dt, bubbles: true, cancelable: true }));
    }""")
    wait_for(c.page, "document.querySelectorAll('#attached .chip').length === 2")
    c.drop("setup.exe", "application/octet-stream", "MZ")
    c.page.wait_for_selector(".note.oops")
    assert "setup.exe" in c.text(".note.oops")
    assert c.page.locator("#attached .chip").count() == 2
    c.shot("44-chat-attachments.png")
    c.type_send("what is in these?")
    atts = c.calls("chat_send")[-1]["req"]["attachments"]
    assert [(a["kind"], a["name"]) for a in atts] == [("text", "notes.txt"), ("image", "pic.png")]
    assert atts[0]["data"] == "buy milk" and atts[1]["mime"] == "image/png" and atts[1]["data"] == "iVBORw=="
    assert c.page.locator("#attached .chip").count() == 0, "the tray empties after sending"
    assert c.page.locator(".msg.user .chip").count() == 2


def test_at_most_six_attachments_and_remove(browser, base):
    c = Chat(browser, base)
    for i in range(7):
        c.drop(f"f{i}.txt", "text/plain", "x")
        c.page.wait_for_timeout(30)
    wait_for(c.page, "document.querySelectorAll('#attached .chip').length === 6")
    assert "up to 6" in c.text(".note.oops")
    c.page.click("#attached .chip button")
    assert c.page.locator("#attached .chip").count() == 5


def test_screenshot_button_attaches_a_picture(browser, base):
    shot = {"kind": "image", "name": "screenshot.png", "mime": "image/png", "data": "iVBORw=="}
    c = Chat(browser, base, chat_screenshot=shot)
    c.page.click("#shot")
    c.page.wait_for_selector("#attached .chip")
    assert c.text("#attached .chip").startswith("🖼 screenshot.png")
    assert c.calls("chat_send") == [], "nothing is sent until Send"
    c.type_send("read my screen")
    assert c.calls("chat_send")[-1]["req"]["attachments"] == [shot]


def test_search_marks_matches_as_text(browser, base):
    c = Chat(browser, base, threads=[TRIP, BUG])
    c.page.fill("#search", "colosseum")
    c.page.wait_for_selector("#list mark")
    assert c.calls("chat_search")[-1] == {"query": "colosseum"}
    assert c.page.locator("#list mark").all_inner_texts() == ["Colosseum"]
    assert c.titles() == ["Trip to Rome"]
    c.shot("45-chat-search.png")
    c.page.fill("#search", "img")
    c.page.wait_for_selector("#list mark")
    assert c.page.locator("#list img").count() == 0
    c.page.fill("#search", "zzzz")
    wait_for(c.page, "document.getElementById('list').textContent === 'Nothing found.'")
    c.page.click('#search', click_count=3)
    c.page.fill("#search", "")
    wait_for(c.page, "document.querySelectorAll('#list .item').length === 2")
    c.page.fill("#search", "rome")
    c.page.wait_for_selector("#list .item")
    c.page.click("#list .item")
    c.page.wait_for_selector(".msg.user")
    assert c.text("#title") == "Trip to Rome"


def test_rename_and_delete_a_thread(browser, base):
    c = Chat(browser, base, threads=[TRIP, BUG])
    c.page.click('.item[data-id="1"]')
    c.page.click("#rename")
    c.page.fill("#title-edit", "  Rome 2027 ")
    c.page.press("#title-edit", "Enter")
    wait_for(c.page, "document.getElementById('title').textContent === 'Rome 2027'")
    assert c.calls("chat_rename")[-1] == {"id": 1, "title": "Rome 2027"}
    assert "Rome 2027" in c.titles()
    c.page.click("#rename")
    c.page.press("#title-edit", "Escape")
    assert len(c.calls("chat_rename")) == 1, "Esc cancels"
    c.page.click("#delete")
    c.page.wait_for_selector(".welcome")
    assert c.calls("chat_delete")[-1] == {"id": 1}
    assert c.titles() == ["Fix my script"] and c.text("#title") == "New chat"


def test_wipe_needs_two_clicks_then_clears_everything(browser, base):
    c = Chat(browser, base, threads=[TRIP, BUG])
    c.page.click("#wipe")
    assert c.text("#wipe") == "Click again to delete everything"
    assert c.calls("chat_wipe") == []
    c.page.click("#wipe")
    wait_for(c.page, "document.getElementById('list').textContent === 'Your chats will appear here.'")
    assert len(c.calls("chat_wipe")) == 1
    assert c.text("#wipe") == "Delete all history" and c.visible(".welcome")
    c.shot("46-chat-wiped.png")


def test_model_picker_for_existing_and_new_threads(browser, base):
    c = Chat(browser, base, threads=[dict(TRIP, model="gemini-3.8-pro")])
    c.page.click('.item[data-id="1"]')
    c.page.wait_for_selector(".msg")
    assert c.page.input_value("#model") == "gemini-3.8-pro"
    c.page.select_option("#model", "")
    assert c.calls("chat_set_model")[-1] == {"id": 1, "model": ""}
    c.page.click("#new")
    c.page.select_option("#model", "gemini-3.8-pro")
    assert len(c.calls("chat_set_model")) == 1, "no thread yet: nothing stored"
    c.type_send("hi")
    assert c.calls("chat_send")[-1]["req"]["model"] == "gemini-3.8-pro"


def test_model_list_failure_falls_back_to_text(browser, base):
    err = {"default": "gemini-3.8-flash", "models": [], "error": "x"}
    c = Chat(browser, base, provider_models=err)
    assert not c.visible("#model") and c.visible("#model-text")
    c.page.fill("#model-text", "custom-1")
    c.page.press("#model-text", "Tab")
    c.type_send("hi")
    assert c.calls("chat_send")[-1]["req"]["model"] == "custom-1"


def test_open_from_bubble_by_initial_id_and_by_event(browser, base):
    c = Chat(browser, base, threads=[TRIP, BUG], chat_initial=2)
    c.page.wait_for_selector(".msg")
    assert c.text("#title") == "Fix my script"
    c.emit("chat://open", {"id": 1})
    wait_for(c.page, "document.getElementById('title').textContent === 'Trip to Rome'")


def test_wiped_event_resets_the_view(browser, base):
    c = Chat(browser, base, threads=[TRIP], chat_initial=1)
    c.page.wait_for_selector(".msg")
    c.page.evaluate("__db.threads = []; __db.messages = {}")
    c.emit("chat://wiped", None)
    c.page.wait_for_selector(".welcome")
    assert c.text("#list") == "Your chats will appear here."


def test_the_card_rises_in_and_esc_sinks_it_before_the_window_hides(browser, base):
    c = Chat(browser, base)
    c.page.wait_for_selector(".card.open")
    c.page.keyboard.press("Escape")
    c.page.wait_for_selector(".card:not(.open)")
    wait_for(c.page, "window.__calls.some((x) => x[0] === 'chat_close')")
    c.emit("chat://show", None)
    c.page.wait_for_selector(".card.open")


def test_the_close_button_does_the_same(browser, base):
    c = Chat(browser, base)
    c.page.wait_for_selector(".card.open")
    c.page.click("#x")
    wait_for(c.page, "window.__calls.some((x) => x[0] === 'chat_close')")


def test_a_starter_chip_asks_that_question(browser, base):
    c = Chat(browser, base)
    c.page.click(".starts button >> nth=0")
    assert c.calls("chat_send")[-1]["req"]["text"] == "Summarize my clipboard"


def test_pebble_in_the_header_thinks_then_is_happy(browser, base):
    c = Chat(browser, base)
    assert c.page.get_attribute("#avatar", "data-mood") == "idle" and c.text("#sub") == "Pebble is here"
    c.type_send("hello there")
    assert c.page.get_attribute("#avatar", "data-mood") == "thinking" and c.text("#sub") == "Thinking…"
    run = c.calls("chat_send")[-1]["req"]["run"]
    c.answer(run, 100, "Hi!")
    c.page.wait_for_selector("#avatar[data-mood=happy]")
    assert c.text("#sub") == "Done"
    c.shot("43-chat-pebble-happy.png")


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
