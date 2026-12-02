// Do it for me, drawn over the screen while Teko moves the real pointer. Rust sends each glide
// once (guide://move: from, to, the arc's control point, ms); this page runs the same eased curve,
// so the drawing and the pointer move together. Three looks, chosen in Settings (guide_style):
//   comet: a fading tail behind the pointer and a ring on each click (the default)
//   route: the whole path stays drawn, with a numbered stop at each click
//   halo:  quiet, a soft glow and a name tag that ride on the pointer
// The canvas only redraws while something moves; at rest it costs nothing.

const REDUCED = matchMedia("(prefers-reduced-motion: reduce)").matches;
/** Blue to pink: reads on white pages and dark ones alike. */
const A = "#6f8bff";
const B = "#d98bff";
const TAIL = 350;
const STREAK = 90;

export const fx = { style: "comet", glide: null, last: null, trail: [], route: [], stops: [], rings: [], think: null, attn: null, raf: 0 };

let cv;
let cx;
let halo;
let dpr = 1;

/** Physical pixels from Rust to CSS pixels. */
const css = (v) => v / (window.devicePixelRatio || 1);
const pt = (p) => ({ x: css(p.x), y: css(p.y) });

export function ease(k) {
  k = Math.min(1, Math.max(0, k));
  return k < 0.5 ? 4 * k * k * k : 1 - Math.pow(-2 * k + 2, 3) / 2;
}

/** Where a glide is at time `now` (same curve as teko_core::glide). */
export function at(g, now) {
  const k = g.ms ? ease((now - g.t0) / g.ms) : 1;
  const u = 1 - k;
  return {
    x: u * u * g.from.x + 2 * u * k * g.ctrl.x + k * k * g.to.x,
    y: u * u * g.from.y + 2 * u * k * g.ctrl.y + k * k * g.to.y,
  };
}

export function setup(canvas, haloEl) {
  cv = canvas;
  cx = cv.getContext("2d");
  halo = haloEl;
  const size = () => {
    dpr = window.devicePixelRatio || 1;
    cv.width = Math.round(innerWidth * dpr);
    cv.height = Math.round(innerHeight * dpr);
    kick();
  };
  addEventListener("resize", size);
  size();
}

function style(s) {
  if (s && s !== fx.style) {
    fx.style = s;
    fx.route = [];
    fx.stops = [];
  }
  document.body.dataset.style = fx.style;
  if (fx.style !== "halo") halo.classList.remove("on");
  cv.classList.remove("fade");
}

export function think(p) {
  style(p.style);
  fx.think = pt(p.at);
  fx.last = fx.last || fx.think;
  kick();
}

export function move(p) {
  style(p.style);
  fx.think = null;
  fx.attn = null;
  const g = { from: pt(p.from), to: pt(p.to), ctrl: pt(p.ctrl), ms: REDUCED ? 0 : p.ms, t0: performance.now() };
  fx.glide = g;
  if (fx.style === "route") fx.route.push(g.from);
  kick();
}

export function tap(p) {
  style(p.style);
  const a = pt(p.at);
  const t = performance.now();
  fx.last = a;
  fx.rings.push({ ...a, t });
  if (fx.style === "route") {
    fx.route.push(a);
    fx.stops.push({ ...a, n: p.n, t });
  }
  if (fx.style === "halo") {
    halo.classList.remove("tap");
    void halo.offsetWidth; // restart the squeeze
    halo.classList.add("tap");
  }
  kick();
}

/** A button that waits for the person: a pulse on the pointer ("your turn"). */
export function attention(p) {
  fx.think = null;
  fx.attn = p ? pt(p) : null;
  kick();
}

/** The job ended: the drawing fades out, then clears. */
export function fadeOut() {
  fx.think = null;
  fx.attn = null;
  cv.classList.add("fade");
  setTimeout(clearAll, REDUCED ? 0 : 900);
}

export function clearAll() {
  Object.assign(fx, { glide: null, last: null, trail: [], route: [], stops: [], rings: [], think: null, attn: null });
  if (halo) halo.classList.remove("on");
  if (cx) cx.clearRect(0, 0, cv.width, cv.height);
}

function kick() {
  if (!fx.raf && cx) fx.raf = requestAnimationFrame(loop);
}

function loop(now) {
  fx.raf = 0;
  if (draw(now)) kick();
}

