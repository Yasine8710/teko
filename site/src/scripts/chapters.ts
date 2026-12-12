// Feature chapters. Desktop: each demo is scrubbed by scroll. Under 1024 px: plays once when half visible.
// Reduced motion: the final frame, no animation.
import { gsap } from "gsap";
import { ScrollTrigger } from "gsap/ScrollTrigger";

/** Types data-text into el, reversible under scrub. */
function type(el: HTMLElement, duration: number, onStep?: (k: number) => void) {
  const full = el.dataset.text || "";
  const p = { n: 0 };
  return gsap.to(p, { n: full.length, duration, ease: "none", onUpdate: () => { el.textContent = full.slice(0, Math.round(p.n)); onStep?.(p.n / full.length); } });
}

function voice(a: HTMLElement) {
  const q = <T extends Element = HTMLElement>(s: string) => a.querySelector<T>(s)!;
  const dots = [...a.querySelectorAll<HTMLElement>("[data-v-wave] i")];
  const steps = [...a.querySelectorAll<HTMLElement>("[data-v-steps] li")];
  const live = q("[data-v-live]");
  const tl = gsap.timeline({ paused: true, defaults: { ease: "power2.out", duration: .4 } });
  tl.add(type(q("[data-v-said]"), 3, (k) => dots.forEach((d, i) => { d.style.transform = `scaleY(${k >= 1 ? 1 : 1 + 2.6 * Math.abs(Math.sin(k * 40 + i * .9))})`; })));
  steps.forEach((li, i) => {
    if (li.classList.contains("risky")) {
      tl.to(li, { color: "#1b2336" }).fromTo(q("[data-v-approve]"), { opacity: 0, y: 14 }, { opacity: 1, y: 0, ease: "back.out(1.7)" })
        .to(q("[data-v-enter]"), { y: 3, duration: .15, yoyo: true, repeat: 1 }, "+=.5")
        .to(q("[data-v-approve]"), { opacity: 0, y: 8 });
    } else tl.to(li, { color: "#1b2336" }, i ? "+=.1" : "+=.3");
    tl.to(li.querySelector(".tick"), { backgroundColor: "#2e9c82", borderColor: "#2e9c82", duration: .25 }, "+=.15").to(li.querySelector(".tick svg"), { opacity: 1, duration: .2 }, "<");
  });
  tl.fromTo(q("[data-v-done]"), { opacity: 0, y: 8 }, { opacity: 1, y: 0 });
  tl.eventCallback("onUpdate", () => {
    const p = tl.progress();
    live.textContent = p < .32 ? "Listening" : p < .4 ? "Planning" : p < .97 ? "Running" : "Done";
    live.classList.toggle("ok", p >= .97);
  });
  return tl;
}

function brook(a: HTMLElement) {
  const q = (s: string) => a.querySelector<HTMLElement>(s)!;
  const lanes = [...a.querySelectorAll<HTMLElement>(".lane")], fills = [...a.querySelectorAll<HTMLElement>(".lane i")];
  const speed = q("[data-b-speed]"), pct = q("[data-b-pct]"), sha = q("[data-b-sha]"), shaText = q("[data-b-sha-text]");
  const s = { mb: 0, p: 0, ok: 0 };
  const tl = gsap.timeline({ paused: true, defaults: { ease: "power2.out" } });
  tl.fromTo(q("[data-b-toast]"), { opacity: 0, y: -10 }, { opacity: 1, y: 0, duration: .5 })
    // one bar splits into 8 lanes
    .fromTo(lanes, { y: (i) => -i * 17, opacity: (i) => (i ? 0 : 1) }, { y: 0, opacity: 1, duration: .8, stagger: .03, ease: "back.out(1.4)" }, "+=.3")
    .addLabel("go");
  // each lane fills at its own pace, all finish together
  fills.forEach((f, i) => tl.fromTo(f, { scaleX: 0 }, { scaleX: 1, duration: 3, ease: ["power1.in", "power2.out", "sine.inOut", "power3.out", "none", "power1.out", "circ.out", "sine.in"][i] }, "go"));
  tl.to(s, { mb: 42.6, duration: .8, ease: "power2.out", onUpdate: () => { speed.textContent = `${s.mb.toFixed(1)} MB/s`; } }, "go")
    .to(s, { p: 100, duration: 3, ease: "none", onUpdate: () => { pct.textContent = `${Math.round(s.p)}%`; } }, "go")
    .to(s, { mb: 0, duration: .3, onUpdate: () => { speed.textContent = s.mb > .5 ? `${s.mb.toFixed(1)} MB/s` : "Done"; } })
    .to(sha, { opacity: 1, duration: .3 })
    .to(s, { ok: 1, duration: .6, onUpdate: () => { const ok = s.ok > .99; sha.classList.toggle("ok", ok); shaText.textContent = ok ? "SHA-256 matches" : "Checking SHA-256"; } });
  return tl;
}

