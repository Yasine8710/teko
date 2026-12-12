import { gsap } from "gsap";
import { ScrollTrigger } from "gsap/ScrollTrigger";
import { initKumo } from "./kumo";
import { initHero } from "./hero";
import { initChapters } from "./chapters";

gsap.registerPlugin(ScrollTrigger);
const reduced = matchMedia("(prefers-reduced-motion: reduce)").matches;
const fine = matchMedia("(hover: hover) and (pointer: fine)").matches;
const $$ = <T extends Element = HTMLElement>(s: string, r: ParentNode = document) => [...r.querySelectorAll<T>(s)];

/** Runs fn while el is on screen (pauses loops off-screen). */
function whileVisible(el: Element, start: () => void, stop: () => void, threshold = .2) {
  new IntersectionObserver(([e]) => (e.isIntersecting ? start() : stop()), { threshold }).observe(el);
}

// Native scrolling: it runs on the compositor, so it stays smooth even while the page is busy
// (a JS smooth-scroll library freezes the scroll whenever the main thread hitches). Anchors glide via CSS.

// Decode every image while the browser is idle, so SVG mascots are not rasterized mid-scroll.
const warm = () => $$<HTMLImageElement>("img").forEach((i) => { i.loading = "eager"; i.decode?.().catch(() => {}); });
"requestIdleCallback" in window ? (window as any).requestIdleCallback(warm, { timeout: 2000 }) : setTimeout(warm, 1000);

// Sections on screen get .inview so their CSS loops run; the rest stay paused.
{
  const io = new IntersectionObserver((es) => es.forEach((e) => e.target.classList.toggle("inview", e.isIntersecting)), { rootMargin: "100px 0px" });
  $$("main > section, footer.foot").forEach((s) => io.observe(s));
}

