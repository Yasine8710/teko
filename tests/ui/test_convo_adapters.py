"""Chat app adapters (conversation takeover): src/ui/convo/common.js + <app>.js run on a reduced
copy of each app's page (tests/ui/convo/<app>.html), served at the app's own path.

These pin the selectors and the "mine or theirs" rules; a real signed-in page can still differ,
which tests/live-checklist.md covers. Run: python tests/ui/test_convo_adapters.py
"""
import pathlib
import sys

from playwright.sync_api import sync_playwright

ROOT = pathlib.Path(__file__).resolve().parents[2]
KIT = (ROOT / "src" / "ui" / "convo" / "common.js").read_text(encoding="utf-8")
FIXTURES = ROOT / "tests" / "ui" / "convo"
OPEN = []


def adapter(browser, app, path):
    """The fixture served at https://fixture.test<path>, with the kit and the app's adapter."""
    page = browser.new_page(viewport={"width": 1200, "height": 800})
    OPEN.append(page)
    errors = []
    page.on("pageerror", lambda e: errors.append(str(e)))
    html = (FIXTURES / f"{app}.html").read_text(encoding="utf-8")
    page.route("https://fixture.test/**", lambda r: r.fulfill(status=200, content_type="text/html; charset=utf-8", body=html))
    page.goto(f"https://fixture.test{path}")
    page.add_script_tag(content=KIT + "\n" + (ROOT / "src" / "ui" / "convo" / f"{app}.js").read_text(encoding="utf-8"))
    page.evaluate("window.__pressed = 0; document.addEventListener('click', () => window.__pressed++, true)")
    page.errors = errors
    return page


def t(page, call):
    return page.evaluate(f"window.__teko.{call}")


def typed_and_pressed(page, box):
    sent = t(page, 'send("hi\\nthere")')
    assert sent is True, f"send: {sent!r}"
    typed = page.inner_text(box).replace("\r", "")
    assert typed == "hi\nthere", f"typed: {typed!r}"
    early = t(page, "submit(false)")
    assert early == "wait", f"submit(false): {early!r}"
    done = t(page, "submit(true)")
    assert done == "pressed", f"submit(true): {done!r}"
    assert page.evaluate("window.__pressed") >= 1, "no click reached the page"


def test_whatsapp(browser):
    p = adapter(browser, "whatsapp", "/")
    assert t(p, "signedIn()") is True
    assert t(p, "unread()") == [
        {"key": "Sara Ben Ali", "name": "Sara Ben Ali", "preview": "are you free tonight?"},
        {"key": "Mom", "name": "Mom", "preview": "call me"},
    ]
    assert [c["name"] for c in t(p, "chats()")] == ["Sara Ben Ali", "Sami", "Mom"]
    assert t(p, "current()") == "Sara Ben Ali"
    # true_/false_ ids decide; without the mark, the side the message is drawn on does.
    assert t(p, "lines()") == [
        {"mine": False, "words": "are you free tonight?"},
        {"mine": True, "words": "maybe, why?"},
        {"mine": False, "words": "movie at 9"},
        {"mine": True, "words": "sounds good"},
    ]
    typed_and_pressed(p, "#main footer div[contenteditable]")


def test_telegram(browser):
    p = adapter(browser, "telegram", "/k/")
    assert t(p, "signedIn()") is True
    assert t(p, "unread()") == [{"key": "101", "name": "Lina", "preview": "running late?"}]
    assert t(p, "chats()") == [{"key": "101", "name": "Lina"}, {"key": "102", "name": "Karim Haddad"}]
    assert t(p, "current()") == "102"
    # Times and reactions inside a bubble are not words.
    assert t(p, "lines()") == [
        {"mine": False, "words": "did you send the file?"},
        {"mine": True, "words": "yes, check your mail"},
    ]
    typed_and_pressed(p, ".input-message-input")


def test_messenger(browser):
    p = adapter(browser, "messenger", "/messages/t/1001/")
    assert t(p, "signedIn()") is True
    assert t(p, "unread()") == [{"key": "1001", "name": "Sam Taylor", "preview": "see you at 8"}]
    assert t(p, "chats()") == [{"key": "1001", "name": "Sam Taylor"}, {"key": "1002", "name": "Noor"}]
    assert t(p, "current()") == "1001"
    assert t(p, "lines()") == [
        {"mine": False, "words": "where are you?"},
        {"mine": True, "words": "on my way"},
    ]
    typed_and_pressed(p, "div[role='main'] div[role='textbox']")


def test_instagram(browser):
    p = adapter(browser, "instagram", "/direct/t/7/")
    assert t(p, "signedIn()") is True
    # The notes strip (short row) is not a chat; "Unread" is a hidden line in the row.
    assert t(p, "unread()") == [{"key": "Yasmine", "name": "Yasmine", "preview": "haha ok"}]
    assert t(p, "chats()") == [{"key": "Yasmine", "name": "Yasmine"}, {"key": "Adam R", "name": "Adam R"}]
    assert t(p, "current()") == "Yasmine"
    assert t(p, "lines()") == [
        {"mine": False, "words": "are we still on for friday?"},
        {"mine": True, "words": "yes!"},
    ]
    typed_and_pressed(p, "[role='textbox']")


