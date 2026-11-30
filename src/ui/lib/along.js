// The card beside Kumo. Rust sends along://state (everything) and along://word (the word being
// said); the page also asks for the state when it loads, since events sent earlier are lost.
import { init, t, apply } from "../i18n.js";

const { invoke } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;
const $ = (id) => document.getElementById(id);
const REDUCED = matchMedia("(prefers-reduced-motion: reduce)").matches;

let mode = "";
let current = -1;

function esc(s) {
  return String(s).replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;");
}

function render(s) {
  mode = s?.mode || "";
  $("card").hidden = !mode;
  document.body.classList.toggle("dictating", mode === "dictate");
  $("read").hidden = mode !== "read";
  $("dictate").hidden = mode !== "dictate";
  if (!mode) return;
  $("what").textContent = t(mode === "read" ? "along.reading" : "along.listening");
  if (s.mascot) $("hopper").innerHTML = s.mascot;
  if (mode === "read") {
    $("words").innerHTML = (s.words || []).map((w, i) => `<span class="w" data-i="${i}">${esc(w)}</span>`).join(" ");
    current = -1;
    $("read").scrollTop = 0;
    $("hopper").style.opacity = 0;
    if (s.word != null) mark(s.word);
  } else {
    $("typed").textContent = s.typed || "";
    $("waiting").textContent = s.waiting || "";
    $("hint").hidden = !!(s.typed || s.waiting);
    $("note").hidden = !s.note;
    $("note").textContent = s.note ? t(`along.${s.note}`) : "";
  }
}

/** Kumo hops onto word i; the text scrolls so its line stays in view. */
function mark(i) {
  if (mode !== "read" || i === current) return;
  const el = document.querySelector(`.w[data-i="${i}"]`);
  if (!el) return;
  document.querySelector(".w.now")?.classList.remove("now");
  el.classList.add("now");
  current = i;
  const box = $("read");
  const top = el.offsetTop;
  if (top - box.scrollTop > box.clientHeight - 30 || top < box.scrollTop) {
    box.scrollTo({ top: Math.max(0, top - 30), behavior: REDUCED ? "auto" : "smooth" });
  }
  const h = $("hopper");
  h.style.left = `${el.offsetLeft + el.offsetWidth / 2 - 9}px`;
  h.style.top = `${top - 20}px`; // its feet just above the letters
  h.style.opacity = 1;
  if (!REDUCED) {
    h.classList.remove("jump");
    void h.offsetWidth; // restart the hop
    h.classList.add("jump");
  }
}

const s = await invoke("get_settings").catch(() => ({}));
await init(s?.ui_lang);
apply();
listen("along://state", ({ payload }) => render(payload));
listen("along://word", ({ payload }) => mark(payload));
render(await invoke("along_state").catch(() => null));
