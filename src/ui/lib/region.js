// The area picker: one transparent page per monitor. Drag to choose, Esc or right click cancels.
// The page only reports its rectangle in CSS pixels; Rust maps it to the screen and takes the
// picture after this window has gone.
import { init, t, apply } from "../i18n.js";

const { invoke } = window.__TAURI__.core;
const $ = (id) => document.getElementById(id);

let start = null; // { x, y } where the drag began, in CSS pixels
let paint = false; // highlight mode: the pointer paints a trail instead of a box being dragged
let trail = []; // the painted points, in CSS pixels
const PAD = 18; // the area taken around the trail
const MIN_TRAIL = 14; // a trail shorter than this is a click

function rect(e) {
  return {
    x: Math.min(start.x, e.clientX),
    y: Math.min(start.y, e.clientY),
    w: Math.abs(e.clientX - start.x),
    h: Math.abs(e.clientY - start.y),
  };
}

function draw(r) {
  const sel = $("sel");
  sel.style.left = `${r.x}px`;
  sel.style.top = `${r.y}px`;
  sel.style.width = `${r.w}px`;
  sel.style.height = `${r.h}px`;
  // The size in real screen pixels: what the picture will be.
  const size = $("size");
  size.textContent = t("region.size", {
    w: Math.round(r.w * devicePixelRatio),
    h: Math.round(r.h * devicePixelRatio),
  });
  size.style.left = `${r.x}px`;
  size.style.top = `${Math.max(4, r.y - 28)}px`;
}

function reset() {
  start = null;
  $("sel").hidden = $("size").hidden = true;
  $("dim").hidden = false;
}

function cancel() {
  invoke("region_cancel");
}

// ---- highlight mode ----

function inkContext() {
  const c = $("ink");
  const dpr = devicePixelRatio;
  if (c.width !== Math.round(innerWidth * dpr)) {
    c.width = Math.round(innerWidth * dpr);
    c.height = Math.round(innerHeight * dpr);
  }
  const g = c.getContext("2d");
  g.setTransform(dpr, 0, 0, dpr, 0, 0);
  g.lineCap = g.lineJoin = "round";
  return g;
}

function drawTrail() {
  const g = inkContext();
  g.clearRect(0, 0, innerWidth, innerHeight);
  if (trail.length < 2) return;
  const line = (width, style) => {
    g.beginPath();
    g.moveTo(trail[0].x, trail[0].y);
    for (const p of trail.slice(1)) g.lineTo(p.x, p.y);
    g.lineWidth = width;
    g.strokeStyle = style;
    g.stroke();
  };
  line(20, "rgba(159, 212, 255, 0.28)");
  line(10, "rgba(159, 212, 255, 0.6)");
}

/// The box around the painted trail, kept inside the window.
function trailBox(points, pad = PAD, w = innerWidth, h = innerHeight) {
  const xs = points.map((p) => p.x);
  const ys = points.map((p) => p.y);
  const x0 = Math.max(0, Math.min(...xs) - pad);
  const y0 = Math.max(0, Math.min(...ys) - pad);
  const x1 = Math.min(w, Math.max(...xs) + pad);
  const y1 = Math.min(h, Math.max(...ys) + pad);
  return { x: x0, y: y0, w: x1 - x0, h: y1 - y0 };
}

function trailLength() {
  let n = 0;
  for (let i = 1; i < trail.length; i++) n += Math.hypot(trail[i].x - trail[i - 1].x, trail[i].y - trail[i - 1].y);
  return n;
}

function moveBrush(e) {
  $("brush").style.transform = `translate(${e.clientX}px, ${e.clientY}px)`;
  $("brush").hidden = false;
}

async function finishTrail() {
  const long = trailLength() >= MIN_TRAIL;
  const r = long ? trailBox(trail) : null;
  start = null;
  if (r && (await invoke("region_done", { x: r.x, y: r.y, w: r.w, h: r.h }))) return;
  trail = [];
  drawTrail(); // a stray click: let them try again
}

async function finish(e) {
  const r = rect(e);
  start = null;
  const taken = await invoke("region_done", { x: r.x, y: r.y, w: r.w, h: r.h });
  if (!taken) reset(); // a stray click: let them try again
}

window.addEventListener("pointerdown", (e) => {
  if (e.button !== 0) return;
  if (paint) {
    start = { x: e.clientX, y: e.clientY };
    trail = [start];
    document.documentElement.setPointerCapture?.(e.pointerId);
    return;
  }
  start = { x: e.clientX, y: e.clientY };
  $("dim").hidden = true;
  $("sel").hidden = $("size").hidden = false;
  draw({ x: start.x, y: start.y, w: 0, h: 0 });
  document.documentElement.setPointerCapture?.(e.pointerId);
});

window.addEventListener("pointermove", (e) => {
  if (paint) {
    moveBrush(e);
    if (start) {
      trail.push({ x: e.clientX, y: e.clientY });
      drawTrail();
    }
    return;
  }
  if (start) draw(rect(e));
});

window.addEventListener("pointerup", (e) => {
  if (!start || e.button !== 0) return;
  if (paint) finishTrail();
  else finish(e);
});

window.addEventListener("contextmenu", (e) => {
  e.preventDefault();
  cancel();
});

window.addEventListener("keydown", (e) => {
  if (e.key === "Escape") {
    e.preventDefault();
    cancel();
  }
});

async function main() {
  const s = await invoke("get_settings");
  await init(s.ui_lang);
  paint = (await invoke("region_mode")) === true;
  if (paint) {
    document.body.classList.add("paint");
    $("hint").dataset.i18n = "region.hint_paint";
    $("ink").hidden = false;
  }
  apply();
  document.body.dataset.ready = "1";
}

main();
