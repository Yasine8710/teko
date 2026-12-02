// Kumo drop. Rust shows this see-through page around Kumo when a file is dragged onto it
// (drop://open, or drop_scene on load). The page then gets the drag from Tauri's drag-drop
// events: the ring fans out, the action under the cursor grows, and a drop plays the catch
// (Mist or Inhale) into Kumo before Rust does the file work (drop_run).
import { init, t } from "../i18n.js";
import { openRun } from "./fan.js";
import { BUILT_INS, icon } from "./dropicons.js";

const { invoke } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;
const $ = (id) => document.getElementById(id);
const REDUCED = matchMedia("(prefers-reduced-motion: reduce)").matches;
const wait = (ms) => new Promise((r) => setTimeout(r, ms));
const esc = (s) => String(s).replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" })[c]);

const ACTIONS = BUILT_INS;
const ico = (k) => icon(k, own(k)?.kind);
const KIND = { pdf: "#e0475b", doc: "#3b6fe0", img: "#2e9c82", video: "#7a5af5", audio: "#d0598f", zip: "#b07d12", exe: "#4a64ec", txt: "#6b7690", folder: "#e9a93a", other: "#8792a3" };

/** The person's own action `id` from Settings (Ask AI or Open with), if it is one. */
const own = (id) => S?.own?.find((o) => o.id === id);
/** What the ring calls `id`: the person's name for it, else the built-in name. */
const nameOf = (id) => own(id)?.name || S?.names?.[id] || t(`drop.a.${id}`);

/** Same rules as teko_core::drop::supports and own_supports. */
function supports(a, kind) {
  const o = own(a);
  if (o) return o.kind === "open" || ["pdf", "doc", "img", "txt", "folder"].includes(kind);
  if (a === "zip") return kind !== "zip";
  if (a === "text" || a === "read") return ["img", "txt", "doc"].includes(kind);
  return true;
}

function fileSVG(it) {
  if (it.kind === "folder")
    return `<svg viewBox="0 0 56 48" aria-hidden="true"><path d="M4 10a4 4 0 0 1 4-4h14l5 5h21a4 4 0 0 1 4 4v25a4 4 0 0 1-4 4H8a4 4 0 0 1-4-4z" fill="#d99a2b"/><path d="M4 18h48v22a4 4 0 0 1-4 4H8a4 4 0 0 1-4-4z" fill="#f7c65c"/></svg>`;
  const c = KIND[it.kind] || KIND.other;
  const name = it.name || "";
  const ext = (name.includes(".") ? name.split(".").pop() : "file").toUpperCase().slice(0, 4);
  return `<svg viewBox="0 0 48 56" aria-hidden="true"><path d="M6 2h26l12 12v38a2 2 0 0 1-2 2H6a2 2 0 0 1-2-2V4a2 2 0 0 1 2-2z" fill="#fff" stroke="rgba(27,35,54,.2)"/><path d="M32 2v10a2 2 0 0 0 2 2h10" fill="none" stroke="rgba(27,35,54,.2)"/><path d="M10 12h16 M10 17h22 M10 22h18" stroke="${c}" stroke-width="2" opacity=".35"/><rect x="0" y="32" width="36" height="14" rx="3" fill="${c}"/><text x="18" y="42.4" text-anchor="middle" font-size="9" font-weight="800" font-family="Figtree,sans-serif" fill="#fff">${esc(ext)}</text></svg>`;
}

let S = null; // the scene from Rust
let items = []; // what is being dragged (drop_info)
let petals = [];
let hit = null;
let busy = false;
let lastLook = 0;
let timer = 0;
const K = () => ({ x: S.kumo[0], y: S.kumo[1], s: S.kumo[2] });

const PETAL_AIR = 44; // half a petal at its 1.25 aimed size, plus room to breathe at the screen edge
const PETAL_GAP = 62; // centre to centre along the ring

/** The ring's radius and angles: 120 degrees centred toward the middle of the screen, but only in
 *  directions where a whole petal stays on screen (Kumo docked in a corner or at an edge), a
 *  little wider when the open directions are too narrow to hold them all. */
