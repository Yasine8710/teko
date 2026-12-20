/** Arrow key -> screen direction. */
const ARROWS = { ArrowRight: [1, 0], ArrowLeft: [-1, 0], ArrowUp: [0, -1], ArrowDown: [0, 1] };

/** The choice nearest `from` on the side `dir` points to, favouring ones straight ahead; null
 *  when none lies that way. */
export function neighbour(items, from, [dx, dy]) {
  const a = items[from];
  let best = null;
  let score = Infinity;
  items.forEach((it, i) => {
    const vx = it.x - a.x;
    const vy = it.y - a.y;
    const ahead = vx * dx + vy * dy;
    const aside = Math.abs(vx * dy - vy * dx);
    if (i === from || ahead <= 4 || aside > ahead * 1.5) return;
    if (ahead + 2 * aside < score) [score, best] = [ahead + 2 * aside, i];
  });
  return best;
}

// The choice menu around Pebble: a ring of round choices (a fan when Pebble sits in a corner)
// or a dial (a wheel of five visible choices that turns). One state machine, two layouts.
// Keys are Orbit's: arrows move (wrapping), Enter picks, 1-9 pick directly, Esc closes.
// Digits follow the physical key (e.code), like Orbit's global hotkeys, so AZERTY works.

import { fits as fitsIn, openRun as openRunAt } from "./fan.js";

const SVG = "http://www.w3.org/2000/svg";
const ICON = {
  fix: "M5 13l4 4L19 7",
  rewrite: "M4 20l4-1 11-11-3-3L5 16zM14 6l3 3",
  translate: "M4 5h9M8 3v2M6 9c1 3 3 5 6 6M12 5c-1 4-3 7-6 9M13 20l4-9 4 9M14.5 17h5",
  explain: "M9 18h6M10 21h4M12 3a6 6 0 00-4 10c1 1 1 2 1 3h6c0-1 0-2 1-3a6 6 0 00-4-10z",
  summarize: "M4 6h16M4 12h11M4 18h7",
  simplify: "M6 9h12M6 15h8",
  examples: "M7 7h4v4H8c0 2 1 3 3 3M15 7h4v4h-3c0 2 1 3 3 3",
  synonyms: "M4 7h4l8 10h4M4 17h4l3-4M16 7h4M18 5l2 2-2 2M18 15l2 2-2 2",
  ask: "M4 5h16v11H9l-5 4z",
  screen: "M4 8V5h3M17 5h3v3M20 16v3h-3M7 19H4v-3M9 12h6",
  download: "M12 4v11M7 11l5 5 5-5M5 19h14",
  screentext: "M4 8V5h3M17 5h3v3M20 16v3h-3M7 19H4v-3M8 10h8M8 14h5",
  screenshot: "M4 8h3l2-3h6l2 3h3v11H4zM12 11a3.5 3.5 0 100 7 3.5 3.5 0 000-7z",
  command: "M12 3a3 3 0 013 3v5a3 3 0 01-6 0V6a3 3 0 013-3zM6 11a6 6 0 0012 0M12 17v4",
  finder: "M10 4a6 6 0 100 12 6 6 0 000-12zM15 15l5 5",
  custom: "M12 3l1.8 5.2L19 10l-5.2 1.8L12 17l-1.8-5.2L5 10l5.2-1.8z",
};
const STEP = (38 * Math.PI) / 180; // dial: angle between neighbours
const AUTO_HIDE_MS = 10_000; // Orbit closes an untouched ring after 10 s
const BLOOM_MS = 360;
const STAGGER_MS = 22;
const LEAD_MS = 140; // Pebble is still landing when the window opens; the choices follow a beat later, like the card
const digit = (code) => /^(Digit|Numpad)[1-9]$/.exec(code)?.[0].slice(-1);

function icon(id) {
  const svg = document.createElementNS(SVG, "svg");
  svg.setAttribute("viewBox", "0 0 24 24");
  svg.setAttribute("aria-hidden", "true");
  const path = document.createElementNS(SVG, "path");
  path.setAttribute("d", ICON[id] ?? ICON.custom);
  svg.append(path);
  return svg;
}