function finder(a: HTMLElement) {
  const tl = gsap.timeline({ paused: true });
  tl.add(type(a.querySelector<HTMLElement>("[data-f-q]")!, 2.4))
    .fromTo(a.querySelectorAll("[data-f-results] li"), { opacity: 0, x: 28 }, { opacity: 1, x: 0, duration: .6, stagger: .25, ease: "back.out(1.5)" }, "+=.2")
    .fromTo(a.querySelectorAll(".why em"), { scale: .6, opacity: 0 }, { scale: 1, opacity: 1, duration: .3, stagger: .05, ease: "back.out(2)" }, "<.2")
    .to(a.querySelector("[data-f-foot]"), { opacity: 1, duration: .4 });
  return tl;
}

// The three menu shapes, same math as src/ui/lib/menu.js (half = 32).
type Pos = { x: number; y: number; s: number; o: number };
function layout(style: string, n: number): Pos[] {
  const half = 32;
  if (style === "ring") {
    const r = Math.max(half + 66, Math.ceil((n * 76) / (2 * Math.PI)));
    return Array.from({ length: n }, (_, i) => { const a = -Math.PI / 2 + (i / n) * 2 * Math.PI; return { x: Math.cos(a) * r, y: Math.sin(a) * r, s: 1, o: 1 }; });
  }
  if (style === "dial") {
    const STEP = (38 * Math.PI) / 180, r = half + 86;
    return Array.from({ length: n }, (_, i) => {
      const k = ((i + n + n / 2) % n) - n / 2;
      const shown = Math.abs(k) <= 2;
      return { x: Math.sin(k * STEP) * r, y: -Math.cos(k * STEP) * r + 40, s: shown ? 1 - Math.abs(k) * .14 : 0, o: shown ? 1 : 0 };
    });
  }
  const gap = 36, R = 190, top = (-(n - 1) * gap) / 2;
  return Array.from({ length: n }, (_, i) => { const y = top + i * gap; return { x: half + 16 + (R - Math.sqrt(R * R - y * y)) * .5, y, s: 1, o: 1 }; });
}

function menu(a: HTMLElement, reduced: boolean) {
  const box = a.querySelector<HTMLElement>("[data-m-menu]")!;
  const items = [...box.querySelectorAll<HTMLElement>(".mi")];
  const btns = [...a.querySelectorAll<HTMLButtonElement>("[data-m-seg] button")];
  let current = "", manual = false;
  const apply = (style: string, instant = false) => {
    if (style === current) return;
    current = style;
    box.classList.toggle("round", style !== "arc");
    box.classList.toggle("arc", style === "arc");
    btns.forEach((b) => b.setAttribute("aria-checked", String(b.dataset.style === style)));
    const pos = layout(style, items.length);
    items.forEach((el, i) => gsap.to(el, { x: pos[i].x, y: pos[i].y, scale: pos[i].s, opacity: pos[i].o, xPercent: style === "arc" ? 0 : -50, yPercent: -50, duration: instant || reduced ? 0 : .7, ease: "back.out(1.4)", delay: instant ? 0 : i * .025 }));
  };
  apply("dial", true);
  btns.forEach((b) => b.addEventListener("click", () => { manual = true; apply(b.dataset.style!); }));
  const tl = gsap.timeline({ paused: true });
  tl.fromTo(box, { scale: .2, opacity: 0 }, { scale: 1, opacity: 1, duration: 1, ease: "back.out(1.6)" })
    .fromTo(a.querySelector(".m-diff"), { opacity: 0, y: 10 }, { opacity: 1, y: 0, duration: .6 }, "+=.4")
    .to({}, { duration: 2 }); // room to scroll through the three shapes
  tl.eventCallback("onUpdate", () => { if (!manual) { const p = tl.progress(); apply(p < .5 ? "dial" : p < .8 ? "arc" : "ring"); } });
  return tl;
}

export function initChapters(reduced: boolean) {
  const build: Record<string, (a: HTMLElement) => gsap.core.Timeline> = { voice, brook, finder, menu: (a) => menu(a, reduced) };
  for (const a of document.querySelectorAll<HTMLElement>("[data-ch]")) {
    const tl = build[a.dataset.ch!]?.(a);
    if (!tl) continue;
    if (reduced) { tl.progress(1); continue; }
    const mm = gsap.matchMedia();
    mm.add("(min-width: 1024px)", () => {
      const st = ScrollTrigger.create({ trigger: a, start: "top 55%", end: "bottom 85%", scrub: .5, animation: tl });
      return () => st.kill();
    });
    mm.add("(max-width: 1023px)", () => {
      tl.progress(0).pause();
      const st = ScrollTrigger.create({ trigger: a.querySelector(".ch-stage"), start: "top 50%", once: true, onEnter: () => tl.duration(Math.min(tl.duration(), 7)).play() });
      return () => st.kill();
    });
  }
}