export function fan(room, n, base, toward) {
  const want = (2 * Math.PI) / 3;
  for (let R = base; R <= base + 240; R += 8) {
    const run = openRun(room, R, PETAL_AIR);
    if (!run) continue;
    const need = n < 2 ? 0 : ((n - 1) * PETAL_GAP) / R;
    if (run.span < need) continue;
    const span = Math.min(run.span, Math.max(need, want));
    if (run.full) return { R, from: toward - span / 2, span };
    // as close to `toward` as the open directions allow
    const lo = run.from + span / 2;
    const hi = run.from + run.span - span / 2;
    const d = (((toward - lo) % (2 * Math.PI)) + 2 * Math.PI) % (2 * Math.PI); // toward, going round from lo
    const mid = d <= hi - lo ? lo + d : d - (hi - lo) < 2 * Math.PI - d ? hi : lo;
    return { R, from: mid - span / 2, span };
  }
  return { R: base, from: toward - want / 2, span: want }; // a screen too small for any of this
}

function layout() {
  const k = K();
  const n = S.ring.length;
  const room = { left: k.x, right: innerWidth - k.x, up: k.y, down: innerHeight - k.y };
  const { R, from, span } = fan(room, n, Math.max(96, k.s * 0.9 + 52), S.toward);
  petals = S.ring.map((id, i) => {
    const a = from + (n < 2 ? span / 2 : (i / (n - 1)) * span);
    return { id, x: Math.cos(a) * R, y: Math.sin(a) * R };
  });
  $("ring").style.left = `${k.x}px`;
  $("ring").style.top = `${k.y}px`;
  $("ring").innerHTML = petals.map((p, i) => `<div class="petal ${p.id}" data-a="${p.id}" style="--x:${p.x.toFixed(1)}px;--y:${p.y.toFixed(1)}px;--i:${i}">${ico(p.id)}</div>`).join("");
  const h = $("halo");
  const d = k.s * 1.5;
  Object.assign(h.style, { left: `${k.x - d / 2}px`, top: `${k.y - d / 2}px`, width: `${d}px`, height: `${d}px` });
}

/** Actions the dragged items can take, as Rust will check them again. */
function usable(a) {
  if (!items.length) return true;
  if (["shred", "tidy", "zip"].includes(a) && items.some((i) => i.refused)) return false;
  return items.every((i) => supports(a, i.kind));
}

function markPetals() {
  for (const el of $("ring").querySelectorAll(".petal")) el.classList.toggle("off", !usable(el.dataset.a));
}

function aim(x, y) {
  const k = K();
  const d = Math.hypot(x - k.x, y - k.y);
  if (d < k.s * 0.62) return "smart";
  let best = 36, h = null;
  for (const p of petals) {
    const q = Math.hypot(x - k.x - p.x, y - k.y - p.y);
    if (q < best && usable(p.id)) { best = q; h = p.id; }
  }
  return h;
}

function move(x, y) {
  const h = aim(x, y);
  if (h !== hit) {
    hit = h;
    for (const el of $("ring").querySelectorAll(".petal")) el.classList.toggle("hot", el.dataset.a === h);
    $("ring").classList.toggle("aiming", !!h);
    $("halo").classList.toggle("aim", h === "smart");
  }
  const tag = $("tag");
  tag.hidden = !h;
  if (h) {
    tag.textContent = h === "smart" ? t("drop.ask") : h === "shred" ? t("drop.shred_tag", { name: nameOf("shred") }) : nameOf(h);
    tag.classList.toggle("red", h === "shred");
    // centred above the cursor (CSS), kept inside the screen
    const w = tag.offsetWidth, th = tag.offsetHeight;
    tag.style.left = `${Math.min(Math.max(x, w / 2 + 8), innerWidth - w / 2 - 8)}px`;
    tag.style.top = `${Math.max(y - 30, th + 8)}px`;
  }
  const now = Date.now();
  if (now - lastLook > 60) { lastLook = now; invoke("drop_look").catch(() => {}); }
}

