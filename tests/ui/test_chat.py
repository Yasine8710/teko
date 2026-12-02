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
  db.threads.push({ id: t.id, title: t.title, created: 1, updated: t.updated ?? 1, model: t.model ?? '', lead: t.lead ?? '' });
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
      if (!t) { t = { id: db.next++, title: q.title || q.text.slice(0, 48) || 'New chat', created: 1, updated: Date.now(), model: q.model || '' }; db.threads.push(t); db.messages[t.id] = []; }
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
        self.page = browser.new_page(viewport={"width": 1000, "height": 700}, device_scale_factor=2)
        self.errors = []
        self.page.on("pageerror", lambda e: self.errors.append(str(e)))
        res = {"get_settings": SETTINGS, "provider_models": MODELS, "chat_initial": None, "chat_mascot": None}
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


def drawer(c):
    """The chats rail (list, search, model and thread actions) is always beside the full chat."""
    c.page.wait_for_selector("#drawer:not([hidden])")


def tiles(c, kind=None):
    sel = "#attached .tile" + (f'[data-kind="{kind}"]' if kind else "")
    return c.page.locator(sel)


def test_empty_state_and_thread_list(browser, base):
    c = Chat(browser, base)
    assert c.visible(".welcome") and c.text("#title") == "New chat"
    assert c.visible("#mic") and not c.visible("#send"), "nothing typed: the round button is the mic"
    assert c.visible("#drawer"), "the rail is always beside the full chat"
    no_raw_keys(c)
    c.shot("40-chat-empty.png")
    drawer(c)
    assert c.text("#list") == "Your chats will appear here."
    assert not c.visible("#delete") and not c.visible("#rename")
    c = Chat(browser, base, threads=[BUG, TRIP])
    drawer(c)
    wait_for(c.page, "document.querySelectorAll('#list .item').length === 2")
    assert c.titles() == ["Trip to Rome", "Fix my script"], "newest first"
    c.shot("40-chat-drawer.png")


def test_the_rail_shows_each_chat_with_what_started_it(browser, base):
    folder = {"id": 3, "title": "video-studio", "updated": 60, "lead": "text/video-studio", "msgs": [["user", "what is in it?"]]}
    pdf = {"id": 4, "title": "invoice", "updated": 55, "lead": "pdf/invoice.pdf", "msgs": [["user", "total?"]]}
    shot = {"id": 5, "title": "receipt.png", "updated": 52, "lead": "image/receipt.png", "msgs": [["user", "sum it"]]}
    c = Chat(browser, base, threads=[folder, pdf, shot, TRIP])
    wait_for(c.page, "document.querySelectorAll('#list .item').length === 4")
    kinds = c.page.eval_on_selector_all("#list .item .ext", "es => es.map((e) => [e.dataset.k, e.textContent])")
    assert kinds == [["dir", "DIR"], ["pdf", "PDF"], ["img", "IMG"], ["chat", ""]], kinds
    c.shot("40-chat-rail.png")
    c.page.click('.item[data-id="3"]')
    c.page.wait_for_selector(".msg.user")
    assert c.visible("#drawer"), "picking a chat keeps the rail"
    c.page.keyboard.press("Escape")
    wait_for(c.page, "window.__calls.some((x) => x[0] === 'chat_close')")


def test_open_thread_renders_text_code_and_never_markup(browser, base):
    c = Chat(browser, base, threads=[TRIP, BUG])
    drawer(c)
    c.page.click('.item[data-id="1"]')
    c.page.wait_for_selector(".msg.assistant pre")
    assert c.visible("#drawer"), "picking a chat keeps the rail"
    assert c.page.locator(".msg.user").inner_text() == "Plan three days in Rome"
    assert c.text("#msgs pre") == "print('ciao')"
    assert c.text("#title") == "Trip to Rome"
    drawer(c)
    assert c.visible("#delete")
    assert c.page.get_attribute('.item[data-id="1"]', "aria-current") == "true"
    c.page.click('.item[data-id="2"]')
    c.page.wait_for_selector(".turn.user .fcard")
    assert "<img src=x" in c.text(".msg.assistant"), "markup is shown as text"
    assert c.page.locator("#msgs img").count() == 0
    assert c.page.evaluate("window.__pwn") is None
    assert c.text(".turn.user .fcard .nm") == "main.py"
    c.shot("41-chat-thread.png")


