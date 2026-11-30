// The Guide overlay: draws what Rust tells it (guide://choose, guide://picked, guide://show,
// guide://tap, guide://end). Rust coordinates are physical pixels from this window's top-left
// corner; the page divides by devicePixelRatio.
import { init, t, apply } from "../i18n.js";

const { invoke } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;
const $ = (id) => document.getElementById(id);
const REDUCED = matchMedia("(prefers-reduced-motion: reduce)").matches;
const GAP = 14;
const TIP_W = 320;

let timers = [];
let raf = 0;

function clear() {
  timers.forEach(clearTimeout);
  timers = [];
  cancelAnimationFrame(raf);
  for (const id of ["curve", "glow-path", "comet", "ring", "tip", "end", "dim", "choose"]) $(id).classList.remove("on", "flow", "tap", "closing");
  for (const c of document.querySelectorAll(".choice")) c.classList.remove("picked", "gone");
  $("badge").classList.remove("on", "yours");
  $("bar").classList.remove("run");
}

/** The choice screen: Show me or Do it for me. Rust answers with guide://picked. */
function choose(p) {
  clear();
  $("goal").textContent = p.goal ? `“${p.goal}”` : "";
  $("always").checked = false;
  $("dim").classList.add("on");
  requestAnimationFrame(() => $("choose").classList.add("on"));
}

function picked(p) {
  const card = $(p.mode === "teko" ? "pick-teko" : "pick-click");
  for (const c of document.querySelectorAll(".choice")) c.classList.add(c === card ? "picked" : "gone");
  $("choose").classList.add("closing");
  timers.push(setTimeout(() => {
    $("choose").classList.remove("on");
    $("dim").classList.remove("on");
  }, REDUCED ? 0 : 450));
}

/** Who presses: "teko" (the bar fills until Teko presses), "yours", or nobody named. */
function badge(by, read) {
  const b = $("badge");
  b.classList.toggle("on", !!by);
  b.classList.toggle("yours", by === "yours");
  $("badge-text").textContent = by ? t(by === "teko" ? "guide.badge.teko" : "guide.badge.yours") : "";
  const bar = $("bar");
  bar.classList.remove("run");
  if (by !== "teko") return;
  bar.style.setProperty("--read", `${read || 1600}ms`);
  void bar.offsetWidth; // restart the fill
  bar.classList.add("run");
}

function tap() {
  const ring = $("ring");
  ring.classList.remove("on", "tap");
  void ring.getBoundingClientRect();
  ring.classList.add("tap");
}

const css = (v) => v / (window.devicePixelRatio || 1);

const lerp = (p, q, t) => ({ x: p.x + (q.x - p.x) * t, y: p.y + (q.y - p.y) * t });

/** A soft arc from `a` toward the ring's centre, cut where it meets the ring (with room for the
 *  pulse), so it ends just outside the ring pointing at the control. */
function arc(a, r) {
  const b = { x: r.x + r.w / 2, y: r.y + r.h / 2 };
  const dx = b.x - a.x;
  const dy = b.y - a.y;
  const len = Math.hypot(dx, dy) || 1;
  const bend = Math.min(0.28 * len, 140);
  const q = { x: (a.x + b.x) / 2 - (dy / len) * bend, y: (a.y + b.y) / 2 + (dx / len) * bend };
  const at = (t) => lerp(lerp(a, q, t), lerp(q, b, t), t);
  const hw = r.w * 0.54 + 4; // half the ring at its 1.07 pulse peak, plus a small gap
  const hh = r.h * 0.54 + 4;
  const inside = (p) => Math.abs(p.x - b.x) < hw && Math.abs(p.y - b.y) < hh;
  if (inside(a)) return `M${a.x},${a.y}`;
  let lo = 0;
  let hi = 1;
  for (let t = 0.02; t <= 1; t += 0.02) {
    if (inside(at(t))) { hi = t; break; }
    lo = t;
  }
  for (let i = 0; i < 20; i++) {
    const m = (lo + hi) / 2;
    if (inside(at(m))) hi = m; else lo = m;
  }
  const c = lerp(a, q, lo); // de Casteljau: the first part of the curve, up to `lo`, is itself a quadratic
  const e = at(lo);
  return `M${a.x},${a.y} Q${c.x},${c.y} ${e.x},${e.y}`;
}