function openRing() {
  clearTimeout(timer);
  $("ring").classList.add("open");
  $("halo").classList.add("on");
}

function quiet() {
  $("ring").classList.remove("open", "aiming");
  $("halo").classList.remove("on", "aim", "glow");
  $("tag").hidden = true;
  for (const el of $("ring").querySelectorAll(".hot")) el.classList.remove("hot");
  hit = null;
}

function close() {
  clearTimeout(timer);
  quiet();
  closeCard();
  $("toast").hidden = true;
  for (const g of document.querySelectorAll(".ghost,.mote,.wind")) g.remove();
  busy = false;
  items = [];
  invoke("drop_close").catch(() => {});
}

const css = (pos) => ({ x: pos.x / devicePixelRatio, y: pos.y / devicePixelRatio });
const tr = (x, y, s = 1, r = 0, o) => Object.assign({ transform: `translate(${x}px,${y}px) translate(-50%,-50%) scale(${s}) rotate(${r}deg)` }, o == null ? {} : { opacity: o });
const anim = (el, k, o) => el.animate(k, Object.assign({ fill: "forwards" }, o, { duration: REDUCED ? 1 : o.duration })).finished;

function ghost(it, x, y) {
  const g = document.createElement("div");
  g.className = "ghost";
  g.innerHTML = fileSVG(it);
  g.style.transform = `translate(${x}px,${y}px) translate(-50%,-50%)`;
  document.body.appendChild(g);
  return g;
}

/** The file goes into Kumo: Mist (droplets spiral in) or Inhale (wind, stretch, sucked in). */
async function receive(it, x, y) {
  const k = K();
  const g = ghost(it, x, y);
  if (S.catch === "inhale") {
    if (Math.hypot(x - k.x, y - k.y) < k.s) {
      const nx = k.x + Math.cos(S.toward) * k.s * 1.6, ny = k.y + Math.sin(S.toward) * k.s * 1.6;
      await anim(g, [tr(x, y), tr(nx, ny, 1, -8)], { duration: 300, easing: "cubic-bezier(.2,.9,.3,1.2)" });
      x = nx; y = ny;
      await wait(REDUCED ? 0 : 120);
    }
    const mx = k.x, my = k.y + k.s * 0.1, dx = mx - x, dy = my - y, a = Math.atan2(dy, dx) * 180 / Math.PI;
    const st = (f, sx, sy, o = 1) => ({ transform: `translate(${x + dx * f}px,${y + dy * f}px) translate(-50%,-50%) rotate(${a}deg) scale(${sx},${sy}) rotate(${-a}deg)`, opacity: o });
    if (!REDUCED) {
      const len = Math.hypot(dx, dy) || 1;
      for (let i = 0; i < 10; i++) {
        const w = document.createElement("i");
        w.className = "wind";
        document.body.appendChild(w);
        const f = 0.15 + Math.random() * 0.5, off = (Math.random() - 0.5) * 90;
        const px = x + dx * f - (dy / len) * off, py = y + dy * f + (dx / len) * off;
        w.animate([
          { transform: `translate(${px}px,${py}px) rotate(${a}deg) scaleX(.2)`, opacity: 0 },
          { transform: `translate(${(px + mx) / 2}px,${(py + my) / 2}px) rotate(${a}deg) scaleX(1.4)`, opacity: 1, offset: 0.5 },
          { transform: `translate(${mx}px,${my}px) rotate(${a}deg) scaleX(.3)`, opacity: 0 },
        ], { duration: 420, delay: i * 45, easing: "cubic-bezier(.5,0,.9,.5)", fill: "forwards" }).finished.then(() => w.remove());
      }
    }
    await anim(g, [st(0, 1, 1), st(-0.05, 0.88, 1.08), st(0.05, 1.1, 0.95), st(0.45, 1.8, 0.7), st(1, 2.4, 0.06, 0.3)], { duration: 700, easing: "cubic-bezier(.6,0,.9,.4)" });
    g.remove();
  } else {
    $("halo").classList.add("glow");
    g.animate([{ opacity: 1 }, { opacity: 0 }], { duration: REDUCED ? 1 : 240, fill: "forwards" });
    if (!REDUCED) {
      const c = KIND[it.kind] || KIND.other;
      const ps = [];
      for (let i = 0; i < 22; i++) {
        const m = document.createElement("i");
        m.className = "mote";
        m.style.background = i % 3 ? c : "#b9c6ff";
        document.body.appendChild(m);
        const a = Math.random() * 6.283, r = 10 + Math.random() * 26, sx = x + Math.cos(a) * r, sy = y + Math.sin(a) * r;
        const mx = (sx + k.x) / 2 + Math.cos(a + 1.6) * 60, my = (sy + k.y) / 2 + Math.sin(a + 1.6) * 60;
        ps.push(m.animate([
          { transform: `translate(${sx}px,${sy}px)`, opacity: 0 },
          { transform: `translate(${sx}px,${sy}px)`, opacity: 1, offset: 0.1 },
          { transform: `translate(${mx}px,${my}px) scale(.8)`, opacity: 1, offset: 0.6 },
          { transform: `translate(${k.x}px,${k.y}px) scale(.2)`, opacity: 0 },
        ], { duration: 760, delay: i * 16, easing: "cubic-bezier(.4,0,.6,1)", fill: "forwards" }).finished.then(() => m.remove()));
      }
      await Promise.all(ps);
    }
    g.remove();
    setTimeout(() => $("halo").classList.remove("glow"), 300);
  }
  invoke("drop_mood", { mood: "catch" }).catch(() => {});
}