MEDIA = """
(async () => {
  // A 0.5 s 44.1 kHz stereo tone as WAV (the page decodes it like a voice note's OGG).
  const rate = 44100, n = rate / 2, dv = new DataView(new ArrayBuffer(44 + n * 4));
  const tag = (o, s) => [...s].forEach((c, i) => dv.setUint8(o + i, c.charCodeAt(0)));
  tag(0, "RIFF"); dv.setUint32(4, 36 + n * 4, true); tag(8, "WAVE"); tag(12, "fmt "); dv.setUint32(16, 16, true);
  dv.setUint16(20, 1, true); dv.setUint16(22, 2, true); dv.setUint32(24, rate, true); dv.setUint32(28, rate * 4, true);
  dv.setUint16(32, 4, true); dv.setUint16(34, 16, true); tag(36, "data"); dv.setUint32(40, n * 4, true);
  for (let i = 0; i < n; i++) { const v = Math.sin(i / 10) * 8000; dv.setInt16(44 + i * 4, v, true); dv.setInt16(46 + i * 4, v, true); }
  const audio = URL.createObjectURL(new Blob([dv.buffer], { type: "audio/wav" }));
  const c = document.createElement("canvas"); c.width = 1600; c.height = 900;
  const g = c.getContext("2d"); g.fillStyle = "#c33"; g.fillRect(0, 0, 1600, 900);
  const photo = await new Promise((r) => c.toBlob((b) => r(URL.createObjectURL(b)), "image/png"));
  const main = document.querySelector("#main");
  const add = (id, html) => { const d = document.createElement("div"); d.setAttribute("data-id", id); d.innerHTML = html; main.append(d); };
  add("false_v", `<audio src="${audio}"></audio>`);
  add("false_p", `<img src="${photo}" style="width:240px;height:135px"><span class="selectable-text">look at this</span>`);
  add("true_p", `<img src="${photo}" style="width:240px;height:135px">`);
  add("false_e", `<img src="${photo}" style="width:20px;height:20px"><span class="selectable-text">tiny emoji only</span>`);
})()
"""


def take(p, ref):
    assert t(p, f"mediaStart({ref!r})") is True
    for _ in range(100):
        v = t(p, f"mediaTake({ref!r})")
        if v:
            return v
        p.wait_for_timeout(100)
    raise AssertionError("media never came")


def test_voice_notes_and_photos_are_read_in_the_page(browser):
    import base64
    import struct

    p = adapter(browser, "whatsapp", "/")
    p.evaluate(MEDIA)
    lines = t(p, "lines()")[4:]
    assert [(l["mine"], l["words"], l.get("media")) for l in lines] == [
        (False, "", "voice"),
        (False, "look at this", "photo"),
        (True, "", "photo"),
        (False, "tiny emoji only", None),
    ], lines
    voice = take(p, lines[0]["ref"])
    wav = base64.b64decode(voice["b64"])
    assert voice["mime"] == "audio/wav" and wav[:4] == b"RIFF"
    channels, rate = struct.unpack("<HI", wav[22:28])
    assert (channels, rate) == (1, 16000), "16 kHz mono for every transcriber"
    assert abs(len(wav) - 44 - 16000) < 400, "half a second"
    photo = take(p, lines[1]["ref"])
    jpg = base64.b64decode(photo["b64"])
    assert photo["mime"] == "image/jpeg" and jpg[:2] == b"\xff\xd8"
    assert t(p, "mediaStart('nope')") is False, "a line that is gone"
    assert not p.errors, p.errors


def test_groups_carry_their_marks(browser):
    p = adapter(browser, "telegram", "/k/")
    # A group row (negative peer id) whose preview says the person was replied to.
    p.evaluate("""(() => {
      const row = document.querySelector("[data-peer-id='101']").cloneNode(true);
      row.setAttribute("data-peer-id", "-55");
      row.querySelectorAll("*").forEach((e) => e.getAttribute("data-peer-id") && e.setAttribute("data-peer-id", "-55"));
      row.querySelector(".peer-title").textContent = "Family";
      row.querySelector(".row-subtitle, .dialog-subtitle, .user-last-message").textContent = "Sam replied to you: are you coming?";
      document.querySelector("[data-peer-id='101']").parentElement.append(row);
    })()""")
    u = {x["key"]: x for x in t(p, "unread()")}
    assert u["101"] == {"key": "101", "name": "Lina", "preview": "running late?"}, "a person's chat has no marks"
    assert u["-55"]["group"] is True and u["-55"]["mentioned"] is True, u["-55"]


def test_a_signed_out_page_says_so(browser):
    p = adapter(browser, "instagram", "/accounts/login/")
    assert t(p, "signedIn()") is False


def main():
    tests = [v for k, v in globals().items() if k.startswith("test_")]
    failed = 0
    with sync_playwright() as pw:
        browser = pw.chromium.launch(channel="msedge", headless=True)
        for fn in tests:
            OPEN.clear()
            try:
                fn(browser)
                errs = [e for p in OPEN for e in p.errors]
                assert not errs, f"page errors: {errs}"
                print(f"ok   {fn.__name__}")
            except Exception as e:  # noqa: BLE001 - report every test, then fail the run
                failed += 1
                print(f"FAIL {fn.__name__}: {e!r}")
            for p in OPEN:
                p.close()
        browser.close()
    print(f"{len(tests) - failed} passed, {failed} failed")
    sys.exit(1 if failed else 0)


if __name__ == "__main__":
    main()
