// Hero demo loop: select text, Ctrl+Alt+Space, Kumo flies in, the Dial blooms, Fix, the diff streams in, Tab replaces.
import { gsap } from "gsap";
import { setMood } from "./kumo";

const SPRING = "back.out(1.7)";

export function initHero(reduced: boolean) {
  const root = document.querySelector<HTMLElement>("[data-hero]");
  if (!root) return;
  const $ = <T extends Element = HTMLElement>(s: string) => root.querySelector<T>(s)!;
  const kumoBox = $("[data-h-kumo]"), svg = $<SVGSVGElement>("#hero-kumo"), sel = $("[data-h-sel]");
  const items = [...root.querySelectorAll<HTMLElement>("[data-h-dial] .mi")];
  const diff = $("[data-h-diff]"), words = [...root.querySelectorAll<HTMLElement>("[data-h-words] del, [data-h-words] ins")];
  const tab = $("[data-h-tab]");
  const keys = ["Control", "Alt", " "].map((k) => root.querySelector<HTMLElement>(`.ground [data-key="${k}"]`)!);
  const orig = sel.textContent!, fixed = "Our meeting is moved to Thursday because the client can't come on Monday.";
  const fixItem = items.find((i) => i.dataset.k === "0")!, rewrite = items.find((i) => i.dataset.k === "-1")!;

  // Intro: under 1.2 s, text readable from the first paint (only a short rise).
  if (!reduced) gsap.from(root.querySelectorAll("[data-intro]"), { y: 16, opacity: 0, duration: .7, stagger: .06, ease: "power3.out", clearProps: "all" });

  if (reduced) return; // static final frame: Dial open, diff shown

  // GSAP owns item transforms from here: centre on the point, then the dial offset.
  const home = (el: HTMLElement) => ({ x: +el.dataset.x!, y: +el.dataset.y!, s: +el.dataset.s! });
  gsap.set(items, { translate: "none", scale: 1, xPercent: -50, yPercent: -50 });

  const press = (el: HTMLElement, on: boolean) => { el.classList.toggle("down", on); el.classList.toggle("lit", on); };
  const tl = gsap.timeline({ repeat: -1, repeatDelay: .6, defaults: { ease: "power2.out" }, paused: true });
  tl.call(() => { sel.textContent = orig; setMood(svg, "idle"); fixItem.classList.remove("on"); rewrite.classList.add("on"); keys.forEach((k) => press(k, false)); })
    .set(sel, { backgroundSize: "0% 100%" })
    .set(items, { x: 0, y: 0, scale: 0, opacity: 0 })
    .set(diff, { opacity: 0, scale: .9, y: 16 })
    .set(words, { opacity: 0 })
    .set(kumoBox, { x: 260, y: -150, scale: .55, rotate: 12 })
    // 1. the person selects the sentence
    .to(sel, { backgroundSize: "100% 100%", duration: 1, ease: "power1.inOut" }, .4)
    // 2. Ctrl + Alt + Space
    .call(() => press(keys[0], true), [], "+=.25").call(() => press(keys[1], true), [], "+=.18").call(() => press(keys[2], true), [], "+=.18")
    // 3. Kumo flies to the text and lands with a squash
    .to(kumoBox, { x: 0, y: 0, rotate: 0, scale: 1, duration: .8, ease: "power3.inOut" }, "+=.05")
    .to(kumoBox, { scaleY: .86, scaleX: 1.1, duration: .12, ease: "power1.out" })
    .to(kumoBox, { scaleY: 1, scaleX: 1, duration: .5, ease: "elastic.out(1, .45)" })
    .call(() => { keys.forEach((k) => press(k, false)); setMood(svg, "thinking"); }, [], "<")
    // 4. the Dial blooms from Kumo
    .fromTo(items, { scale: 0, opacity: 0, x: 0, y: 0 },
      { scale: (_i, el) => home(el).s, opacity: 1, x: (_i, el) => home(el).x, y: (_i, el) => home(el).y, duration: .55, ease: SPRING, stagger: .05 }, "<.1")
    // 5. move from Rewrite to Fix
    .call(() => { rewrite.classList.remove("on"); fixItem.classList.add("on"); }, [], "+=.6")
    .to(fixItem, { scale: 1.15, duration: .15, yoyo: true, repeat: 1, ease: "power1.inOut" }, "+=.35")
    // 6. the Dial folds, the diff streams in
    .to(items, { scale: 0, opacity: 0, duration: .3, stagger: .03, ease: "power2.in" }, "+=.15")
    .to(diff, { opacity: 1, scale: 1, y: 0, duration: .55, ease: SPRING }, "<.1")
    .to(words, { opacity: 1, duration: .2, stagger: .09 }, "<.2")
    // 7. Tab replaces the text
    .to(tab, { scale: .92, duration: .12, yoyo: true, repeat: 1 }, "+=.7")
    .call(() => { sel.textContent = fixed; setMood(svg, "happy"); })
    .fromTo(sel, { backgroundColor: "rgb(46 156 130 / .22)" }, { backgroundColor: "rgb(46 156 130 / 0)", backgroundSize: "0% 100%", duration: 1.2 })
    .to(diff, { opacity: 0, y: 10, duration: .4 }, "+=1.6")
    .call(() => setMood(svg, "idle"));

  // Only run while on screen, and only once the person is here (first move, scroll, key or touch) or after 4 s,
  // so the loop does not compete with first load.
  let ready = false, seen = false;
  const go = () => { if (!ready) { ready = true; if (seen) tl.play(); } };
  ["pointermove", "scroll", "keydown", "touchstart"].forEach((ev) => addEventListener(ev, go, { once: true, passive: true }));
  setTimeout(go, 4000);
  new IntersectionObserver(([e]) => { seen = e.isIntersecting; if (!ready) return; seen ? tl.play() : tl.pause(); }, { threshold: .15 }).observe($("[data-world]"));

  // Real keys light the keycaps; the full combo makes Kumo happy and replays the demo from the bloom.
  const held = new Set<string>();
  const sync = () => keys.forEach((k) => press(k, held.has(k.dataset.key!)));
  addEventListener("keydown", (e) => {
    if (!["Control", "Alt", " "].includes(e.key)) return;
    held.add(e.key);
    sync();
    if (held.size === 3 && root.getBoundingClientRect().bottom > 0) { setMood(svg, "happy"); gsap.fromTo(kumoBox, { y: 0 }, { y: -24, duration: .25, yoyo: true, repeat: 1, ease: "power2.out" }); }
  });
  addEventListener("keyup", (e) => { held.delete(e.key); sync(); });
  addEventListener("blur", () => { held.clear(); sync(); });
}