/** Puts the card (or note) on the side of Kumo that faces the middle of the screen. */
function place(el) {
  const k = K();
  const W = innerWidth, H = innerHeight;
  const w = el.offsetWidth, h = el.offsetHeight;
  const right = Math.cos(S.toward) >= 0, down = Math.sin(S.toward) >= 0;
  let x = right ? k.x + k.s * 0.2 : k.x - k.s * 0.2 - w;
  let y = down ? k.y + k.s * 0.6 : k.y - k.s * 0.6 - h;
  x = Math.max(12, Math.min(W - w - 12, x));
  y = Math.max(12, Math.min(H - h - 12, y));
  el.style.left = `${x}px`;
  el.style.top = `${y}px`;
}

function openCard(html) {
  const c = $("card");
  c.innerHTML = html;
  c.hidden = false;
  place(c);
  c.animate([{ transform: "scale(.7) translateY(14px)", opacity: 0 }, { transform: "none", opacity: 1 }], { duration: REDUCED ? 1 : 300, easing: "cubic-bezier(.34,1.56,.64,1)" });
}

function closeCard() {
  const c = $("card");
  c.hidden = true;
  c.innerHTML = "";
  c.onclick = null;
}

let toastId = 0;
/** A note beside Kumo; with `undo`, a countdown Undo button. Resolves true when undone. */
function say(msg, undo = null, secs = 0) {
  const id = ++toastId;
  const el = $("toast");
  el.innerHTML = `<span>${esc(msg)}</span>` + (undo != null ? `<button class="undo" type="button">${esc(t("drop.undo"))}<svg viewBox="0 0 20 20" aria-hidden="true"><circle cx="10" cy="10" r="8" style="animation-duration:${secs}s"/></svg></button>` : "");
  el.hidden = false;
  place(el);
  el.animate([{ opacity: 0, transform: "translateY(8px)" }, { opacity: 1, transform: "none" }], { duration: REDUCED ? 1 : 260, easing: "cubic-bezier(.34,1.56,.64,1)" });
  return new Promise((res) => {
    clearTimeout(timer);
    timer = setTimeout(() => { res(false); if (toastId === id) close(); }, (undo != null ? secs : 3.2) * 1000);
    const u = el.querySelector(".undo");
    if (u) u.onclick = (e) => { e.stopPropagation(); clearTimeout(timer); res(true); };
  });
}

const fileName = (p) => String(p).split(/[\\/]/).filter(Boolean).pop() || p;