ASK = {"text": "Summarize this file in 3 bullets.", "attachments": [{"kind": "text", "name": "notes.txt", "mime": None, "data": "buy milk"}]}


def test_a_kumo_drop_opens_the_chat_small_and_open_in_chat_grows_it(browser, base):
    c = Chat(browser, base, chat_take_ask=ASK)
    wait_for(c.page, "__calls.some(c => c[0] === 'chat_send')")
    req = c.calls("chat_send")[-1]["req"]
    assert req["thread"] is None and req["text"] == ASK["text"] and req["attachments"] == ASK["attachments"]
    assert c.page.evaluate("document.body.classList.contains('small')")
    assert c.visible("#grow") and not c.visible("#offer")
    assert not c.visible("#drawer"), "the small chat has no rail"
    assert c.page.locator(".turn.user .fcard").count() == 1, "the dropped file shows on the question"
    c.answer(req["run"], 100, "- Buy milk.\n- Nothing else.")
    wait_for(c.page, "!document.getElementById('offer').hidden")
    assert c.text("#offer") .startswith("Want to dig deeper?")
    c.page.set_viewport_size({"width": 400, "height": 540})
    c.shot("47-chat-small.png")
    c.page.click("#offer-go")
    assert len(c.calls("chat_grow")) == 1
    assert not c.page.evaluate("document.body.classList.contains('small')")
    assert not c.visible("#offer") and not c.visible("#grow")
    c.page.set_viewport_size({"width": 1000, "height": 700})
    assert c.visible("#drawer"), "Open in Chat brings the rail back"
    assert c.page.locator(".turn").count() == 2, "same chat, nothing retyped"
    c.shot("48-chat-grown.png")
    c.type_send("and the budget?")
    assert c.calls("chat_send")[-1]["req"]["thread"] == 100
    # the shortcut or the tray on a small chat opens it full size
    c.emit("chat://ask", None)
    wait_for(c.page, "document.body.classList.contains('small')")
    c.emit("chat://show", None)
    assert not c.page.evaluate("document.body.classList.contains('small')")


def test_ask_anything_opens_the_small_chat_with_the_files_and_waits_for_the_question(browser, base):
    c = Chat(browser, base, chat_take_ask={"text": "", "attachments": ASK["attachments"]})
    wait_for(c.page, "document.body.classList.contains('small') && document.querySelectorAll('#attached .tile').length === 1")
    assert not c.calls("chat_send"), "nothing is sent until the person says what they want"
    assert c.page.get_attribute("#input", "placeholder") == "What should Kumo do with it?"
    c.page.set_viewport_size({"width": 400, "height": 540})
    c.shot("49-chat-ask-anything.png")
    c.type_send("Turn this into a shopping list")
    req = c.calls("chat_send")[-1]["req"]
    assert req["text"] == "Turn this into a shopping list" and req["attachments"] == ASK["attachments"]
    c.answer(req["run"], 100, "- Milk")
    wait_for(c.page, "!document.getElementById('offer').hidden")
    c.page.click("#grow")
    assert c.page.get_attribute("#input", "placeholder") == "Tell Kumo…"


