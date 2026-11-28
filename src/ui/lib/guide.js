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

/** A soft arc from `a` to `b`: a quadratic curve bent to one side. */
function arc(a, b) {
  const mx = (a.x + b.x) / 2;
  const my = (a.y + b.y) / 2;
  const dx = b.x - a.x;
  const dy = b.y - a.y;
  const bend = Math.min(0.28 * Math.hypot(dx, dy), 140);
  const len = Math.hypot(dx, dy) || 1;
  return `M${a.x},${a.y} Q${mx - (dy / len) * bend},${my + (dx / len) * bend} ${b.x},${b.y}`;
}

/** The point on the ring's edge nearest the curve's start, so the line ends at the ring. */
function edge(r, from) {
  const cx = r.x + r.w / 2;
  const cy = r.y + r.h / 2;
  const dx = from.x - cx;
  const dy = from.y - cy;
  const k = Math.min(r.w / 2 / Math.abs(dx || 1e-6), r.h / 2 / Math.abs(dy || 1e-6));
  return k >= 1 ? { x: cx, y: cy } : { x: cx + dx * k, y: cy + dy * k };
}

function draw(from, to) {
  const d = arc(from, to);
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
  comet.classList.add("on");
  const t0 = performance.now();
  const DUR = 800;
  const step = (now) => {
    const p = Math.min(1, (now - t0) / DUR);
    const e = 1 - Math.pow(1 - p, 3);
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

function placeTip(r) {
  const tip = $("tip");
  const w = Math.min(TIP_W, innerWidth - 2 * GAP);
  tip.style.width = `${w}px`;
  if (!r) {
    tip.style.left = `${(innerWidth - w) / 2}px`;
    tip.style.top = `${Math.round(innerHeight * 0.14)}px`;
    return;
  }
  const h = tip.offsetHeight || 90;
  const below = r.y + r.h + GAP + h < innerHeight;
  tip.style.top = `${Math.max(GAP, below ? r.y + r.h + GAP : r.y - GAP - h)}px`;
  tip.style.left = `${Math.min(Math.max(GAP, r.x + r.w / 2 - w / 2), innerWidth - w - GAP)}px`;
}

function show(p) {
  clear();
  $("num").textContent = t("guide.step", { n: p.n });
  $("say").textContent = p.say;
  badge(p.by, p.read);
  const r = p.to && { x: css(p.to.x), y: css(p.to.y), w: css(p.to.w), h: css(p.to.h) };
  placeTip(r);
  requestAnimationFrame(() => $("tip").classList.add("on"));
  if (!r) return;
  const ring = $("ring");
  const pad = 5;
  ring.setAttribute("x", r.x - pad);
  ring.setAttribute("y", r.y - pad);
  ring.setAttribute("width", r.w + 2 * pad);
  ring.setAttribute("height", r.h + 2 * pad);
  timers.push(setTimeout(() => ring.classList.add("on"), REDUCED ? 0 : 500));
  const from = p.from ? { x: css(p.from.x), y: css(p.from.y) } : null;
  if (from) draw(from, edge({ x: r.x - pad, y: r.y - pad, w: r.w + 2 * pad, h: r.h + 2 * pad }, from));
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
