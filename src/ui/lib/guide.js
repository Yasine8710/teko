// The Guide overlay (Kumo flies beside each control, in its own window): draws what Rust tells it (guide://choose, guide://picked, guide://show,
// guide://end). Do it for me adds guide://think, guide://move, guide://tap, guide://scroll and the
// "press it?" card (guide://confirm, guide://confirmed); the pointer drawing lives in drive.js.
// Rust coordinates are physical pixels from this window's top-left corner; the page divides by
// devicePixelRatio.
import { init, t, apply } from "../i18n.js";
import * as drive from "./drive.js";
import { typeOut } from "./typeout.js";

const { invoke } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;
const $ = (id) => document.getElementById(id);
const REDUCED = matchMedia("(prefers-reduced-motion: reduce)").matches;
const GAP = 14;
const TIP_W = 320;
/** Kumo's flight beside the control: the control lights up as it lands. */
const LAND = 420;

let timers = [];
/** Stops the step text that is still writing itself in. */
let stopType = () => {};

function clear() {
  stopType();
  timers.forEach(clearTimeout);
  timers = [];
  for (const id of ["ring", "tip", "end", "dim", "choose", "looking"]) $(id).classList.remove("on", "tap", "closing", "done");
  for (const c of document.querySelectorAll(".choice")) c.classList.remove("picked", "gone");
  $("badge").classList.remove("on", "yours");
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

/** A step in Do it for me that stays the person's (a bank or sign-in window): "Your turn". */
function badge(by) {
  const b = $("badge");
  b.classList.toggle("on", by === "yours");
  b.classList.toggle("yours", by === "yours");
  $("badge-text").textContent = by === "yours" ? t("guide.badge.yours") : "";
}

/** Teko clicks: the lit control squeezes, drive.js draws its ring. */
function tap(p) {
  const ring = $("ring");
  if (ring.classList.contains("on")) {
    ring.classList.remove("on", "tap");
    void ring.getBoundingClientRect();
    ring.classList.add("tap");
  }
  drive.tap(p);
  $("tip").classList.add("done");
}

/** Do it for me: Teko reads the window for the next step. The done step's caption goes away, so a
 * caption is only on screen while its step runs; "Looking at the window…" sits by the pointer. */
function think(p) {
  clear();
  const c = $("looking");
  const at = { x: css(p.at.x), y: css(p.at.y) };
  c.classList.add("on");
  const w = c.offsetWidth || 180;
  c.style.left = `${Math.min(Math.max(GAP, at.x + 24), innerWidth - w - GAP)}px`;
  c.style.top = `${Math.min(Math.max(GAP, at.y + 10), innerHeight - 40)}px`;
  drive.think(p);
}

/** The "press it?" card beside a button that sends, submits, pays or deletes. */
function confirm(p) {
  const card = $("confirm");
  $("confirm-q").textContent = t("guide.confirm.q", { name: p.name });
  const r = { x: css(p.to.x), y: css(p.to.y), w: css(p.to.w), h: css(p.to.h) };
  card.classList.add("on");
  const w = card.offsetWidth || 300;
  const h = card.offsetHeight || 130;
  const right = r.x + r.w + GAP + w <= innerWidth - GAP;
  card.style.left = `${right ? r.x + r.w + GAP : Math.max(GAP, r.x - GAP - w)}px`;
  card.style.top = `${Math.min(Math.max(GAP, r.y + r.h / 2 - h / 2), innerHeight - h - GAP)}px`;
  drive.attention({ x: p.to.x + p.to.w / 2, y: p.to.y + p.to.h / 2 });
}

function confirmed() {
  $("confirm").classList.remove("on");
  drive.attention(null);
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

/** Ask, a job with parts (#230): "2 of 3 · Open Spotify" and a dot per part on the frame label;
 * a job without a plan keeps the usual label. */
function plan(p) {
  const dots = $("dots");
  const text = $("frame-text");
  const parts = p && Array.isArray(p.parts) ? p.parts : [];
  if (parts.length < 2) {
    dots.hidden = true;
    text.textContent = t("guide.driving");
    return;
  }
  const now = Math.min(Math.max(Number(p.part) || 1, 1), parts.length);
  dots.replaceChildren(...parts.map((_, i) => {
    const d = document.createElement("i");
    d.className = i + 1 < now ? "done" : i + 1 === now ? "now" : "";
    return d;
  }));
  dots.hidden = false;
  text.textContent = t("guide.plan.now", { n: now, total: parts.length, part: parts[now - 1] });
}

function show(p) {
  clear();
  plan(p.plan);
  $("num").textContent = t("guide.step", { n: p.n });
  // the step text writes itself in (setting guide_text), finishing in type_ms like Rust expects
  stopType = typeOut($("say"), p.say, p.text, p.type_ms);
  badge(p.by);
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
  // Do it for me: Kumo stays put, so the control lights at once and the pointer glides to it.
  if (p.drive) ring.classList.add("on");
  else timers.push(setTimeout(() => ring.classList.add("on"), REDUCED ? 0 : LAND));
}

function finish(p) {
  clear();
  frame(null);
  confirmed();
  drive.fadeOut();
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
listen("guide://tap", ({ payload }) => tap(payload));
listen("guide://think", ({ payload }) => think(payload));
listen("guide://move", ({ payload }) => drive.move(payload));
listen("guide://confirm", ({ payload }) => confirm(payload));
listen("guide://confirmed", () => confirmed());
$("confirm-yes").addEventListener("click", () => invoke("guide_confirm", { yes: true }));
$("confirm-no").addEventListener("click", () => invoke("guide_confirm", { yes: false }));
listen("guide://end", ({ payload }) => finish(payload));
for (const c of document.querySelectorAll(".choice")) {
  c.addEventListener("click", () => invoke("guide_choice", { mode: c.dataset.mode, always: $("always").checked }));
}
$("always").addEventListener("change", (e) => invoke("guide_choice", { mode: "", always: e.target.checked }));

drive.setup($("trail"));
window.__fx = drive.fx; // the UI tests read what is drawn

const s = await invoke("get_settings");
await init(s.ui_lang);
apply();
replay(await invoke("guide_state"));