async function oops(code) {
  invoke("drop_mood", { mood: "oops" }).catch(() => {});
  await say(t(`drop.err.${code}`) === `drop.err.${code}` ? t("drop.err.failed") : t(`drop.err.${code}`));
}

function holdConfirm(it) {
  return new Promise((res) => {
    openCard(`<div class="ch"><span class="mi">${fileSVG(it)}</span><div><b>${esc(t("drop.hold_q", { name: it.name }))}</b><small>${esc(t("drop.hold_note"))}</small></div></div><div class="cf"><button class="btn hold" type="button"><span>${esc(t("drop.hold"))}</span></button><button class="btn keep" type="button">${esc(t("drop.keep"))}</button></div>`);
    const h = $("card").querySelector(".hold");
    let tm;
    h.addEventListener("pointerdown", () => { h.classList.add("holding"); tm = setTimeout(() => { closeCard(); res(true); }, REDUCED ? 300 : 1200); });
    for (const ev of ["pointerup", "pointerleave", "pointercancel"]) h.addEventListener(ev, () => { h.classList.remove("holding"); clearTimeout(tm); });
    $("card").querySelector(".keep").onclick = () => { closeCard(); res(false); };
  });
}

async function run(action, dest = null) {
  busy = true;
  const paths = items.map((i) => i.path);
  if (action === "shred" && items.some((i) => i.kind === "folder") && !(await holdConfirm(items.find((i) => i.kind === "folder")))) return close();
  let out;
  try {
    out = await invoke("drop_run", { action, paths, dest });
  } catch (e) {
    return oops(String(e));
  }
  invoke("drop_mood", { mood: "happy" }).catch(() => {});
  const one = items.length === 1 ? items[0].name : null;
  if (action === "shred") {
    if (out.undo == null) return say(t("drop.done.gone"));
    const undone = await say(one ? t("drop.done.shred", { name: one }) : t("drop.done.shred_n", { n: out.count }), out.undo, out.secs);
    if (undone) return undo(out.undo);
    return;
  }
  if (action === "tidy") {
    if (!out.count) return say(t("drop.done.there"));
    const undone = await say(t("drop.done.tidy", { folder: fileName(out.out[0]) }), out.undo, out.secs);
    if (undone) return undo(out.undo);
    return;
  }
  if (action === "zip") return say(t("drop.done.zip", { name: out.out[0] }));
  if (action === "copypath") return say(t("drop.done.copypath"));
  const mine = own(action);
  if (mine?.kind === "ai" || action === "chat") return close(); // the small chat beside Kumo takes it from here
  if (mine) return say(t("drop.done.open", { name: mine.name }));
  // text / read: the words in a card
  openCard(`<div class="ch"><span class="mi">${fileSVG(items[0])}</span><div><b>${esc(t(action === "read" ? "drop.read_title" : "drop.text_title"))}</b><small>${esc(items[0].name)}</small></div></div><p class="said">${esc(out.text || "")}</p><div class="cf">${action === "text" ? `<button class="btn primary copy" type="button">${esc(t("drop.copy"))}</button>` : ""}<button class="btn ok" type="button">${esc(t("drop.done_btn"))}</button></div>`);
  const cp = $("card").querySelector(".copy");
  if (cp) cp.onclick = () => invoke("drop_copy", { text: out.text || "" }).then(() => { cp.textContent = t("drop.copied"); }).catch(() => {});
  $("card").querySelector(".ok").onclick = close;
}

async function undo(id) {
  try {
    await invoke("drop_undo", { id });
    invoke("drop_mood", { mood: "happy" }).catch(() => {});
    await say(t("drop.undone"));
  } catch (e) {
    await oops(String(e));
  }
}