/** Index of the item `k` places from the notch, wrapped into -n/2 .. n/2. */
const dialOffset = (i, sel, n) => ((i - sel + n + n / 2) % n) - n / 2;
/** Slot `k` of the dial; `turn` points the notch away from a screen edge (0: straight up). */
const dialPoint = (k, r, turn = 0, step = STEP) => ({ x: Math.sin(k * step + turn) * r, y: -Math.cos(k * step + turn) * r });
const AIR = 36; // a round choice's half size plus a little air: how far inside the screen it must stay
const GAP_RING = 76; // centre to centre, round choices
const fits = (room, p, m = AIR) => fitsIn(room, p, m);
const openRun = (room, r) => openRunAt(room, r, AIR);

/** Where `n` round choices go around Pebble: the usual ring when the whole circle is on screen;
 *  with Pebble docked in a corner or at an edge, a fan of close rows toward the open side, the
 *  first choices on the inner row. Each place is {x, y, ang}. */
export function ringPlaces(room, n, half) {
  const base = Math.max(half + 66, Math.ceil((n * GAP_RING) / (2 * Math.PI)));
  const run0 = openRun(room, base);
  if (run0 && run0.full) {
    return Array.from({ length: n }, (_, i) => {
      const a = -Math.PI / 2 + (i / n) * 2 * Math.PI;
      return { x: Math.cos(a) * base, y: Math.sin(a) * base, ang: a };
    });
  }
  const out = [];
  for (let r = half + 66; out.length < n && r <= 700; r += 64) {
    const run = openRun(room, r);
    if (!run) continue;
    const fit = Math.floor((run.span * r) / GAP_RING) + 1;
    const k = Math.min(n - out.length, fit);
    const each = k > 1 ? Math.min(run.span / (k - 1), (GAP_RING + 8) / r) : 0;
    const from = run.from + (run.span - each * (k - 1)) / 2; // centred in the open directions
    for (let i = 0; i < k; i++) {
      const a = from + i * each;
      out.push({ x: Math.cos(a) * r, y: Math.sin(a) * r, ang: a });
    }
  }
  while (out.length < n) out.push({ ...out[out.length - 1] }); // a screen too small for any of this
  out.fan = true;
  return out;
}

/** The dial's shape: straight up as usual when its five visible slots fit; with Pebble in a
 *  corner or at an edge, turned toward the open side, with closer slots on a wider wheel when
 *  the open directions are narrow. Returns {r, turn, step}. */
export function dialShape(room, half) {
  const r0 = half + 86;
  const up = [-2, -1, 0, 1, 2].map((k) => dialPoint(k, r0));
  if (up.every((p) => fits(room, p))) return { r: r0, turn: 0, step: STEP };
  for (let r = r0; r <= 360; r += 8) {
    const run = openRun(room, r);
    if (!run) continue;
    const step = Math.min(STEP, run.span / 4);
    if (step * r < 58) continue; // neighbours would touch: try a wider wheel
    return { r, turn: run.from + run.span / 2 + Math.PI / 2, step }; // the notch points at the middle of the open side
  }
  return { r: r0, turn: 0, step: STEP };
}

/** The window room each side of Pebble that `pos` needs (left, right, up, down). */
function needOf(pos, half) {
  const need = [half + 12, half + 12, half + 12, half + 12];
  pos.forEach((p) => {
    need[0] = Math.max(need[0], -p.x + AIR);
    need[1] = Math.max(need[1], p.x + AIR);
    need[2] = Math.max(need[2], -p.y + AIR);
    need[3] = Math.max(need[3], p.y + AIR);
  });
  return need.map(Math.ceil);
}

