// The Guide overlay (Kumo flies beside each control, in its own window): draws what Rust tells it (guide://choose, guide://picked, guide://show,
// guide://tap, guide://end). Rust coordinates are physical pixels from this window's top-left
// corner; the page divides by devicePixelRatio.
import { init, t, apply } from "../i18n.js";

const { invoke } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;
const $ = (id) => document.getElementById(id);
const REDUCED = matchMedia("(prefers-reduced-motion: reduce)").matches;
const GAP = 14;
const TIP_W = 320;
/** Kumo's flight beside the control: the control lights up as it lands. */
const LAND = 420;

let timers = [];

function clear() {
  timers.forEach(clearTimeout);
  timers = [];
  for (const id of ["ring", "ripple", "tip", "end", "dim", "choose"]) $(id).classList.remove("on", "tap", "closing");
  for (const c of document.querySelectorAll(".choice")) c.classList.remove("picked", "gone");
  $("badge").classList.remove("on", "yours");
  $("bar").classList.remove("run");
}

/** The choice screen: Show me or Do it for me. Rust answers with guide://picked. */
function choose(p) {
  clear();
  frame(null);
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
  const box = ring.getBBox();
  const rip = $("ripple");
  rip.classList.remove("on");
  rip.style.left = `${box.x + box.width / 2}px`;
  rip.style.top = `${box.y + box.height / 2}px`;
  void rip.offsetWidth; // restart the ripple
  rip.classList.add("on");
}

/** Do it for me: a glowing frame around the window Teko is driving (`null` hides it). */
function frame(f) {
  const el = $("frame");
  el.classList.toggle("on", !!f);
  if (!f) return;
  Object.assign(el.style, { left: `${css(f.x)}px`, top: `${css(f.y)}px`, width: `${css(f.w)}px`, height: `${css(f.h)}px` });
}

const css = (v) => v / (window.devicePixelRatio || 1);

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
  // on the side away from the cursor, so the card does not sit under the pointer
  const below = !from || from.y < r.y + r.h / 2 ? fitsBelow || !fitsAbove : !fitsAbove;
  tip.style.top = `${Math.max(GAP, below ? r.y + r.h + GAP : r.y - GAP - h)}px`;
  tip.style.left = `${Math.min(Math.max(GAP, r.x + r.w / 2 - w / 2), innerWidth - w - GAP)}px`;
}

function show(p) {
  clear();
  $("num").textContent = t("guide.step", { n: p.n });
  $("say").textContent = p.say;
  badge(p.by, p.read);
  frame(p.frame);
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
  timers.push(setTimeout(() => ring.classList.add("on"), REDUCED ? 0 : LAND));
}

function finish(p) {
  clear();
  frame(null);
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