def test_each_kumo_drop_is_a_new_chat_named_after_its_file_and_renamable(browser, base):
    c = Chat(browser, base, threads=[TRIP], chat_take_ask={"title": "notes.txt", "text": "", "attachments": ASK["attachments"]})
    wait_for(c.page, "document.body.classList.contains('small')")
    assert c.text("#title") == "notes.txt", "named after the dropped file before anything is sent"
    c.page.click("#title")
    c.page.fill("#title-edit", "Groceries")
    c.page.press("#title-edit", "Enter")
    assert c.text("#title") == "Groceries" and not c.calls("chat_rename"), "not saved yet: the name waits"
    c.type_send("test")
    req = c.calls("chat_send")[-1]["req"]
    assert req["thread"] is None and req["title"] == "Groceries", "a new chat, not the open one"
    c.answer(req["run"], c.page.evaluate("__db.threads.at(-1).id"), "ok")
    assert c.text("#title") == "Groceries", "the typed text does not rename it"
    c.page.click("#title")
    c.page.fill("#title-edit", "Shopping")
    c.page.press("#title-edit", "Enter")
    wait_for(c.page, "document.getElementById('title').textContent === 'Shopping'")
    assert c.calls("chat_rename")[-1]["title"] == "Shopping"


def test_send_streams_then_second_message_reuses_the_thread(browser, base):
    c = Chat(browser, base)
    c.page.fill("#input", "hello there")
    assert c.visible("#send") and not c.visible("#mic"), "typed text: the round button sends"
    c.page.press("#input", "Enter")
    req = c.calls("chat_send")[-1]["req"]
    assert req["thread"] is None and req["text"] == "hello there" and req["attachments"] == [] and req["model"] == ""
    assert c.visible("#stop") and not c.visible("#send") and not c.visible("#mic") and c.page.is_disabled("#input")
    run = req["run"]
    c.emit("chat://delta", {"run": run, "text": "Hi! "})
    c.emit("chat://delta", {"run": run + 5, "text": "STALE"})
    c.emit("chat://delta", {"run": run, "text": "How can I help?"})
    assert c.text(".msg.assistant") == "Hi! How can I help?"
    assert c.page.locator(".msg.assistant.streaming").count() == 1
    c.shot("42-chat-streaming.png")
    c.answer(run, 100, "Hi! How can I help?")
    c.page.wait_for_selector("#mic:not([hidden])")
    assert c.page.locator(".msg.assistant.streaming").count() == 0
    assert c.page.locator(".turn.assistant .acts button").count() == 1, "copy under the answer"
    assert c.text("#title") == "hello there"
    assert not c.page.is_disabled("#input") and c.page.input_value("#input") == ""
    drawer(c)
    wait_for(c.page, "document.querySelectorAll('#list .item').length === 1")
    assert c.titles() == ["hello there"]
    c.page.keyboard.press("Escape")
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
    assert c.visible("#mic")


def test_ai_error_keeps_the_question_and_allows_retry(browser, base):
    c = Chat(browser, base)
    c.type_send("hello")
    run = c.calls("chat_send")[-1]["req"]["run"]
    c.emit("chat://error", {"run": run, "message": "Can't reach the AI. Check your internet connection."})
    c.page.wait_for_selector(".note.oops")
    assert c.text(".note.oops") == "Can't reach the AI. Check your internet connection."
    assert c.page.locator(".msg.assistant").count() == 0 and c.page.locator(".msg.user").count() == 1
    assert c.visible("#mic") and not c.page.is_disabled("#input")
    assert c.page.get_attribute("#avatar", "data-mood") == "oops"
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
    c.page.wait_for_selector("#attached .tile")
    assert c.text('#attached .tile[data-kind="text"] .nm') == "notes.txt"
    assert c.visible("#send") and not c.visible("#mic"), "an attachment alone can be sent"
    c.page.evaluate("""() => {
      const png = new File([new Uint8Array([137, 80, 78, 71])], 'pic.png', { type: 'image/png' });
      const dt = new DataTransfer(); dt.items.add(png);
      document.getElementById('input').dispatchEvent(new ClipboardEvent('paste', { clipboardData: dt, bubbles: true, cancelable: true }));
    }""")
    wait_for(c.page, "document.querySelectorAll('#attached .tile').length === 2")
    assert tiles(c, "image").locator("img.thumb").count() == 1
    c.drop("setup.exe", "application/octet-stream", "MZ")
    c.page.wait_for_selector(".note.oops")
    assert "setup.exe" in c.text(".note.oops")
    assert tiles(c).count() == 2
    c.shot("44-chat-attachments.png")
    c.type_send("what is in these?")
    atts = c.calls("chat_send")[-1]["req"]["attachments"]
    assert [(a["kind"], a["name"]) for a in atts] == [("text", "notes.txt"), ("image", "pic.png")]
    assert atts[0]["data"] == "buy milk" and atts[1]["mime"] == "image/png" and atts[1]["data"] == "iVBORw=="
    assert tiles(c).count() == 0, "the tray empties after sending"
    assert c.page.locator(".turn.user .polaroids img").count() == 1
    assert c.page.locator(".turn.user .fcard").count() == 1