export function createMenu({ root, invoke, reduced, onPick, onClose, label = "Teko" }) {
  const stage = document.createElement("div");
  stage.className = "menu-stage";
  stage.setAttribute("role", "menu");
  stage.setAttribute("aria-label", label);
  const say = document.createElement("div");
  say.className = "menu-say";
  root.replaceChildren(stage);

  let style = "ring";
  let items = [];
  let selected = 0;
  let live = false;
  let armed = false;
  let half = 32;
  let dialR = 118;
  let turn = 0;
  let dialStep = STEP;
  let sayBelow = true;
  let sayAt = null; // fanned ring or turned dial: the name sits past the choices, toward the open side
  let fanned = false; // the ring is a fan in a corner: the pointer picks the nearest choice
  let need = [0, 0, 0, 0];
  let hideTimer = null;
  let origin = null; // where the pointer first was; hover and direction wait until it really moves

  const motion = () => !reduced();
  const sound = (name) => invoke("sfx", { name }).catch(() => {});

  // The ring keeps its choices inside the screen: with Pebble docked in a corner or at an edge it
  // fans out toward the open side. The selected choice's name sits below Pebble, or above at a
  // bottom edge.
  function layout(room, widths) {
    const n = items.length;
    sayBelow = room.down >= half + 56;
    const sayHalf = Math.max(65, ...widths) / 2 + 8; // half the longest name, with air
    sayAt = null;
    const sayRoom = (need) => {
      if (sayAt) {
        need[0] = Math.max(need[0], -sayAt.x + sayHalf);
        need[1] = Math.max(need[1], sayAt.x + sayHalf);
        need[2] = Math.max(need[2], -sayAt.y + 20);
        need[3] = Math.max(need[3], sayAt.y + 20);
      } else if (sayBelow) need[3] = Math.max(need[3], half + 48);
      else need[2] = Math.max(need[2], half + 48);
      return need.map((v, i) => Math.min(v, [room.left, room.right, room.up, room.down][i]));
    };
    /** Where the name's centre goes past choices that reach `d` along angle `a` (screen angle):
     *  far enough that the longest name (as wide as the widest pill, 28 px tall) clears them,
     *  when that is on screen. */
    const past = (a, d) => {
      const far = d + 23 + Math.abs(Math.cos(a)) * sayHalf + Math.abs(Math.sin(a)) * 14 + 6;
      const p = { x: Math.cos(a) * far, y: Math.sin(a) * far };
      return fits(room, p, 24) ? p : null;
    };
    if (style === "dial") {
      fanned = false;
      ({ r: dialR, turn, step: dialStep } = dialShape(room, half));
      if (turn !== 0) sayAt = past(turn - Math.PI / 2, dialR); // past the notch
      const shown = [-2, -1, 0, 1, 2].map((k) => dialPoint(k, dialR, turn, dialStep));
      return { need: sayRoom(needOf(shown, half)), pos: items.map((_, i) => ({ ...dialPoint(dialOffset(i, 0, n), dialR, turn, dialStep), round: true })) };
    }
    const places = ringPlaces(room, n, half);
    fanned = !!places.fan;
    const pos = places.map((p) => ({ ...p, round: true }));
    if (fanned) {
      const mid = Math.atan2(places.reduce((t, p) => t + Math.sin(p.ang), 0), places.reduce((t, p) => t + Math.cos(p.ang), 0));
      sayAt = past(mid, Math.max(...places.map((p) => Math.hypot(p.x, p.y))));
    }
    return { need: sayRoom(needOf(pos, half)), pos };
  }
  function build(list, labelOf) {
    items = list.map((a, i) => {
      const el = document.createElement("div");
      el.className = "mi";
      el.setAttribute("role", "menuitem");
      const g = document.createElement("div");
      g.className = "g";
      const label = document.createElement("span");
      label.className = "label";
      label.textContent = labelOf(a);
      const key = i < 9 ? String(i + 1) : "";
      const k = document.createElement("span");
      k.className = "k";
      k.textContent = key;
      const badge = document.createElement("span");
      badge.className = "badge";
      badge.textContent = key;
      g.append(icon(a.id), label, k, badge);
      el.append(g);
      el.setAttribute("aria-label", label.textContent);
      el.addEventListener("click", (e) => {
        e.stopPropagation();
        if (live) choose(i);
      });
      return { a, el, label: label.textContent, x: 0, y: 0 };
    });
    stage.replaceChildren(...items.map((it) => it.el), say);
  }

  let lastPoint = null;
  const pointerMoved = () => !!origin && !!lastPoint && Math.hypot(lastPoint.x - origin.x, lastPoint.y - origin.y) > 6;

  function paintSelection() {
    items.forEach((it, i) => {
      it.el.classList.toggle("on", i === selected);
      // The selected choice is what a screen reader announces (the window keeps focus on the page).
      if (i === selected) it.el.setAttribute("aria-current", "true");
      else it.el.removeAttribute("aria-current");
    });
    if (style === "dial") dialApply();
    const it = items[selected];
    if (it && it.round) {
      say.replaceChildren(document.createTextNode(it.label));
      const kbd = document.createElement("kbd");
      kbd.textContent = "Enter";
      say.append(kbd);
      const w = say.offsetWidth;
      const h = say.offsetHeight;
      const cx = sayAt ? sayAt.x : 0;
      const x = Math.min(Math.max(cx - w / 2, -need[0] + 6), need[1] - w - 6);
      const y = sayAt ? Math.min(Math.max(sayAt.y - h / 2, -need[2] + 6), need[3] - h - 6) : sayBelow ? half + 12 : -(half + 12) - h;
      say.style.transform = `translate(${x}px, ${y}px)`;
      say.classList.add("on");
    } else say.classList.remove("on");
  }

  function dialApply() {
    const n = items.length;
    items.forEach((it, i) => {
      const k = dialOffset(i, selected, n);
      const p = dialPoint(k, dialR, turn, dialStep);
      const shown = Math.abs(k) <= 2;
      it.el.style.translate = `${p.x - it.x}px ${p.y - it.y}px`;
      it.el.style.scale = shown ? String(1 - Math.abs(k) * 0.14) : "0";
      it.el.style.pointerEvents = shown ? "auto" : "none";
      it.el.style.zIndex = String(10 - Math.abs(k));
    });
  }

  function select(i) {
    if (!items.length) return;
    const next = (i + items.length) % items.length;
    if (next === selected) return;
    selected = next;
    paintSelection();
    sound("tick");
  }

  function bloom() {
    items.forEach((it, i) => {
      const to = `translate(${it.x}px, ${it.y}px)`;
      if (!motion()) return void it.el.animate([{ opacity: 0 }, { opacity: 1 }], { duration: 120, fill: "both" });
      it.el.animate(
        [{ transform: "translate(0px, 0px) scale(0.2)", opacity: 0 }, { transform: `${to} scale(1)`, opacity: 1 }],
        { duration: BLOOM_MS, delay: LEAD_MS + i * STAGGER_MS, easing: "cubic-bezier(0.34, 1.56, 0.64, 1)", fill: "both" },
      );
    });
    setTimeout(() => (armed = true), motion() ? LEAD_MS + BLOOM_MS + items.length * STAGGER_MS : 140);
  }

  /** Before items fly in or out, make each one's base position its current spot, so the dial's turn offset cannot skew the flight. */
  function settleDial() {
    if (style !== "dial") return;
    items.forEach((it, i) => {
      const p = dialPoint(dialOffset(i, selected, items.length), dialR, turn, dialStep);
      [it.x, it.y] = [p.x, p.y];
      it.el.style.transition = "none";
      it.el.style.translate = "none";
      it.el.style.transform = `translate(${p.x}px, ${p.y}px)`;
    });
  }

  function fold(except, ms) {
    items.forEach((it, i) => {
      if (i === except) return;
      if (!motion()) return void it.el.animate([{ opacity: 1 }, { opacity: 0 }], { duration: 100, fill: "both" });
      it.el.animate(
        [{ transform: `translate(${it.x}px, ${it.y}px) scale(1)`, opacity: 1 }, { transform: "translate(0px, 0px) scale(0.2)", opacity: 0 }],
        { duration: ms, delay: (items.length - i) * 10, easing: "cubic-bezier(0.5, 0, 0.8, 0.3)", fill: "both" },
      );
    });
  }

  const foldMs = (ms) => (motion() ? ms + items.length * 10 + 20 : 110);

  /** Opens around Pebble. `actions` are {id, ...}; `labelOf` names them; Ask is always last. */
  async function open({ style: wanted, actions, labelOf, askLabel }) {
    style = wanted === "dial" ? "dial" : "ring";
    live = false;
    armed = false;
    origin = lastPoint = null;
    selected = 0;
    stage.dataset.style = style;
    build([...actions, { id: "ask", label: askLabel }], (a) => (a.id === "ask" ? askLabel : labelOf(a)));
    const room = (await invoke("bubble_menu_room").catch(() => null)) ?? { left: 400, right: 400, up: 300, down: 300, half: 32 };
    half = room.half ?? 32;
    const widths = items.map((it) => it.el.firstChild.offsetWidth); // measured while still unplaced
    const placed = layout(room, widths);
    need = placed.need;
    const pos = placed.pos;
    items.forEach((it, i) => {
      Object.assign(it, pos[i]);
      it.el.classList.add("round");
      it.el.style.transform = `translate(${it.x}px, ${it.y}px)`;
    });
    const anchor = (await invoke("bubble_menu_place", { need }).catch(() => null)) ?? { x: need[0], y: need[2] };
    stage.style.transform = `translate(${anchor.x}px, ${anchor.y}px)`;
    live = true;
    paintSelection();
    bloom();
    sound("bloom");
    clearTimeout(hideTimer);
    hideTimer = setTimeout(() => close(), AUTO_HIDE_MS);
  }

  function stop() {
    live = false;
    clearTimeout(hideTimer);
  }

  function close() {
    if (!live) return;
    stop();
    settleDial();
    fold(-1, 180);
    say.classList.remove("on");
    setTimeout(() => {
      stage.replaceChildren();
      onClose();
    }, foldMs(180));
  }

  /** The picked item flies into Pebble, the rest fold away, then `onPick` starts the work. */
  function choose(i) {
    const it = items[i];
    if (!live || !it) return;
    stop();
    sound("pick");
    settleDial();
    say.classList.remove("on");
    it.el.classList.remove("on");
    if (motion()) {
      it.el.animate(
        [{ transform: `translate(${it.x}px, ${it.y}px) scale(1.1)`, opacity: 1 }, { transform: "translate(0px, 0px) scale(0.4)", opacity: 0 }],
        { duration: 240, easing: "cubic-bezier(0.5, 0, 0.9, 0.4)", fill: "both" },
      );
      fold(i, 160);
    } else fold(-1, 0);
    setTimeout(() => {
      stage.replaceChildren();
      onPick(it.a.id);
    }, motion() ? 240 : 110);
  }

  /** Returns true when the key belonged to the menu. */
  function key(e) {
    if (!live) return false;
    if (e.ctrlKey || e.altKey || e.metaKey) return false;
    if (e.key === "Escape") {
      if (!e.repeat) close();
      return true;
    }
    const dir = ARROWS[e.key];
    if (dir) {
      // A full ring goes round in order (Orbit's keys); a fan in rows moves the way the arrow points.
      if (!fanned) return select(selected + (dir[0] + dir[1] < 0 ? -1 : 1)), true;
      const to = neighbour(items, selected, dir);
      if (to !== null) select(to);
      return true;
    }
    if (e.key === "Enter") return e.repeat || choose(selected), true;
    const d = digit(e.code);
    if (d) {
      const i = Number(d) - 1;
      if (i < items.length) choose(i);
      return true;
    }
    return false;
  }

  root.addEventListener("pointermove", (e) => {
    if (!live) return;
    lastPoint = { x: e.clientX, y: e.clientY };
    origin ??= lastPoint;
    if (style === "dial" || !armed || !pointerMoved()) return;
    const c = stage.getBoundingClientRect();
    const dx = e.clientX - c.left;
    const dy = e.clientY - c.top;
    if (Math.hypot(dx, dy) < half + 8) return;
    if (fanned) {
      let near = selected;
      let nd = Infinity;
      items.forEach((it, i) => {
        const d = Math.hypot(dx - it.x, dy - it.y);
        if (d < nd) [nd, near] = [d, i];
      });
      return void select(near);
    }
    const a = Math.atan2(dy, dx);
    let best = selected;
    let bd = 9;
    items.forEach((it, i) => {
      const diff = Math.abs(Math.atan2(Math.sin(a - it.ang), Math.cos(a - it.ang)));
      if (diff < bd) [bd, best] = [diff, i];
    });
    select(best);
  });
  root.addEventListener(
    "wheel",
    (e) => {
      // The wheel turns the Dial and steps round the Ring (#254), like the arrow keys.
      if (!live) return;
      e.preventDefault();
      select(selected + (e.deltaY > 0 ? 1 : -1));
    },
    { passive: false },
  );

  return { open, key, close, get active() { return live; } };
}
