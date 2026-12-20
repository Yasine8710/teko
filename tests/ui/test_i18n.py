"""UI language tests (#16): every language file has every key with the same {placeholders}, and the
Settings and Brook pages render each language without raw keys, with the right direction and no sideways overflow.

Run: python tests/ui/test_i18n.py   (screenshots go to results/ui/)
"""
import json
import pathlib
import re
import sys

from playwright.sync_api import sync_playwright

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parent))
from test_bubble import OPEN, OUT, STUB, serve, take_violations  # noqa: E402
from test_settings import Settings  # noqa: E402

I18N = pathlib.Path(__file__).resolve().parents[2] / "src" / "ui" / "i18n"
LANGS = ["fr", "ar", "es", "de", "fa", "tr", "zh"]
RTL = ("ar", "fa")
EN = json.loads((I18N / "en.json").read_text(encoding="utf-8"))


def holes(s):
    return sorted(re.findall(r"\{\w+\}", s))


def test_every_language_has_every_key_and_placeholder(browser, base):
    for lang in LANGS:
        d = json.loads((I18N / f"{lang}.json").read_text(encoding="utf-8"))
        assert set(d) == set(EN), f"{lang}: missing {sorted(set(EN) - set(d))[:5]} extra {sorted(set(d) - set(EN))[:5]}"
        for k, v in d.items():
            assert v.strip(), f"{lang}.{k} is empty"
            assert holes(v) == holes(EN[k]), f"{lang}.{k}: {holes(v)} != {holes(EN[k])}"


def test_languages_are_really_translated(browser, base):
    same = {"fr": 0, "es": 0, "de": 0, "tr": 0}
    for lang in same:
        d = json.loads((I18N / f"{lang}.json").read_text(encoding="utf-8"))
        same[lang] = sum(1 for k in EN if d[k] == EN[k] and len(EN[k]) > 12)
    assert all(n < 12 for n in same.values()), f"long strings left in English: {same}"
    ar = json.loads((I18N / "ar.json").read_text(encoding="utf-8"))
    latin = [k for k, v in ar.items() if len(v) > 12 and not re.search(r"[؀-ۿ]", v)]
    assert not latin, f"Arabic strings without Arabic: {latin[:5]}"
    # #264 #266: Persian in Arabic script, Chinese in Han characters
    fa = json.loads((I18N / "fa.json").read_text(encoding="utf-8"))
    latin = [k for k, v in fa.items() if len(v) > 12 and not re.search(r"[؀-ۿ]", v)]
    assert not latin, f"Persian strings without Persian: {latin[:5]}"
    zh = json.loads((I18N / "zh.json").read_text(encoding="utf-8"))
    latin = [k for k, v in zh.items() if len(v) > 12 and not re.search(r"[一-鿿]", v)]
    assert not latin, f"Chinese strings without Chinese: {latin[:5]}"


def overflow(page):
    return page.evaluate("document.documentElement.scrollWidth - document.documentElement.clientWidth")


def test_settings_renders_each_language(browser, base):
    for lang in LANGS:
        s = Settings(browser, base, settings={"ui_lang": lang})
        html = s.page.evaluate("[document.documentElement.lang, document.documentElement.dir]")
        assert html == [lang, "rtl" if lang in RTL else "ltr"], (lang, html)
        assert s.page.input_value("#lang") == lang
        for tab in ["general", "ai", "voice", "pebble", "actions", "brook", "memory", "history", "privacy", "about"]:
            s.tab(tab)
            s.page.wait_for_timeout(120)
            raw = re.findall(r"\b[a-z]+\.[a-z_]+\b", s.page.inner_text("body"))
            assert not raw, f"{lang}/{tab}: raw keys {raw[:4]}"
            assert overflow(s.page) <= 0, f"{lang}/{tab}: sideways overflow {overflow(s.page)}px"
        if lang in ("ar", "fr", "fa", "zh"):
            s.tab("general")
            s.page.wait_for_timeout(900)
            s.shot(f"i18n-settings-{lang}.png")
        s.page.close()


def test_brook_renders_each_language(browser, base):
    jobs = [{"id": 1, "name": "ubuntu.iso", "state": "run", "error": "", "percent": 40.0, "total": 6_000_000_000, "done": 2_400_000_000, "speed": 12_000_000.0, "conns": 8, "note": ""}]
    for lang in LANGS:
        page = browser.new_page(viewport={"width": 300, "height": 520}, device_scale_factor=2)
        res = {"get_settings": {"ui_lang": lang}, "brook_state": jobs, "brook_resize": None, "brook_take_open": False}
        page.add_init_script(STUB % json.dumps(res))
        page.goto(f"{base}/brook.html")
        page.wait_for_selector("#badge", state="attached")
        page.click("#badge")
        page.wait_for_selector("#card", state="visible")
        page.wait_for_timeout(500)
        assert page.get_attribute("html", "dir") == ("rtl" if lang in RTL else "ltr")
        text = page.inner_text("#card")
        assert not re.search(r"\bbrook\.\w+", text), f"{lang}: raw key in {text!r}"
        assert page.get_attribute("#url", "placeholder") not in ("", "brook.paste")
        if lang == "ar":
            page.screenshot(path=str(OUT / "i18n-brook-ar.png"))
        page.close()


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