def test_pdfs_go_as_files_and_office_files_are_read_by_teko(browser, base):
    doc = {"kind": "text", "name": "plan.docx", "mime": None, "data": "Step one"}
    c = Chat(browser, base, chat_read_file=doc)
    c.drop("report.pdf", "application/pdf", "%PDF-1.7")
    c.page.wait_for_selector('#attached .tile[data-kind="pdf"]')
    assert c.text('#attached .tile[data-kind="pdf"] .ext') == "PDF"
    c.drop("plan.docx", "application/vnd.openxmlformats-officedocument.wordprocessingml.document", "PK")
    c.page.wait_for_selector('#attached .tile[data-kind="text"]')
    read = c.calls("chat_read_file")[-1]
    assert read == {"name": "plan.docx", "data": "UEs="}
    assert c.text('#attached .tile[data-kind="text"] .ext') == "DOCX"
    c.type_send("sum up")
    atts = c.calls("chat_send")[-1]["req"]["attachments"]
    assert atts[0] == {"kind": "pdf", "name": "report.pdf", "mime": "application/pdf", "data": "JVBERi0xLjc="}
    assert atts[1] == doc
    assert c.page.locator(".turn.user .fcard").count() == 2


def test_an_office_file_teko_cannot_read_says_so(browser, base):
    c = Chat(browser, base, chat_read_file={"reject": "unreadable"})
    c.drop("broken.xlsx", "application/octet-stream", "nope")
    c.page.wait_for_selector(".note.oops")
    assert c.text(".note.oops").startswith("Teko could not read broken.xlsx")
    assert tiles(c).count() == 0


def test_at_most_six_attachments_and_remove(browser, base):
    c = Chat(browser, base)
    for i in range(7):
        c.drop(f"f{i}.txt", "text/plain", "x")
        c.page.wait_for_timeout(30)
    wait_for(c.page, "document.querySelectorAll('#attached .tile').length === 6")
    assert "up to 6" in c.text(".note.oops")
    c.page.click("#attached .tile .x")
    assert tiles(c).count() == 5


def test_screenshot_button_attaches_a_picture(browser, base):
    shot = {"kind": "image", "name": "screenshot.png", "mime": "image/png", "data": "iVBORw=="}
    c = Chat(browser, base, chat_screenshot=shot)
    c.page.click("#shot")
    c.page.wait_for_selector('#attached .tile[data-kind="image"]')
    assert c.calls("chat_send") == [], "nothing is sent until Send"
    c.type_send("read my screen")
    assert c.calls("chat_send")[-1]["req"]["attachments"] == [shot]


VOICE = {"transcript": "call mum at six", "dur_ms": 4200, "audio": "UklGRiQAAABXQVZF"}


