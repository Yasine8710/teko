"""Theme tests: Light, Dark and System tokens in theme.css, text contrast, and every window in both themes.

Run: python tests/ui/test_theme.py   (screenshots go to results/ui/theme-<window>-<theme>.png)
"""
import json
import pathlib
import re
import sys

from playwright.sync_api import sync_playwright

sys.path.insert(0, str(pathlib.Path(__file__).parent))
from test_bubble import OUT, STUB, serve  # noqa: E402

UI = pathlib.Path(__file__).parent.parent.parent / "src" / "ui"
PAGES = ["bubble", "settings", "chat", "brook", "finder", "onboarding", "region", "crash", "agent", "guide", "along", "whatsnew", "sheet", "convo"]


def tokens(block):
    return dict(re.findall(r"--([\w-]+):\s*([^;]+);", block))


def blocks():
    css = (UI / "theme.css").read_text(encoding="utf-8")
    light = tokens(re.search(r":root \{(.*?)\n\}", css, re.S).group(1))
    dark = tokens(re.search(r':root\[data-theme="dark"\] \{(.*?)\n\}', css, re.S).group(1))
    system = tokens(re.search(r"@media \(prefers-color-scheme: dark\) \{\s*:root:not\(\[data-theme=\"light\"\]\):not\(\[data-theme=\"dark\"\]\) \{(.*?)\n  \}\n\}", css, re.S).group(1))
    return light, dark, system


def rgb(v):
    v = v.strip()
    if v.startswith("#"):
        v = v[1:]
        if len(v) == 3:
            v = "".join(c * 2 for c in v)
        return tuple(int(v[i : i + 2], 16) for i in (0, 2, 4))
    m = re.match(r"rgba?\(([^)]*)\)", v)
    parts = [float(x) for x in m.group(1).split(",")]
    return tuple(parts[:3])


def lum(c):
    def ch(x):
        x /= 255
        return x / 12.92 if x <= 0.03928 else ((x + 0.055) / 1.055) ** 2.4
    r, g, b = (ch(x) for x in c)
    return 0.2126 * r + 0.7152 * g + 0.0722 * b


def contrast(a, b):
    la, lb = sorted((lum(a), lum(b)), reverse=True)
    return (la + 0.05) / (lb + 0.05)


PAIRS = [("text", "bg"), ("text", "surface"), ("muted", "bg"), ("muted", "surface"), ("on-accent", "accent"), ("accent", "surface"), ("tip-fg", "tip-bg"), ("ask-fg", "ask-bg"), ("ask-ic-fg", "ask-ic-bg"), ("oops", "surface"), ("text", "step-run"), ("text", "step-done"), ("text", "step-fail")]


def test_text_contrast_is_at_least_4_5_to_1_in_both_themes():
    light, dark, _ = blocks()
    bad = []
    for name, t in (("light", light), ("dark", dark)):
        merged = {**light, **t}
        for fg, bg in PAIRS:
            c = contrast(rgb(merged[fg]), rgb(merged[bg]))
            if c < 4.5:
                bad.append(f"{name}: {fg} on {bg} = {c:.2f}")
    assert not bad, bad


def test_dark_theme_defines_every_token_the_light_theme_changes_per_theme():
    light, dark, system = blocks()
    themed = {k for k in light if k in dark}
    assert {"bg", "surface", "text", "muted", "accent", "side", "hover", "tip-bg", "wash-1", "step-run"} <= themed
    assert dark == system, "System follows the same dark palette as an explicit Dark"
    missing = [k for k in ("bg", "surface", "line", "text", "muted", "accent", "on-accent", "oops", "happy", "card", "side", "fill", "drop") if k not in dark]
    assert not missing, missing


def test_no_stray_light_only_colours_left_in_the_windows():
    # A hard-coded white or near-white background would stay light in Dark. Shadows and overlays are fine.
    offenders = []
    for f in [*UI.glob("*.html"), *UI.glob("*.css")]:
        if f.name == "theme.css":
            continue
        for n, line in enumerate(f.read_text(encoding="utf-8").splitlines(), 1):
            if re.search(r"background:\s*(#fff\b|#ffffff|#f[0-9a-f]{5}\b|rgba\(255, 255, 255)", line) and "var(--" not in line.split("background:")[1].split(";")[0]:
                offenders.append(f"{f.name}:{n}")
    assert not offenders, offenders


