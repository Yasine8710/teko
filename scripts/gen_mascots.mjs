// Writes data/brand/mascots/<id>.svg (master, idle) and <id>.parts (every eye, face and extra) for
// Sprout, Nova, Mochi and Kumo. Run: node scripts/gen_mascots.mjs. teko-pebble splices the parts the
// same way it splices Pebble's eyes, so the body never changes and plain SVG is all resvg needs.
import { mkdirSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const OUT = join(dirname(fileURLToPath(import.meta.url)), "..", "data", "brand", "mascots");
mkdirSync(OUT, { recursive: true });

const stroke = (d, c, w, o) =>
  `<path d="${d}" fill="none" stroke="${c}" stroke-width="${w}" stroke-linecap="round" stroke-linejoin="round"${o ? ` opacity="${o}"` : ""}/>`;
const star = (x, y, s, f) =>
  `<path d="M${x} ${y - s}L${x + 0.3 * s} ${y - 0.3 * s}L${x + s} ${y}L${x + 0.3 * s} ${y + 0.3 * s}L${x} ${y + s}L${x - 0.3 * s} ${y + 0.3 * s}L${x - s} ${y}L${x - 0.3 * s} ${y - 0.3 * s}Z" fill="${f}"/>`;
const MOODS = ["idle", "listening", "thinking", "happy", "oops", "sleeping"];
const grp = (id, attrs, inner) => `<g id="${id}"${attrs ? " " + attrs : ""}>${inner}</g>`;

/** Faces shared by the two smooth mascots, built around the left eye centre (lx, y). */
function vectorFaces({ lx, y, ink, open, big, half, sw }) {
  const both = (f) => f(lx, y) + f(lx + 24, y);
  const arc = (d) => stroke(d, ink, sw);
  const at = (cx, inner) => `<g transform="translate(${cx - 50} ${y - 46})">${inner}</g>`;
  const heart = `<path d="M50 52 C41 46 43 38 48 39 C50 39.5 50 41 50 41 C50 41 50 39.5 52 39 C57 38 59 46 50 52Z" fill="#e0457b"/>`;
  const starP = `<path d="M50 38 l2.4 5.2 5.6 .6 -4.2 3.8 1.2 5.6 -5 -2.9 -5 2.9 1.2 -5.6 -4.2 -3.8 5.6 -.6z" fill="#fff3b8" stroke="${ink}" stroke-width="1.4"/>`;
  const spiral = `<path d="M50 46 m-1 0 a1.5 1.5 0 1 1 3 0 a3.5 3.5 0 1 1 -7 0 a5.5 5.5 0 1 1 11 0" fill="none" stroke="${ink}" stroke-width="2.2" stroke-linecap="round"/>`;
  const lr = (f) => f(lx) + f(lx + 24);
  return {
    big: both(big),
    half: both(half),
    shut: lr((x) => arc(`M${x - 5} ${y}h10`)),
    happy: lr((x) => arc(`M${x - 5} ${y + 2}q5 -8 10 0`)),
    sad:
      lr((x) => arc(`M${x - 5} ${y - 2}q5 7 10 0`)) +
      arc(`M${lx - 6} ${y - 8}l9 3`) +
      arc(`M${lx + 30} ${y - 8}l-9 3`),
    wink: open(lx, y) + arc(`M${lx + 19} ${y + 2}q5 -8 10 0`),
    heart: lr((x) => at(x, heart)),
    star: lr((x) => at(x, starP)),
    dizzy: lr((x) => at(x, spiral)),
  };
}

// ---------------------------------------------------------------- Sprout
function sprout() {
  const DK = "#27885a", INK = "#123a2f";
  const BODY = "M50 22C74 22 84 44 82 62C80 82 66 90 50 90C34 90 20 82 18 62C16 44 26 22 50 22Z";
  const leaf = (flip, fill) =>
    `<g transform="translate(50 18)${flip ? " scale(-1 1)" : ""} rotate(-10)"><path d="M0 0C9-13 28-13 40-1 28 9 9 8 0 0Z" fill="${DK}" transform="translate(1.2 2.4)"/><path d="M0 0C9-13 28-13 40-1 28 9 9 8 0 0Z" fill="${fill}"/><path d="M3 0C14-3 26-4 35-1" fill="none" stroke="${DK}" stroke-width="1.6" stroke-linecap="round" opacity=".7"/></g>`;
  const body = `<ellipse cx="50" cy="95" rx="27" ry="3.4" fill="#000" opacity=".28"/><rect x="33" y="85" width="13" height="9" rx="4.5" fill="${DK}"/><rect x="54" y="85" width="13" height="9" rx="4.5" fill="${DK}"/>${leaf(true, "#a2e870")}${leaf(false, "#4fc476")}<path d="M50 26V13" stroke="${DK}" stroke-width="3.4" stroke-linecap="round"/><path d="${BODY}" transform="translate(0 4)" fill="${DK}"/><path d="${BODY}" fill="#7ddc94"/><ellipse cx="50" cy="78" rx="21" ry="11" fill="#d8f7c6"/><circle cx="42" cy="36" r="1.6" fill="#4fbf78"/><circle cx="53" cy="33" r="1.6" fill="#4fbf78"/><circle cx="59" cy="39" r="1.6" fill="#4fbf78"/><ellipse cx="29" cy="61" rx="4.6" ry="3" fill="#ff8f8a" opacity=".75"/><ellipse cx="71" cy="61" rx="4.6" ry="3" fill="#ff8f8a" opacity=".75"/>`;
  const eye = (x, y, r) =>
    `<circle cx="${x}" cy="${y}" r="${r}" fill="${INK}"/><circle cx="${r1(x + r * 0.38)}" cy="${r1(y - r * 0.4)}" r="${r1(r * 0.34)}" fill="#fff"/>`;
  const a = (d, w = 3) => stroke(d, INK, w);
  const faces = vectorFaces({
    lx: 38, y: 52, ink: INK, sw: 3,
    open: (x, y) => eye(x, y, 4.2),
    big: (x, y) => eye(x, y, 5.4),
    half: (x, y) => `<path d="M${x - 4.2} ${y}a4.2 4.2 0 0 0 8.4 0Z" fill="${INK}"/>`,
  });
  const mouth = {
    idle: a("M44 62Q50 67 56 62"),
    listening: `<ellipse cx="50" cy="65" rx="2.6" ry="3.2" fill="${INK}"/>`,
    thinking: a("M45 63Q50 61 55 63"),
  };
  const eyes = {
    idle: eye(38, 52, 4.2) + eye(62, 52, 4.2) + mouth.idle,
    listening: eye(38, 52, 5.4) + eye(62, 52, 5.4) + mouth.listening,
    thinking: eye(40, 50, 4.2) + eye(64, 50, 4.2) + a("M56 41Q63 38 70 41", 2.6) + mouth.thinking,
    happy: a("M33 54Q38 47 43 54") + a("M57 54Q62 47 67 54") + `<path d="M42 61Q50 75 58 61Z" fill="${INK}"/><path d="M46 69Q50 66 54 69Q50 72.5 46 69Z" fill="#ff8f8a"/>`,
    oops: a("M33 48L42 52L33 56") + a("M67 48L58 52L67 56") + a("M42 66Q46 62 50 66T58 66"),
    sleeping: a("M33 52Q38 57 43 52") + a("M57 52Q62 57 67 52") + a("M47 63Q50 65 53 63", 2.4),
  };
  const petals = [0, 72, 144, 216, 288]
    .map((d) => `<circle cx="${(50 + 5 * Math.sin((d * Math.PI) / 180)).toFixed(1)}" cy="${(8 - 5 * Math.cos((d * Math.PI) / 180)).toFixed(1)}" r="3.6" fill="#ff9ec7"/>`)
    .join("");
  const extra = {
    happy: petals + `<circle cx="50" cy="8" r="2.6" fill="#ffd84a"/>` + star(13, 34, 5, "#ffe27a") + star(90, 38, 4, "#ffe27a"),
    thinking: `<circle cx="86" cy="36" r="9.5" fill="#fff" opacity=".93"/><circle cx="81" cy="36" r="1.7" fill="${INK}"/><circle cx="86" cy="36" r="1.7" fill="${INK}"/><circle cx="91" cy="36" r="1.7" fill="${INK}"/>`,
    listening: stroke("M13 44Q8 52 13 60", "#7ddc94", 2.6) + stroke("M7 38Q0 52 7 66", "#7ddc94", 2.6, 0.6) + stroke("M87 44Q92 52 87 60", "#7ddc94", 2.6) + stroke("M93 38Q100 52 93 66", "#7ddc94", 2.6, 0.6),
    oops: `<path d="M84 34Q89 42 84 47Q79 42 84 34Z" fill="#8fd3ff"/>`,
    sleeping: stroke("M80 28h10l-10 12h10", "#cfe9ff", 2.4) + stroke("M92 14h6l-6 7h6", "#cfe9ff", 2, 0.7),
  };
  const blink = { idle: faces.shut + mouth.idle, listening: faces.shut + mouth.listening, thinking: faces.shut + mouth.thinking };
  return { id: "sprout", vb: "0 0 100 100", root: "", fill: INK, body, eyes, extra, faces, blink, eye: [50, 52], look: [1, 0] };
}

// ---------------------------------------------------------------- Mochi
function mochi() {
  const W = "#f3efe2", P = "#ff9db1", Y = "#ffd96b", B = "#8fd3ff", R = "#ff7a7a", BG = "#243231";
  const ch = (d, w = 3) =>
    `<path d="${d}" fill="none" stroke="${W}" stroke-width="${w}" stroke-linecap="round" stroke-linejoin="round" opacity=".95"/><path d="${d}" fill="none" stroke="${W}" stroke-width="${r1(w * 0.45)}" stroke-linecap="round" stroke-linejoin="round" opacity=".4" transform="translate(.9 .7)"/><path d="${d}" fill="none" stroke="${BG}" stroke-width="${w * 0.5}" stroke-dasharray=".7 5 .5 8" opacity=".32"/>`;
  const BODY = "M18 66C14 41 31 27 50 26C69 25 87 41 82 66C80 80 67 87 50 86C33 86 19 81 18 66Z";
  const body = `<path d="M26 39Q22 26 21 13Q33 19 45 27" fill="${BG}"/><path d="M74 39Q78 26 79 13Q67 19 55 27" fill="${BG}"/><path d="${BODY}" fill="${BG}"/><path d="${BODY}" fill="${W}" fill-opacity=".09"/>${stroke("M24 75l9-9M29 82l14-14M39 85l12-12", P, 2.2, 0.42)}${ch("M82 72C96 70 99 55 90 50")}${ch("M26 39Q22 26 21 13Q33 19 45 27")}${ch("M74 39Q78 26 79 13Q67 19 55 27")}${stroke("M27 31Q26 24 25 20Q31 22 36 26", P, 2, 0.75)}${stroke("M73 31Q74 24 75 20Q69 22 64 26", P, 2, 0.75)}${ch(BODY)}${ch("M34 85Q33 92 43 91", 2.6)}${ch("M66 85Q67 92 57 91", 2.6)}${ch("M24 58L11 55", 2)}${ch("M24 63L11 65", 2)}${ch("M76 58L89 55", 2)}${ch("M76 63L89 65", 2)}<ellipse cx="29" cy="62" rx="5" ry="3.2" fill="${P}" opacity=".7"/><ellipse cx="71" cy="62" rx="5" ry="3.2" fill="${P}" opacity=".7"/><path d="M48 59h4l-2 2.4z" fill="${P}" stroke="${P}" stroke-width="1.4" stroke-linejoin="round"/>`;
  const dot = (x, y, rx, ry) => `<ellipse cx="${x}" cy="${y}" rx="${rx}" ry="${ry}" fill="${W}"/>`;
  const a = (d, w = 3) => stroke(d, W, w);
  const faces = vectorFaces({
    lx: 38, y: 54, ink: W, sw: 3,
    open: (x, y) => dot(x, y, 3.3, 4.2),
    big: (x, y) => dot(x, y, 4.4, 5.4),
    half: (x, y) => `<path d="M${x - 3.3} ${y}a3.3 4.2 0 0 0 6.6 0Z" fill="${W}"/>`,
  });
  const mouth = {
    idle: a("M44 64Q47 69 50 64Q53 69 56 64", 2.6),
    listening: `<ellipse cx="50" cy="67" rx="2.8" ry="3.4" fill="none" stroke="${W}" stroke-width="2.6"/>`,
    thinking: a("M45 67Q50 65 55 67", 2.6),
  };
  const eyes = {
    idle: dot(38, 54, 3.3, 4.2) + dot(62, 54, 3.3, 4.2) + mouth.idle,
    listening: dot(38, 54, 4.4, 5.4) + dot(62, 54, 4.4, 5.4) + mouth.listening,
    thinking: dot(40, 52, 3.3, 4.2) + dot(64, 52, 3.3, 4.2) + a("M31 45Q37 42 43 45", 2.4) + a("M57 42Q64 38 71 42", 2.4) + mouth.thinking,
    happy: a("M32 57Q38 49 44 57") + a("M56 57Q62 49 68 57") + `<path d="M43 64Q50 78 57 64Z" fill="${P}" fill-opacity=".85" stroke="${W}" stroke-width="2.4" stroke-linejoin="round"/>`,
    oops: a("M32 49L42 54L32 59") + a("M68 49L58 54L68 59") + a("M42 69Q46 65 50 69T58 69", 2.6),
    sleeping: a("M32 54Q38 59 44 54") + a("M56 54Q62 59 68 54") + a("M46 66Q50 68 54 66", 2.4),
  };
  const extra = {
    happy: stroke("M86 24V36M80 30H92", Y, 2.6) + stroke("M13 26V34M9 30H17", Y, 2.2),
    thinking: stroke("M82 30Q82 21 90 21Q98 21 98 27Q98 32 92 34Q90 35 90 39", B, 3) + stroke("M90 45v.1", B, 3.6),
    listening: stroke("M8 42Q3 50 8 58", B, 2.8) + stroke("M92 42Q97 50 92 58", B, 2.8),
    oops: stroke("M9 24V36", R, 3.4) + stroke("M9 43v.1", R, 4) + `<path d="M85 36Q89 43 85 47Q81 43 85 36Z" fill="${B}" opacity=".85"/>`,
    sleeping: stroke("M82 28h9l-9 10h9", Y, 2.6) + stroke("M90 12h6l-6 7h6", Y, 2.2, 0.75),
  };
  const blink = { idle: faces.shut + mouth.idle, listening: faces.shut + mouth.listening, thinking: faces.shut + mouth.thinking };
  return { id: "mochi", vb: "0 0 100 100", root: "", fill: W, body, eyes, extra, faces, blink, eye: [50, 54], look: [1, 0] };
}

// ---------------------------------------------------------------- Nova (pixel art, 21 x 22 cells)
const NP = { o: "#171244", w: "#eceaff", l: "#b3acea", h: "#ffffff", d: "#231b5a", v: "#5a4fc4", b: "#ff9142", n: "#d9672a", y: "#ffd23f", c: "#62f4ff", m: "#37b9c6", e: "#ff6f91", p: "#ff8fc0", s: "#7cc7ff", g: "#8d88bb", r: "#ff5d6c" };
const NW = 21, NH = 22;
function px(map) {
  const rows = {};
  for (const k in map) { const [x, y] = k.split(",").map(Number); (rows[y] = rows[y] || []).push([x, map[k]]); }
  let out = "";
  for (const y of Object.keys(rows).map(Number).sort((p, q) => p - q)) {
    const r = rows[y].sort((p, q) => p[0] - q[0]);
    for (let i = 0; i < r.length;) {
      let j = i;
      while (j + 1 < r.length && r[j + 1][0] === r[j][0] + 1 && r[j + 1][1] === r[i][1]) j++;
      out += `<rect x="${r[i][0]}" y="${y}" width="${j - i + 1}" height="1" fill="${NP[r[i][1]]}"/>`;
      i = j + 1;
    }
  }
  return out;
}
const rc = (x, y, w, h, c) => { const o = {}; for (let j = 0; j < h; j++) for (let i = 0; i < w; i++) o[`${x + i},${y + j}`] = c; return o; };
const dots = (list, c) => { const o = {}; list.forEach(([x, y]) => (o[`${x},${y}`] = c)); return o; };
const merge = (...a) => Object.assign({}, ...a);
const inEl = (x, y, cx, cy, rx, ry) => ((x - cx) / rx) ** 2 + ((y - cy) / ry) ** 2 <= 1;
const mirror = (list) => list.map(([x, y]) => [20 - x, y]);

function nova() {
  const g = {};
  for (let y = 0; y < NH; y++) for (let x = 0; x < NW; x++) if (inEl(x, y, 10, 11, 8.6, 5.6)) g[`${x},${y}`] = (x - 10) * 0.55 + (y - 11) > 3.2 ? "l" : "w";
  Object.assign(g, dots([[7, 6], [6, 7], [5, 8]], "h"));
  for (let y = 0; y < NH; y++) for (let x = 0; x < NW; x++) if (inEl(x, y, 10, 11.4, 6.6, 4)) g[`${x},${y}`] = "d";
  Object.assign(g, dots([[8, 8], [9, 8], [7, 9]], "v"));
  Object.assign(g, rc(6, 17, 9, 3, "b"), rc(4, 17, 2, 2, "b"), rc(15, 17, 2, 2, "b"), rc(6, 20, 3, 2, "n"), rc(12, 20, 3, 2, "n"), dots([[10, 18]], "y"));
  Object.assign(g, dots([[10, 1], [9, 2], [10, 2], [11, 2], [10, 3]], "y"), dots([[10, 4], [10, 5]], "l"));
  const o = {};
  for (let y = 0; y < NH; y++) for (let x = 0; x < NW; x++) if (!g[`${x},${y}`] && [[1, 0], [-1, 0], [0, 1], [0, -1]].some(([p, q]) => g[`${x + p},${y + q}`])) o[`${x},${y}`] = "o";
  const body = px(merge(g, o));

  const L = (x, y, w, h) => rc(x, y, w, h, "c");
  const X = (x, y) => dots([[x - 1, y - 1], [x + 1, y - 1], [x, y], [x - 1, y + 1], [x + 1, y + 1]], "e");
  const smile = dots([[8, 13], [12, 13], [9, 14], [10, 14], [11, 14]], "m");
  const mouth = {
    idle: dots([[9, 14], [10, 14], [11, 14]], "m"),
    listening: dots([[10, 14], [10, 15]], "m"),
    thinking: dots([[9, 14], [10, 14]], "m"),
  };
  const happyEyes = dots([[6, 12], [7, 11], [8, 12], [12, 12], [13, 11], [14, 12]], "c");
  const heart = (cx) => dots([[cx - 1, 10], [cx + 1, 10], [cx - 2, 11], [cx - 1, 11], [cx, 11], [cx + 1, 11], [cx + 2, 11], [cx - 1, 12], [cx, 12], [cx + 1, 12], [cx, 13]], "p");
  const spark = (cx) => dots([[cx, 9], [cx, 10], [cx - 2, 11], [cx - 1, 11], [cx, 11], [cx + 1, 11], [cx + 2, 11], [cx, 12], [cx, 13]], "y");
  const ring = (cx) => dots([[cx - 1, 10], [cx, 10], [cx + 1, 10], [cx - 1, 11], [cx + 1, 11], [cx - 1, 12], [cx, 12], [cx + 1, 12]], "c");
  const eyeMaps = {
    idle: merge(L(6, 10, 2, 3), L(13, 10, 2, 3), mouth.idle),
    listening: merge(L(6, 9, 3, 4), L(12, 9, 3, 4), mouth.listening),
    thinking: merge(L(7, 9, 2, 3), L(14, 9, 2, 3), mouth.thinking),
    happy: merge(happyEyes, smile, dots([[5, 13], [15, 13]], "p")),
    oops: merge(X(7, 11), X(13, 11), dots([[8, 14], [9, 13], [10, 14], [11, 13], [12, 14]], "e")),
    sleeping: merge(L(6, 12, 3, 1), L(12, 12, 3, 1)),
  };
  const shut = merge(L(6, 11, 3, 1), L(12, 11, 3, 1));
  const faceMaps = {
    big: merge(L(6, 9, 3, 4), L(12, 9, 3, 4)),
    half: merge(L(6, 11, 2, 2), L(13, 11, 2, 2)),
    shut,
    happy: merge(happyEyes, smile),
    sad: merge(L(6, 11, 2, 2), L(13, 11, 2, 2), dots([[5, 9], [6, 9], [7, 10]], "c"), dots(mirror([[5, 9], [6, 9], [7, 10]]), "c"), dots([[9, 14], [10, 13], [11, 14]], "m")),
    wink: merge(L(6, 10, 2, 3), dots([[12, 12], [13, 11], [14, 12]], "c")),
    heart: merge(heart(7), heart(13)),
    star: merge(spark(7), spark(13)),
    dizzy: merge(ring(7), ring(13)),
  };
  const Z = dots([[16, 1], [17, 1], [18, 1], [18, 2], [17, 3], [16, 4], [16, 5], [17, 5], [18, 5]], "h");
  const starPx = (c) => dots([[10, 1], [9, 2], [10, 2], [11, 2], [10, 3]], c);
  const extraMaps = {
    happy: merge(dots([[3, 2], [2, 3], [3, 3], [4, 3], [3, 4]], "y"), dots([[18, 8], [19, 13]], "y")),
    thinking: dots([[16, 1], [17, 1], [18, 1], [18, 2], [17, 3], [17, 5]], "h"),
    listening: merge(dots([[1, 9], [0, 10], [0, 11], [1, 12]], "c"), dots(mirror([[1, 9], [0, 10], [0, 11], [1, 12]]), "c")),
    oops: merge(starPx("r"), dots([[18, 5], [17, 6], [18, 6], [19, 6], [17, 7], [18, 7], [19, 7], [18, 8]], "s")),
    sleeping: merge(Z, starPx("g")),
  };
  const map = (o) => Object.fromEntries(Object.entries(o).map(([k, v]) => [k, px(v)]));
  const faces = map(faceMaps);
  const blink = { idle: px(merge(shut, mouth.idle)), listening: px(merge(shut, mouth.listening)), thinking: px(merge(shut, mouth.thinking)) };
  // The viewBox starts at -0.5 so the 21-wide grid is centred in a 22 x 22 square.
  const ex = Object.fromEntries(Object.entries(extraMaps).map(([k, v]) => [k, px(v)]));
  return { id: "nova", vb: "-0.5 0 22 22", root: ' shape-rendering="crispEdges"', fill: "#62f4ff", body, eyes: map(eyeMaps), extra: ex, faces, blink, eye: [((10 + 0.5) / 22) * 100, (11.4 / 22) * 100], look: [0.34, 1] };
}

// ---------------------------------------------------------------- Kumo
// Soft 3D cloud: three puffs (big, medium, small) on a flat base, lit from the top left with a cool
// blue underside. Its moods are weather: drizzle when it thinks, sparkles when happy, a little
// storm on an error, a moon when it sleeps.
function kumo() {
  const INK = "#20264f", SKY = "#8fc0ff", WAVE = "#7fa8ff", SPARK = "#ffc94a";
  const SHAPES = `<circle cx="31" cy="59" r="17"/><circle cx="53" cy="44" r="23"/><circle cx="74" cy="57" r="16"/><rect x="14" y="57" width="76" height="27" rx="13.5"/>`;
  const defs = `<defs><radialGradient id="kumo-body" gradientUnits="userSpaceOnUse" cx="44" cy="40" r="52"><stop offset="0" stop-color="#ffffff"/><stop offset=".55" stop-color="#f3f6ff"/><stop offset="1" stop-color="#c9d4ff"/></radialGradient><filter id="kumo-soft" x="-20%" y="-20%" width="140%" height="140%"><feGaussianBlur stdDeviation="4"/></filter><filter id="kumo-shadow" x="-30%" y="-60%" width="160%" height="220%"><feGaussianBlur stdDeviation="2.6"/></filter><clipPath id="kumo-clip">${SHAPES}</clipPath></defs>`;
  const light = `<ellipse cx="52" cy="92" rx="44" ry="14" fill="#9fb2ff" opacity=".75" filter="url(#kumo-soft)"/><ellipse cx="80" cy="66" rx="9" ry="14" fill="#a9c8ff" opacity=".45" filter="url(#kumo-soft)"/><ellipse cx="45" cy="29" rx="15" ry="7" fill="#fff" opacity=".95" filter="url(#kumo-soft)"/><ellipse cx="25" cy="50" rx="6" ry="3.5" fill="#fff" opacity=".8" filter="url(#kumo-soft)"/>`;
  const blush = `<ellipse cx="32.5" cy="68" rx="5" ry="3" fill="#ff9ec0" opacity=".55"/><ellipse cx="72.5" cy="68" rx="5" ry="3" fill="#ff9ec0" opacity=".55"/>`;
  const body = `${defs}<ellipse cx="52" cy="92" rx="32" ry="4.2" fill="#2a3170" opacity=".22" filter="url(#kumo-shadow)"/><g fill="url(#kumo-body)">${SHAPES}</g><g clip-path="url(#kumo-clip)">${light}</g>${blush}`;
  // Glossy eye: ink oval, a big highlight up right and a small one down left.
  const eye = (x, y, rx, ry) =>
    `<ellipse cx="${x}" cy="${y}" rx="${rx}" ry="${ry}" fill="${INK}"/><circle cx="${r1(x + rx * 0.35)}" cy="${r1(y - ry * 0.4)}" r="${r1(rx * 0.42)}" fill="#fff"/><circle cx="${r1(x - rx * 0.38)}" cy="${r1(y + ry * 0.38)}" r="${r1(rx * 0.2)}" fill="#fff" opacity=".9"/>`;
  const a = (d, w = 3) => stroke(d, INK, w);
  const faces = vectorFaces({
    lx: 40.5, y: 61, ink: INK, sw: 3,
    open: (x, y) => eye(x, y, 4.4, 5.8),
    big: (x, y) => eye(x, y, 5.4, 7),
    half: (x, y) => `<path d="M${x - 4.4} ${y}a4.4 4.4 0 0 0 8.8 0Z" fill="${INK}"/>`,
  });
  const mouth = {
    idle: a("M49.5 68Q52.5 71 55.5 68", 2.6),
    listening: `<ellipse cx="52.5" cy="70" rx="2.2" ry="2.8" fill="${INK}"/>`,
    thinking: a("M51.5 70h5", 2.4),
  };
  const eyes = {
    idle: eye(40.5, 61, 4.4, 5.8) + eye(64.5, 61, 4.4, 5.8) + mouth.idle,
    listening: eye(40.5, 60, 5.4, 7) + eye(64.5, 60, 5.4, 7) + mouth.listening,
    thinking: eye(42.5, 58, 4.4, 5.8) + eye(66.5, 58, 4.4, 5.8) + a("M61.5 48Q67.5 45 72.5 49", 2.4) + mouth.thinking,
    happy: a("M35.5 63Q40.5 55 45.5 63") + a("M59.5 63Q64.5 55 69.5 63") + `<path d="M48 67Q52.5 76 57 67Z" fill="${INK}"/><path d="M49.9 71Q52.5 69.4 55.1 71Q52.5 74 49.9 71Z" fill="#ff7fa3"/>`,
    oops: a("M35.5 57L44.5 61L35.5 65") + a("M69.5 57L60.5 61L69.5 65") + a("M47.5 71q2.5 -3 5 0t5 0", 2.4),
    sleeping: a("M35.5 61Q40.5 65 45.5 61") + a("M59.5 61Q64.5 65 69.5 61") + a("M50.5 70q2 1.4 4 0", 2.2),
  };
  const drop = (x, y, o = 1) => `<path d="M${x} ${y - 4}Q${x + 3.4} ${y + 1} ${x} ${y + 3}Q${x - 3.4} ${y + 1} ${x} ${y - 4}Z" fill="${SKY}"${o < 1 ? ` opacity="${o}"` : ""}/>`;
  const extra = {
    listening: stroke("M8 54Q4 62 8 70", WAVE, 2.6) + stroke("M3 49Q-3 62 3 75", WAVE, 2.4, 0.5) + stroke("M96 54Q100 62 96 70", WAVE, 2.6),
    thinking: drop(36, 91) + drop(52.5, 95, 0.85) + drop(69, 91, 0.7),
    happy: star(86, 16.4, 6.4, SPARK) + `<g opacity=".8">${star(12, 26.5, 4.5, SPARK)}</g>`,
    oops: `<path d="M80 82L73 92H79L75 100L86 89H80L84 82Z" fill="#ffd25e" stroke="${INK}" stroke-width="1.3" stroke-linejoin="round"/>` + drop(18, 40),
    sleeping: `<path d="M88 6A9 9 0 1 0 95 20A7 7 0 1 1 88 6Z" fill="#fff1b0"/>` + stroke("M70 12h6l-6 7h6", WAVE, 2.2) + stroke("M62 22h4l-4 5h4", WAVE, 1.8, 0.7),
  };
  const blink = { idle: faces.shut + mouth.idle, listening: faces.shut + mouth.listening, thinking: faces.shut + mouth.thinking };
  return { id: "kumo", vb: "0 0 100 100", root: "", fill: INK, body, eyes, extra, faces, blink, eye: [52.5, 61], look: [1, 0] };
}

// ---------------------------------------------------------------- write
// Master layout mirrors data/brand/pebble.svg so teko-pebble can splice it the same way.
const r1 = (n) => Math.round(n * 10) / 10;
for (const m of [sprout(), nova(), mochi(), kumo()]) {
  const svg = `<svg xmlns="http://www.w3.org/2000/svg" viewBox="${m.vb}" width="100" height="100"${m.root}>\n  <g id="body">${m.body}</g>\n  <g id="eyes" fill="${m.fill}">\n    ${m.eyes.idle}\n  </g>\n</svg>\n`;
  writeFileSync(join(OUT, `${m.id}.svg`), svg);
  const lines = [`fill\t${m.fill}`, `eye\t${r1(m.eye[0])} ${r1(m.eye[1])}`, `look\t${m.look[0]} ${m.look[1]}`];
  for (const mood of MOODS) lines.push(`eyes.${mood}\t${m.eyes[mood]}`);
  for (const mood of MOODS) if (m.extra[mood]) lines.push(`extra.${mood}\t${grp("extra", "", m.extra[mood])}`);
  for (const [k, v] of Object.entries(m.faces)) lines.push(`face.${k}\t${v}`);
  for (const [k, v] of Object.entries(m.blink)) lines.push(`blink.${k}\t${v}`);
  writeFileSync(join(OUT, `${m.id}.parts`), lines.join("\n") + "\n");
  console.log(m.id, svg.length, "bytes");
}