def test_a_voice_note_records_with_live_bars_then_sends_its_words(browser, base):
    c = Chat(browser, base, chat_rec_stop=VOICE)
    c.page.click("#mic")
    c.page.wait_for_selector("#rec:not([hidden])")
    assert c.calls("chat_rec_start") == [None]
    assert not c.visible("#field") and not c.visible("#mic") and c.visible("#send")
    assert c.page.get_attribute("#avatar", "data-mood") == "listening" and c.text("#sub") == "Listening…"
    for lv in [0.01, 0.2, 0.05, 0.3]:
        c.emit("chat://level", lv)
    heights = c.page.eval_on_selector_all("#rec-bars i", "els => els.slice(-4).map(e => parseInt(e.style.height))")
    assert heights[1] > heights[0] and heights[3] > heights[2], heights
    c.shot("47-chat-recording.png")
    c.page.click("#send")
    req = c.calls("chat_send")[-1]["req"]
    assert c.calls("chat_rec_stop") == [None]
    assert req["text"] == ""
    [v] = req["attachments"]
    assert (v["kind"], v["name"], v["data"], v["dur_ms"]) == ("voice", "Voice note", "call mum at six", 4200)
    assert len(v["wave"]) == 4 and all(0 <= x <= 100 for x in v["wave"]) and "audio" not in v
    assert c.visible("#field") and not c.visible("#rec")
    c.page.wait_for_selector(".turn.user .voice")
    assert not c.page.is_disabled(".turn.user .voice .play"), "the recording plays in this window"
    assert c.text(".turn.user .voice .dur") == "0:04"
    c.page.click(".turn.user .transcript summary")
    assert "call mum at six" in c.text(".turn.user .transcript")
    assert c.text("#title") == "call mum at six"
    c.shot("48-chat-voice-sent.png")


def test_esc_or_trash_discards_a_voice_note(browser, base):
    c = Chat(browser, base)
    c.page.click("#mic")
    c.page.wait_for_selector("#rec:not([hidden])")
    c.page.keyboard.press("Escape")
    c.page.wait_for_selector("#rec", state="hidden")
    assert len(c.calls("chat_rec_cancel")) == 1 and c.calls("chat_close") == [], "Esc ends the note, not the window"
    c.page.click("#mic")
    c.page.wait_for_selector("#rec:not([hidden])")
    c.page.click("#rec-cancel")
    c.page.wait_for_selector("#rec", state="hidden")
    assert len(c.calls("chat_rec_cancel")) == 2 and c.calls("chat_send") == [] and c.visible("#mic")


def test_voice_problems_are_said_in_words(browser, base):
    c = Chat(browser, base, chat_rec_start={"reject": "mic_muted"})
    c.page.click("#mic")
    c.page.wait_for_selector(".note.oops")
    assert c.text(".note.oops").startswith("Your microphone is muted in Windows")
    assert c.visible("#mic") and not c.visible("#rec")
    c = Chat(browser, base, chat_rec_stop={"reject": "no_speech"})
    c.page.click("#mic")
    c.page.wait_for_selector("#rec:not([hidden])")
    c.page.click("#send")
    c.page.wait_for_selector(".note.oops")
    assert c.text(".note.oops").startswith("Teko did not hear anything")
    assert c.calls("chat_send") == [] and c.visible("#mic")


def test_a_saved_voice_note_shows_its_words_but_cannot_play(browser, base):
    note = {"id": 3, "title": "Call", "updated": 60, "msgs": [
        ["user", "", [{"kind": "voice", "name": "Voice note", "text": "remind me", "dur_ms": 3000, "wave": [10, 90, 40]}]],
        ["assistant", "Sure.", []],
    ]}
    c = Chat(browser, base, threads=[note], chat_initial=3)
    c.page.wait_for_selector(".turn.user .voice")
    assert c.page.is_disabled(".turn.user .voice .play")
    assert c.page.locator(".turn.user .voice .bars i").count() == 3
    assert c.text(".turn.user .voice .dur") == "0:03"
    assert c.page.locator(".msg.user").count() == 0, "no empty bubble for a voice-only message"