def shot(browser, base, page, theme, scheme="light"):
    ctx = browser.new_context(viewport={"width": 840, "height": 620}, device_scale_factor=1, color_scheme=scheme)
    pg = ctx.new_page()
    res = {"get_settings": {"theme": theme, "ui_lang": "en", "provider": "gemini", "dock": "bottom_right", "actions": {"overrides": {}, "custom": []}, "brook_shortcut": "Ctrl+Alt+J", "shortcut": "Ctrl+Alt+Space"}}
    pg.add_init_script(STUB % json.dumps(res))
    pg.goto(f"{base}/{page}.html")
    for _ in range(30):
        if pg.evaluate("document.documentElement.dataset.theme") == (theme if theme != "system" else "system"):
            break
        pg.wait_for_timeout(100)
    pg.wait_for_timeout(250)
    attr = pg.evaluate("document.documentElement.dataset.theme")
    bg = pg.evaluate("getComputedStyle(document.documentElement).getPropertyValue('--bg').trim()")
    scheme_css = pg.evaluate("getComputedStyle(document.documentElement).colorScheme")
    pg.screenshot(path=str(OUT / f"theme-{page}-{theme}{'-os-dark' if scheme == 'dark' else ''}.png"))
    ctx.close()
    return attr, bg, scheme_css


def test_every_window_follows_the_setting(browser, base):
    for page in PAGES:
        attr, bg, cs = shot(browser, base, page, "dark")
        assert attr == "dark" and lum(rgb(bg)) < 0.1 and cs == "dark", (page, attr, bg, cs)
        attr, bg, cs = shot(browser, base, page, "light")
        assert attr == "light" and lum(rgb(bg)) > 0.5 and cs == "light", (page, attr, bg, cs)


def test_system_follows_windows_live(browser, base):
    for page in ("bubble", "settings"):
        attr, bg, _ = shot(browser, base, page, "system", scheme="dark")
        assert attr == "system" and lum(rgb(bg)) < 0.1, (page, "Windows dark", bg)
        attr, bg, _ = shot(browser, base, page, "system", scheme="light")
        assert attr == "system" and lum(rgb(bg)) > 0.5, (page, "Windows light", bg)
    ctx = browser.new_context(viewport={"width": 840, "height": 620}, color_scheme="light")
    pg = ctx.new_page()
    pg.add_init_script(STUB % json.dumps({"get_settings": {"theme": "system"}}))
    pg.goto(f"{base}/settings.html")
    pg.wait_for_timeout(300)
    before = pg.evaluate("getComputedStyle(document.documentElement).getPropertyValue('--bg').trim()")
    pg.emulate_media(color_scheme="dark")
    pg.wait_for_timeout(200)
    after = pg.evaluate("getComputedStyle(document.documentElement).getPropertyValue('--bg').trim()")
    ctx.close()
    assert before != after and lum(rgb(after)) < 0.1, "switching Windows to dark changes an open window without a reload"


def main():
    OUT.mkdir(parents=True, exist_ok=True)
    srv = serve()
    base = f"http://127.0.0.1:{srv.server_address[1]}"
    tests = [v for k, v in globals().items() if k.startswith("test_")]
    failed = 0
    with sync_playwright() as p:
        browser = p.chromium.launch(channel="msedge", headless=True)
        for fn in tests:
            try:
                fn(browser, base) if fn.__code__.co_argcount else fn()
                print(f"ok   {fn.__name__}")
            except Exception as e:  # noqa: BLE001 - report every test, then fail the run
                failed += 1
                print(f"FAIL {fn.__name__}: {e!r}")
        browser.close()
    srv.shutdown()
    print(f"{len(tests) - failed} passed, {failed} failed")
    sys.exit(1 if failed else 0)


if __name__ == "__main__":
    main()