/** Ask Kumo: think, then up to three picks with their reasons. */
async function ask() {
  busy = true;
  invoke("drop_mood", { mood: "think" }).catch(() => {});
  const [picks] = await Promise.all([invoke("drop_picks", { path: items[0].path }).catch(() => []), wait(REDUCED ? 0 : 700)]);
  invoke("drop_mood", { mood: "listen" }).catch(() => {});
  const label = (p) => (p.action === "tidy" && p.dest ? t("drop.tidy_to", { folder: fileName(p.dest) }) : nameOf(p.action));
  const row = (p, i) => `<button class="pick${i ? "" : " best"}${p.action === "shred" ? " danger" : ""}" type="button" data-a="${p.action}" data-dest="${esc(p.dest || "")}" style="animation-delay:${REDUCED ? 0 : 80 + i * 70}ms"><span class="ico">${ico(p.action)}</span><span><b>${esc(label(p))}</b><small>${esc(t(`drop.why.${p.why}`))}</small></span></button>`;
  const head = items.length === 1 ? items[0].name : t("drop.n_items", { n: items.length });
  openCard(`<div class="ch"><span class="mi">${fileSVG(items[0])}</span><div><b>${esc(head)}</b></div></div><p class="kl">${esc(t("drop.suggests"))}</p><div class="picks">${picks.map(row).join("")}</div><div class="cf"><button class="btn more" type="button">${esc(t("drop.all"))}</button><button class="btn back" type="button">${esc(t("drop.back"))}</button></div>`);
  $("card").onclick = (e) => {
    const b = e.target.closest("[data-a],.more,.back");
    if (!b) return;
    if (b.classList.contains("back")) return close();
    if (b.classList.contains("more")) {
      b.remove();
      $("card").querySelector(".picks").innerHTML = `<div class="chips">${[...ACTIONS, ...(S.own ?? []).map((o) => o.id)].filter(usable).map((a, i) => `<button class="chip${a === "shred" ? " danger" : ""}" type="button" data-a="${a}" style="animation-delay:${REDUCED ? 0 : i * 25}ms">${ico(a)}${esc(nameOf(a))}</button>`).join("")}</div>`;
      return;
    }
    const a = b.dataset.a;
    if (a === "shred" && !b.classList.contains("arm")) {
      b.classList.add("arm");
      if (!$("card").querySelector(".armnote")) b.insertAdjacentHTML("afterend", `<p class="armnote">${esc(t("drop.arm"))}</p>`);
      return;
    }
    closeCard();
    run(a, b.dataset.dest || null);
  };
}

async function dropOn(h, x, y) {
  busy = true;
  quiet();
  if (!items.length) return close();
  await receive(items[0], x, y);
  if (h === "smart") return ask();
  return run(h);
}

async function open(scene) {
  if (busy) return;
  S = scene;
  layout();
  markPetals();
  openRing();
  if (scene.dropped?.length) {
    // dropped straight on Kumo before this page took the drag
    items = await invoke("drop_info", { paths: scene.dropped }).catch(() => []);
    const k = K();
    return dropOn("smart", k.x - k.s, k.y - k.s);
  }
}

async function onDrag(e) {
  const p = e.payload || {};
  if (busy || !S) return;
  if (p.type === "enter") {
    items = await invoke("drop_info", { paths: p.paths || [] }).catch(() => []);
    markPetals();
    openRing();
    if (p.position) { const c = css(p.position); move(c.x, c.y); }
  } else if (p.type === "over") {
    openRing();
    if (p.position) { const c = css(p.position); move(c.x, c.y); }
  } else if (p.type === "leave") {
    quiet();
    timer = setTimeout(close, 250);
  } else if (p.type === "drop") {
    if (!items.length) items = await invoke("drop_info", { paths: p.paths || [] }).catch(() => []);
    const c = css(p.position || { x: 0, y: 0 });
    const h = aim(c.x, c.y);
    if (!h || !items.length) return close();
    dropOn(h, c.x, c.y);
  }
}

// A click on the empty, see-through part closes the card or the note (the undo window still runs).
document.addEventListener("pointerdown", (e) => {
  if (!e.target.closest(".card,.toast")) close();
});

const s = await invoke("get_settings").catch(() => ({}));
await init(s.ui_lang || "en");
listen("drop://open", (e) => open(e.payload));
window.__TAURI__.webview?.getCurrentWebview?.().onDragDropEvent(onDrag);
const scene = await invoke("drop_scene").catch(() => null);
if (scene) open(scene);
window.__drop = { onDrag, open }; // for the UI tests