def test_search_marks_matches_as_text(browser, base):
    c = Chat(browser, base, threads=[TRIP, BUG])
    drawer(c)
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
    drawer(c)
    c.page.click('.item[data-id="1"]')
    c.page.wait_for_selector(".msg.user")
    drawer(c)
    c.page.click("#rename")
    c.page.fill("#title-edit", "  Rome 2027 ")
    c.page.press("#title-edit", "Enter")
    wait_for(c.page, "document.getElementById('title').textContent === 'Rome 2027'")
    assert c.calls("chat_rename")[-1] == {"id": 1, "title": "Rome 2027"}
    drawer(c)
    wait_for(c.page, "[...document.querySelectorAll('#list .item .t')].some((e) => e.textContent === 'Rome 2027')")
    c.page.click("#rename")
    c.page.press("#title-edit", "Escape")
    assert len(c.calls("chat_rename")) == 1, "Esc cancels"
    drawer(c)
    c.page.click("#delete")
    c.page.wait_for_selector(".welcome")
    assert c.calls("chat_delete")[-1] == {"id": 1}
    assert c.text("#title") == "New chat"
    drawer(c)
    wait_for(c.page, "document.querySelectorAll('#list .item').length === 1")
    assert c.titles() == ["Fix my script"]


def test_wipe_needs_two_clicks_then_clears_everything(browser, base):
    c = Chat(browser, base, threads=[TRIP, BUG])
    drawer(c)
    c.page.click("#wipe")
    assert c.text("#wipe") == "Click again to delete everything"
    assert c.calls("chat_wipe") == []
    c.page.click("#wipe")
    c.page.wait_for_selector(".welcome")
    assert len(c.calls("chat_wipe")) == 1
    drawer(c)
    wait_for(c.page, "document.getElementById('list').textContent === 'Your chats will appear here.'")
    assert c.text("#wipe") == "Delete all history"
    c.shot("46-chat-wiped.png")


def test_model_picker_for_existing_and_new_threads(browser, base):
    c = Chat(browser, base, threads=[dict(TRIP, model="gemini-3.8-pro")])
    drawer(c)
    c.page.click('.item[data-id="1"]')
    c.page.wait_for_selector(".msg")
    drawer(c)
    assert c.page.input_value("#model") == "gemini-3.8-pro"
    c.page.select_option("#model", "")
    assert c.calls("chat_set_model")[-1] == {"id": 1, "model": ""}
    c.page.click("#new")
    drawer(c)
    c.page.select_option("#model", "gemini-3.8-pro")
    assert len(c.calls("chat_set_model")) == 1, "no thread yet: nothing stored"
    c.page.keyboard.press("Escape")
    c.type_send("hi")
    assert c.calls("chat_send")[-1]["req"]["model"] == "gemini-3.8-pro"


def test_model_list_failure_falls_back_to_text(browser, base):
    err = {"default": "gemini-3.8-flash", "models": [], "error": "x"}
    c = Chat(browser, base, provider_models=err)
    drawer(c)
    assert not c.visible("#model") and c.visible("#model-text")
    c.page.fill("#model-text", "custom-1")
    c.page.press("#model-text", "Tab")
    c.page.keyboard.press("Escape")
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
    drawer(c)
    wait_for(c.page, "document.getElementById('list').textContent === 'Your chats will appear here.'")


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


def test_kumo_on_top_thinks_then_is_happy(browser, base):
    c = Chat(browser, base)
    assert c.page.get_attribute("#avatar", "data-mood") == "idle" and c.text("#sub") == "Kumo is here"
    c.type_send("hello there")
    assert c.page.get_attribute("#avatar", "data-mood") == "thinking" and c.text("#sub") == "Thinking…"
    run = c.calls("chat_send")[-1]["req"]["run"]
    c.answer(run, 100, "Hi!")
    c.page.wait_for_selector("#avatar[data-mood=happy]")
    assert c.text("#sub") == "Done"
    c.shot("43-chat-pebble-happy.png")


def test_the_users_mascot_svg_is_drawn_when_teko_sends_it(browser, base):
    svg = '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 10 10"><circle id="m-idle" cx="5" cy="5" r="4"/></svg>'
    moods = {m: svg.replace("m-idle", f"m-{m}") for m in ["idle", "listening", "thinking", "happy", "oops"]}
    c = Chat(browser, base, chat_mascot=moods)
    assert c.page.locator("#avart #m-idle").count() == 1
    c.type_send("hi")
    assert c.page.locator("#avart #m-thinking").count() == 1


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
