// The area picker: one transparent page per monitor. Drag to choose, Esc or right click cancels.
// The page only reports its rectangle in CSS pixels; Rust maps it to the screen and takes the
// picture after this window has gone.
import { init, t, apply } from "../i18n.js";

const { invoke } = window.__TAURI__.core;
const $ = (id) => document.getElementById(id);

let start = null; // { x, y } where the drag began, in CSS pixels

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

/** The ink dot rides beside the arrow. */
function moveBrush(e) {
  $("brush").style.transform = `translate(${e.clientX}px, ${e.clientY}px)`;
  $("brush").hidden = false;
}

async function finish(e) {
  const r = rect(e);
  start = null;
  const taken = await invoke("region_done", { x: r.x, y: r.y, w: r.w, h: r.h });
  if (!taken) reset(); // a stray click: let them try again
}

window.addEventListener("pointerdown", (e) => {
  if (e.button !== 0) return;
  start = { x: e.clientX, y: e.clientY };
  $("dim").hidden = true;
  $("sel").hidden = $("size").hidden = false;
  draw({ x: start.x, y: start.y, w: 0, h: 0 });
  document.documentElement.setPointerCapture?.(e.pointerId);
});

window.addEventListener("pointermove", (e) => {
  moveBrush(e);
  if (start) draw(rect(e));
});

window.addEventListener("pointerup", (e) => {
  if (!start || e.button !== 0) return;
  finish(e);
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
  apply();
  document.body.dataset.ready = "1";
}

main();
