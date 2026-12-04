"""Accessibility checks (#86) across the windows: every control has a name a screen reader can
read, the keyboard reaches every control and shows where it is, and Windows high contrast
(forced colors) is followed.

Run: python tests/ui/test_a11y.py
"""
import pathlib
import sys

from playwright.sync_api import sync_playwright

sys.path.insert(0, str(pathlib.Path(__file__).parent))
from test_bubble import OPEN, Bubble, serve, take_violations, text_state  # noqa: E402
from test_chat import Chat  # noqa: E402
from test_finder import Finder  # noqa: E402
from test_menu import menu  # noqa: E402
from test_settings import Settings  # noqa: E402

# Accessible name as a screen reader computes it, simplified: aria-labelledby, aria-label,
# <label for>, a wrapping <label>, text content, title, then placeholder / alt.
UNNAMED = """() => {
  const name = (el) => {
    const by = el.getAttribute('aria-labelledby');
    if (by) return by.split(/\\s+/).map((id) => document.getElementById(id)?.textContent || '').join(' ').trim();
    if (el.getAttribute('aria-label')) return el.getAttribute('aria-label').trim();
    if (el.id) { const l = document.querySelector(`label[for="${el.id}"]`); if (l && l.textContent.trim()) return l.textContent.trim(); }
    const wrap = el.closest('label'); if (wrap && wrap.textContent.trim()) return wrap.textContent.trim();
    if (!['INPUT', 'SELECT', 'TEXTAREA'].includes(el.tagName) && el.textContent.trim()) return el.textContent.trim();
    return (el.getAttribute('title') || el.getAttribute('placeholder') || el.getAttribute('alt') || '').trim();
  };
  const shown = (el) => el.getClientRects().length > 0 && getComputedStyle(el).visibility !== 'hidden';
  return [...document.querySelectorAll('button, input:not([type=hidden]):not([type=file]), select, textarea, a[href], [role=button], [role=option], [role=tab], [role=menuitem], [tabindex="0"]')]
    .filter(shown).filter((el) => !name(el))
    .map((el) => el.outerHTML.slice(0, 120));
}"""


def unnamed(page):
    return page.evaluate(UNNAMED)


def test_settings_every_tab_names_every_control(browser, base):
    s = Settings(browser, base)
    missing = []
    for tab in ["general", "ai", "voice", "pebble", "actions", "convo", "brook", "memory", "history", "privacy", "about"]:
        s.tab(tab)
        missing += [f"{tab}: {m}" for m in unnamed(s.page)]
    assert not missing, missing


def test_bubble_menu_chat_and_finder_name_every_control(browser, base):
    missing = []
    b = Bubble(browser, base, text_state())
    missing += [f"bubble: {m}" for m in unnamed(b.page)]
    m = menu(browser, base, "ring")
    missing += [f"ring: {x}" for x in unnamed(m.page)]
    c = Chat(browser, base)
    missing += [f"chat: {x}" for x in unnamed(c.page)]
    f = Finder(browser, base)
    f.open()
    missing += [f"finder: {x}" for x in unnamed(f.page)]
    assert not missing, missing


def test_the_ring_menu_is_a_named_list_a_screen_reader_can_follow(browser, base):
    m = menu(browser, base, "ring")
    roles = m.page.evaluate("""() => {
      const box = document.querySelector('.menu-stage[role=menu]');
      const items = [...document.querySelectorAll('.mi')];
      return { box: !!box && !!(box.getAttribute('aria-label') || box.getAttribute('aria-labelledby')),
               items: items.map((i) => i.getAttribute('role')),
               selected: items.filter((i) => i.getAttribute('aria-selected') === 'true' || i.getAttribute('aria-current') === 'true').length,
               live: !!document.querySelector('[aria-live]') };
    }""")
    assert roles["box"], roles
    assert set(roles["items"]) <= {"menuitem", "option"} and roles["items"], roles
    assert roles["selected"] == 1, roles


def test_settings_works_by_keyboard_alone_with_a_visible_focus(browser, base):
    s = Settings(browser, base)
    seen = set()
    outline = []
    for _ in range(40):
        s.page.keyboard.press("Tab")
        info = s.page.evaluate("""() => { const e = document.activeElement;
          const ring = (x) => { const cs = getComputedStyle(x); return cs.outlineStyle !== 'none' || cs.boxShadow !== 'none'; };
          return [e.id || e.dataset.tab || e.tagName, ring(e) || (!!e.parentElement && ring(e.parentElement))] }""")
        seen.add(info[0])
        outline.append(info)
    assert len(seen) > 10, seen
    no_ring = [i for i, ok in outline if not ok and i not in ("BODY",)]
    assert not no_ring, no_ring
    # Tabs switch with the keyboard.
    s.page.focus('[data-tab="privacy"]')
    s.page.keyboard.press("Enter")
    assert s.visible("#privacy")


def test_high_contrast_follows_windows(browser, base):
    s = Settings(browser, base)
    s.page.emulate_media(forced_colors="active")
    s.page.wait_for_timeout(100)
    look = s.page.evaluate("""() => {
      const b = document.querySelector('.btn'); const cs = getComputedStyle(b);
      return { border: cs.borderStyle, forced: matchMedia('(forced-colors: active)').matches,
               bodyBg: getComputedStyle(document.body).backgroundImage };
    }""")
    assert look["forced"], look
    assert look["border"] != "none", "buttons keep a visible edge in high contrast"
    assert look["bodyBg"] == "none", "decorative gradients are dropped"
    b = Bubble(browser, base, text_state())
    b.page.emulate_media(forced_colors="active")
    b.page.wait_for_timeout(100)
    assert b.page.evaluate("getComputedStyle(document.querySelector('.btn, button')).borderStyle") != "none"


def main():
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
                errs = [e for c in OPEN for e in getattr(c, "errors", [])]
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