function draw(from, ring) {
  const d = arc(from, ring);
  const curve = $("curve");
  const glow = $("glow-path");
  curve.setAttribute("d", d);
  glow.setAttribute("d", d);
  const len = curve.getTotalLength();
  if (REDUCED) {
    curve.style.strokeDasharray = "";
    curve.classList.add("on");
    glow.classList.add("on");
    return;
  }
  curve.style.strokeDasharray = `${len}`;
  curve.style.strokeDashoffset = `${len}`;
  glow.style.strokeDasharray = `${len}`;
  glow.style.strokeDashoffset = `${len}`;
  curve.classList.add("on");
  glow.classList.add("on");
  const comet = $("comet");
  comet.setAttribute("cx", from.x); // place it before it shows, or its first frame is at the old spot
  comet.setAttribute("cy", from.y);
  comet.classList.add("on");
  const DUR = 800;
  let prev = 0;
  let elapsed = 0;
  const step = (now) => {
    // time counts from the first painted frame, and a late frame moves at most two frames' worth
    elapsed += prev ? Math.min(now - prev, 34) : 0;
    prev = now;
    const p = Math.min(1, elapsed / DUR);
    const e = p < 0.5 ? 4 * p * p * p : 1 - Math.pow(-2 * p + 2, 3) / 2;
    curve.style.strokeDashoffset = `${len * (1 - e)}`;
    glow.style.strokeDashoffset = `${len * (1 - e)}`;
    const pt = curve.getPointAtLength(len * e);
    comet.setAttribute("cx", pt.x);
    comet.setAttribute("cy", pt.y);
    if (p < 1) {
      raf = requestAnimationFrame(step);
      return;
    }
    comet.classList.remove("on");
    curve.style.strokeDasharray = "";
    curve.style.strokeDashoffset = "";
    glow.style.strokeDasharray = "";
    glow.style.strokeDashoffset = "";
    curve.classList.add("flow"); // the line keeps flowing toward the control
  };
  raf = requestAnimationFrame(step);
}

function placeTip(r, from) {
  const tip = $("tip");
  const w = Math.min(TIP_W, innerWidth - 2 * GAP);
  tip.style.width = `${w}px`;
  if (!r) {
    tip.style.left = `${(innerWidth - w) / 2}px`;
    tip.style.top = `${Math.round(innerHeight * 0.14)}px`;
    return;
  }
  const h = tip.offsetHeight || 90;
  const fitsBelow = r.y + r.h + GAP + h < innerHeight;
  const fitsAbove = r.y - GAP - h >= GAP;
  // on the side away from the cursor, so the card never covers the line's end
  const below = !from || from.y < r.y + r.h / 2 ? fitsBelow || !fitsAbove : !fitsAbove;
  tip.style.top = `${Math.max(GAP, below ? r.y + r.h + GAP : r.y - GAP - h)}px`;
  tip.style.left = `${Math.min(Math.max(GAP, r.x + r.w / 2 - w / 2), innerWidth - w - GAP)}px`;
}

function show(p) {
  clear();
  $("num").textContent = t("guide.step", { n: p.n });
  $("say").textContent = p.say;
  badge(p.by, p.read);
  const r = p.to && { x: css(p.to.x), y: css(p.to.y), w: css(p.to.w), h: css(p.to.h) };
  const from = p.from ? { x: css(p.from.x), y: css(p.from.y) } : null;
  placeTip(r, from);
  requestAnimationFrame(() => $("tip").classList.add("on"));
  if (!r) return;
  const ring = $("ring");
  const pad = 5;
  ring.setAttribute("x", r.x - pad);
  ring.setAttribute("y", r.y - pad);
  ring.setAttribute("width", r.w + 2 * pad);
  ring.setAttribute("height", r.h + 2 * pad);
  timers.push(setTimeout(() => ring.classList.add("on"), REDUCED ? 0 : 500));
  if (from) draw(from, { x: r.x - pad, y: r.y - pad, w: r.w + 2 * pad, h: r.h + 2 * pad });
}

function finish(p) {
  clear();
  const end = $("end");
  end.classList.toggle("bad", !p.ok);
  $("end-text").textContent = p.text;
  requestAnimationFrame(() => end.classList.add("on"));
}

function replay(msg) {
  if (!msg) return;
  if (msg.event === "guide://show") show(msg.payload);
  else if (msg.event === "guide://end") finish(msg.payload);
  else if (msg.event === "guide://choose") choose(msg.payload);
}

listen("guide://choose", ({ payload }) => choose(payload));
listen("guide://picked", ({ payload }) => picked(payload));
listen("guide://show", ({ payload }) => show(payload));
listen("guide://tap", () => tap());
listen("guide://end", ({ payload }) => finish(payload));
for (const c of document.querySelectorAll(".choice")) {
  c.addEventListener("click", () => invoke("guide_choice", { mode: c.dataset.mode, always: $("always").checked }));
}
$("always").addEventListener("change", (e) => invoke("guide_choice", { mode: "", always: e.target.checked }));

const s = await invoke("get_settings");
await init(s.ui_lang);
apply();
replay(await invoke("guide_state"));