initKumo(reduced);
initHero(reduced);
// Everything below the hero starts when the browser is idle, in small steps, so first load stays responsive.
const idle = (fn: () => void) => ((window as any).requestIdleCallback ? (window as any).requestIdleCallback(fn, { timeout: 1200 }) : setTimeout(fn, 200));
idle(() => {
  initChapters(reduced);

  // Reveals: fade + 16 px rise, 60 ms stagger, once. Things already on screen at load stay put (readable at first paint).
  if (!reduced) {
    const pending = $$("[data-reveal]").filter((el) => el.getBoundingClientRect().top > innerHeight * .92);
    gsap.set(pending, { opacity: 0, y: 16 });
    ScrollTrigger.batch(pending, { start: "top 90%", once: true, onEnter: (b) => gsap.to(b, { opacity: 1, y: 0, duration: .7, stagger: .06, ease: "back.out(1.4)", overwrite: true }) });
  }

  // Nav: floating glass pill after the first screen; mobile sheet with staggered links.
  {
    const nav = document.querySelector<HTMLElement>("[data-nav]")!;
    const onScroll = () => nav.classList.toggle("small", scrollY > 80);
    addEventListener("scroll", onScroll, { passive: true }); onScroll();
    const sheet = document.querySelector<HTMLElement>("[data-sheet]")!, btn = document.querySelector<HTMLButtonElement>("[data-menu]")!;
    const open = (on: boolean) => {
      sheet.hidden = !on; btn.setAttribute("aria-expanded", String(on)); document.body.style.overflow = on ? "hidden" : "";
      if (on) { (sheet.querySelector("a") as HTMLElement).focus(); if (!reduced) gsap.from($$("li", sheet), { y: 24, opacity: 0, duration: .5, stagger: .06, ease: "back.out(1.6)" }); } else btn.focus();
    };
    btn.addEventListener("click", () => open(true));
    sheet.querySelector("[data-menu-close]")!.addEventListener("click", () => open(false));
    $$("[data-sheet-link]", sheet).forEach((a) => a.addEventListener("click", () => open(false)));
    addEventListener("keydown", (e) => { if (e.key === "Escape" && !sheet.hidden) open(false); });
  }

  // Copy link (phones).
  $$<HTMLButtonElement>("[data-copy]").forEach((b) => b.addEventListener("click", async () => {
    try { await navigator.clipboard.writeText(b.dataset.copy!); b.textContent = "Copied"; } catch { b.textContent = b.dataset.copy!; }
    setTimeout(() => (b.textContent = "Copy link"), 2000);
  }));

  // Magnetic download buttons.
  if (fine && !reduced) $$("[data-magnetic]").forEach((el) => {
    el.addEventListener("pointermove", (e) => { const r = el.getBoundingClientRect(); gsap.to(el, { x: (e.clientX - r.left - r.width / 2) * .25, y: (e.clientY - r.top - r.height / 2) * .35, duration: .4, ease: "power3.out" }); });
    el.addEventListener("pointerleave", () => gsap.to(el, { x: 0, y: 0, duration: .7, ease: "elastic.out(1, .4)" }));
  });

  // Draggable windows (title bar), HeyClicky-style desktop play. Uses the CSS translate property so GSAP transforms still work.
  $$("[data-drag]").forEach((win) => {
    const bar = win.querySelector<HTMLElement>(".win-bar")!;
    let sx = 0, sy = 0, ox = 0, oy = 0;
    bar.addEventListener("pointerdown", (e) => {
      if (innerWidth < 1024) return;
      bar.setPointerCapture(e.pointerId); win.classList.add("dragging");
      sx = e.clientX; sy = e.clientY; win.style.zIndex = "5";
      const m = /(-?[\d.]+)px (-?[\d.]+)px/.exec(win.style.translate || ""); ox = m ? +m[1] : 0; oy = m ? +m[2] : 0;
    });
    bar.addEventListener("pointermove", (e) => { if (win.classList.contains("dragging")) win.style.translate = `${ox + e.clientX - sx}px ${oy + e.clientY - sy}px`; });
    const end = () => win.classList.remove("dragging");
    bar.addEventListener("pointerup", end); bar.addEventListener("pointercancel", end);
  });

  // Bento: tilt 3 degrees with a cursor-follow glow.
  if (fine && !reduced) $$(".b").forEach((c) => {
    c.addEventListener("pointermove", (e) => {
      const r = c.getBoundingClientRect(), x = (e.clientX - r.left) / r.width, y = (e.clientY - r.top) / r.height;
      c.style.setProperty("--mx", `${x * 100}%`); c.style.setProperty("--my", `${y * 100}%`);
      if (!c.classList.contains("themes")) c.style.transform = `perspective(900px) rotateX(${(.5 - y) * 6}deg) rotateY(${(x - .5) * 6}deg)`;
    });
    c.addEventListener("pointerleave", () => { c.style.transform = ""; });
  });

  // Read aloud: words light up one by one.
  $$("[data-read]").forEach((p) => {
    const w = $$("span", p); let i = 0, t = 0;
    const step = () => { w.forEach((s, j) => { s.classList.toggle("done", j < i); s.classList.toggle("now", j === i); }); i = (i + 1) % (w.length + 3); };
    if (reduced) { i = w.length; step(); return; }
    whileVisible(p, () => { t ||= window.setInterval(step, 380); }, () => { clearInterval(t); t = 0; });
  });

  // Dictation: words appear as the wave moves.
  $$<HTMLElement>("[data-dict]").forEach((el) => {
    const full = el.dataset.text!, wave = $$("i", el.closest(".b")!);
    if (reduced) { el.textContent = full; return; }
    const tl = gsap.timeline({ repeat: -1, repeatDelay: 1.4, paused: true });
    const p = { n: 0 };
    tl.set(p, { n: 0 }).to(p, { n: full.length, duration: 3.2, ease: "none", onUpdate: () => { el.textContent = full.slice(0, Math.round(p.n)); wave.forEach((d, j) => (d.style.transform = `scaleY(${1 + 2.4 * Math.abs(Math.sin(p.n * .7 + j))})`)); } })
      .call(() => wave.forEach((d) => (d.style.transform = "")));
    whileVisible(el, () => tl.play(), () => tl.pause());
  });

  // Highlight and ask: the ring hops along the bars.
  $$("[data-ask-ring]").forEach((r) => {
    if (reduced) return;
    const tl = gsap.timeline({ repeat: -1, paused: true }).fromTo(r, { x: -60, y: 50, scale: .6, opacity: 0 }, { x: 0, y: 0, scale: 1, opacity: 1, duration: .8, ease: "back.out(1.8)" }).to(r, { scale: 1.12, duration: .3, yoyo: true, repeat: 3 }).to(r, { opacity: 0, duration: .4 }, "+=.6");
    whileVisible(r, () => tl.play(), () => tl.pause());
  });

  // Languages: EN, FR, AR (RTL), ES, DE.
  $$("[data-langs]").forEach((box) => {
    const ls = $$(".lang", box); let i = 0, t = 0;
    if (reduced) return;
    whileVisible(box, () => { t ||= window.setInterval(() => { ls[i].classList.remove("on"); i = (i + 1) % ls.length; ls[i].classList.add("on"); }, 2200); }, () => { clearInterval(t); t = 0; });
  });

  // Memory: forget one with a click; they come back after a moment so the demo never empties.
  $$<HTMLButtonElement>("[data-forget]").forEach((b) => b.addEventListener("click", () => {
    const li = b.parentElement!;
    li.style.opacity = "0"; li.style.transform = "translateX(24px)";
    setTimeout(() => { li.style.opacity = ""; li.style.transform = ""; }, 2600);
  }));

  // Mascots: hover or focus runs through the moods.
  const MOODS = ["listening", "thinking", "happy", "oops", "sleeping", "idle"];
  $$<HTMLButtonElement>("[data-mascot]").forEach((b) => {
    const img = b.querySelector("img")!, id = b.dataset.mascot!; let t = 0, i = 0;
    let warm = false;
    const go = () => { if (t) return; if (!warm) { warm = true; MOODS.forEach((m) => { new Image().src = `/mascots/${id}-${m}.svg`; }); } i = 0; t = window.setInterval(() => { img.src = `/mascots/${id}-${MOODS[i++ % MOODS.length]}.svg`; }, 520); };
    const stop = () => { clearInterval(t); t = 0; img.src = `/mascots/${id}-idle.svg`; };
    b.addEventListener("pointerenter", go); b.addEventListener("focus", go);
    b.addEventListener("pointerleave", stop); b.addEventListener("blur", stop);
    b.addEventListener("click", () => (t ? stop() : go()));
  });

  // Your AI: picking a provider redraws the diagram target.
  {
    const name = document.querySelector<HTMLElement>("[data-provider-name]");
    $$<HTMLButtonElement>("[data-provider]").forEach((b, _i, all) => b.addEventListener("click", () => {
      all.forEach((x) => { x.classList.toggle("on", x === b); x.setAttribute("aria-pressed", String(x === b)); });
      if (name) { name.textContent = b.dataset.provider!; if (!reduced) gsap.fromTo(name.parentElement, { scale: .92 }, { scale: 1, duration: .5, ease: "back.out(2)" }); }
    }));
  }

  // Count-ups for the four measured numbers.
  $$<HTMLElement>("[data-count]").forEach((el) => {
    const to = +el.dataset.count!, dec = +el.dataset.dec!;
    if (reduced) return;
    const o = { v: 0 };
    el.textContent = (0).toFixed(dec);
    ScrollTrigger.create({ trigger: el, start: "top 88%", once: true, onEnter: () => gsap.to(o, { v: to, duration: 1.6, ease: "power3.out", onUpdate: () => { el.textContent = o.v.toFixed(dec); } }) });
  });

  // Shortcut keyboard: hover a combo or press real keys.
  {
    const board = document.querySelector<HTMLElement>("[data-board]");
    if (board) {
      const now = board.querySelector<HTMLElement>("[data-sc-now]")!;
      const combos = $$<HTMLButtonElement>("[data-combo]", board);
      const keysFor = (k: string) => $$(`.kbd[data-k="${CSS.escape(k)}"]`, board);
      const light = (keys: string[]) => { $$(".kbd.lit", board).forEach((k) => k.classList.remove("lit")); keys.forEach((k) => keysFor(k).forEach((el) => el.classList.add("lit"))); };
      const show = (c?: HTMLButtonElement) => {
        combos.forEach((x) => x.classList.toggle("on", x === c));
        now.textContent = c ? `${c.querySelector(".lbl")!.textContent}: ${c.querySelector(".what")!.textContent}` : "Press a shortcut";
        now.classList.toggle("hit", !!c);
      };
      combos.forEach((c) => {
        const on = () => { light(c.dataset.combo!.split("+")); show(c); };
        c.addEventListener("pointerenter", on); c.addEventListener("focus", on); c.addEventListener("click", on);
      });
      const held = new Set<string>();
      let visible = false;
      whileVisible(board, () => (visible = true), () => (visible = false), .3);
      const norm = (e: KeyboardEvent) => (e.key.length === 1 ? e.key.toLowerCase() : e.key.toLowerCase());
      addEventListener("keydown", (e) => {
        if (!visible) return;
        const k = norm(e); held.add(k);
        keysFor(k).forEach((el) => el.classList.add("down"));
        light([...held]);
        const id = ["control", "alt", ...[...held].filter((x) => x !== "control" && x !== "alt")].filter((x) => held.has(x)).join("+");
        const hit = combos.find((c) => c.dataset.combo === id);
        if (hit) { show(hit); if (id !== "alt") e.preventDefault(); }
      });
      addEventListener("keyup", (e) => { const k = norm(e); held.delete(k); keysFor(k).forEach((el) => el.classList.remove("down")); if (!held.size) light([]); });
      addEventListener("blur", () => { held.clear(); $$(".kbd.down, .kbd.lit", board).forEach((x) => x.classList.remove("down", "lit")); });
    }
  }
  ScrollTrigger.refresh();
});

// Refresh triggers once fonts settle (layout shifts move start points).
document.fonts?.ready.then(() => ScrollTrigger.refresh());