/** Draws one frame; true while anything still moves. */
export function draw(now) {
  cx.setTransform(dpr, 0, 0, dpr, 0, 0);
  cx.clearRect(0, 0, innerWidth, innerHeight);
  let busy = false;
  let pos = fx.last;
  if (fx.glide) {
    const g = fx.glide;
    pos = at(g, now);
    if (now - g.t0 >= g.ms) {
      pos = g.to;
      fx.glide = null;
    } else busy = true;
    fx.trail.push({ ...pos, t: now });
    if (fx.style === "route") fx.route.push(pos);
    fx.last = pos;
  }
  fx.trail = fx.trail.filter((p) => now - p.t < TAIL);
  fx.rings = fx.rings.filter((r) => now - r.t < 500);
  if (fx.trail.length > 1 || fx.rings.length) busy = true;
  if (fx.style === "comet") busy = comet(now) || busy;
  else if (fx.style === "route") busy = route(now) || busy;
  else busy = glow(now, pos) || busy;
  if (fx.think) {
    const p = pos || fx.think;
    const a = now / 260;
    cx.strokeStyle = A;
    cx.lineWidth = 2.5;
    cx.lineCap = "round";
    cx.beginPath();
    cx.arc(p.x + 4, p.y + 6, 17, a, a + 1.6);
    cx.stroke();
    busy = busy || !REDUCED;
  }
  if (fx.attn && pos) {
    const k = (now / 900) % 1;
    cx.strokeStyle = `rgba(255, 176, 64, ${1 - k})`;
    cx.lineWidth = 2.5;
    cx.beginPath();
    cx.arc(pos.x + 4, pos.y + 6, 10 + 18 * k, 0, 7);
    cx.stroke();
    busy = !REDUCED || busy;
  }
  return busy;
}

function gradient(x0, y0, x1, y1) {
  const g = cx.createLinearGradient(x0, y0, x1, y1);
  g.addColorStop(0, A);
  g.addColorStop(1, B);
  return g;
}

function rings(now, life, grow, width) {
  for (const r of fx.rings) {
    const k = Math.min(1, Math.max(0, (now - r.t) / life)); // a frame stamped before the tap gives now < t
    if (k >= 1) continue;
    cx.strokeStyle = `rgba(111, 139, 255, ${1 - k})`;
    cx.lineWidth = width * (1 - k) + 0.5;
    cx.beginPath();
    cx.arc(r.x, r.y, 6 + grow * (1 - Math.pow(1 - k, 3)), 0, 7);
    cx.stroke();
  }
}

/** Comet: a tapered tail that fades over 0.35 s, a ring on each click. */
function comet(now) {
  const tr = fx.trail;
  cx.lineCap = "round";
  cx.shadowColor = A;
  cx.shadowBlur = 8;
  for (let i = 1; i < tr.length; i++) {
    const a = 1 - (now - tr[i].t) / TAIL;
    cx.strokeStyle = gradient(tr[i - 1].x, tr[i - 1].y, tr[i].x, tr[i].y);
    cx.globalAlpha = Math.max(0, a);
    cx.lineWidth = 1 + 7 * a;
    cx.beginPath();
    cx.moveTo(tr[i - 1].x, tr[i - 1].y);
    cx.lineTo(tr[i].x, tr[i].y);
    cx.stroke();
  }
  cx.globalAlpha = 1;
  cx.shadowBlur = 0;
  rings(now, 480, 30, 2.5);
  return false;
}

/** Route map: the path stays, with numbered stops; each stop drops in. */
function route(now) {
  let busy = false;
  if (fx.route.length > 1) {
    cx.strokeStyle = gradient(0, 0, innerWidth, innerHeight);
    cx.globalAlpha = 0.8;
    cx.lineWidth = 2.5;
    cx.lineCap = "round";
    cx.lineJoin = "round";
    cx.beginPath();
    fx.route.forEach((p, i) => (i ? cx.lineTo(p.x, p.y) : cx.moveTo(p.x, p.y)));
    cx.stroke();
    cx.globalAlpha = 1;
  }
  for (const s of fx.stops) {
    const k = Math.min(1, Math.max(0, (now - s.t) / 300));
    if (k < 1) busy = true;
    const r = 11 * (1 - Math.pow(1 - k, 3));
    cx.fillStyle = "#171c24";
    cx.strokeStyle = A;
    cx.lineWidth = 2;
    cx.beginPath();
    cx.arc(s.x, s.y, r, 0, 7);
    cx.fill();
    cx.stroke();
    if (k > 0.6) {
      cx.fillStyle = "#ffffff";
      cx.font = "700 11px Figtree, 'Segoe UI', sans-serif";
      cx.textAlign = "center";
      cx.textBaseline = "middle";
      cx.fillText(String(s.n), s.x, s.y + 0.5);
    }
  }
  return busy;
}

/** Halo: a short streak, and the glow + name tag (DOM) sit on the pointer. */
function glow(now, pos) {
  const tr = fx.trail.filter((p) => now - p.t < STREAK);
  if (tr.length > 1) {
    cx.strokeStyle = "rgba(111, 139, 255, 0.35)";
    cx.lineWidth = 5;
    cx.lineCap = "round";
    cx.beginPath();
    tr.forEach((p, i) => (i ? cx.lineTo(p.x, p.y) : cx.moveTo(p.x, p.y)));
    cx.stroke();
  }
  if (pos) {
    halo.classList.add("on");
    halo.style.transform = `translate(${pos.x}px, ${pos.y}px)`;
  }
  return false;
}
