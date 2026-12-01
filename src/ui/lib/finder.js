// Finder: one input, a calm list. Plain words answer on every keystroke from the in-memory file
// list (Rust); a longer description makes one AI call that turns it into filters. Rust does the
// searching and opening; this page draws what it is told.
import { init, t, apply } from "../i18n.js";

const { invoke } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;
const $ = (id) => document.getElementById(id);
const finder = $("finder");
const input = $("q");
const box = $("res");
const COLORS = { pdf: "#ffb0c0", img: "#8fe6cf", doc: "#9bb4ff", xls: "#ffe58a", zip: "#e3b8ff", vid: "#c9b8ff", aud: "#ffd3a8" };
const KIND = {
  pdf: "pdf", jpg: "img", jpeg: "img", png: "img", gif: "img", webp: "img", heic: "img", bmp: "img", svg: "img",
  doc: "doc", docx: "doc", txt: "doc", md: "doc", rtf: "doc", odt: "doc", ppt: "doc", pptx: "doc",
  xls: "xls", xlsx: "xls", csv: "xls", zip: "zip", rar: "zip", "7z": "zip",
  mp4: "vid", mkv: "vid", mov: "vid", avi: "vid", mp3: "aud", wav: "aud", flac: "aud", m4a: "aud",
};
const IDLE_AI_MS = 700;

let rows = [];
let sel = 0;
let lang = "en";
let seq = 0;
let aiTimer = 0;
let plainTimer = 0;
let toastTimer = 0;
// "files", or "clip" for the clipboard history (#85); Tab switches.
let mode = "files";

const wordsOf = (s) => s.trim().split(/\s+/).filter(Boolean).length;
const el = (tag, cls, text) => {
  const e = document.createElement(tag);
  if (cls) e.className = cls;
  if (text !== undefined) e.textContent = text;
  return e;
};

function when(secs) {
  if (!secs) return "";
  const d = new Date(secs * 1000);
  const same = new Date().getFullYear() === d.getFullYear();
  return d.toLocaleDateString(lang, same ? { day: "numeric", month: "short" } : { day: "numeric", month: "short", year: "numeric" });
}

function hint(title, body) {
  box.replaceChildren();
  const h = el("div", "hint");
  h.append(el("b", "", title), document.createTextNode(body));
  box.append(h);
  box.classList.add("has");
  rows = [];
}

function idle() {
  if (mode === "clip") hint(t("clip.hint.title"), t("clip.hint.body"));
  else hint(t("find.hint.title"), t("find.hint.body"));
  $("speed").textContent = "";
}

function ago(secs) {
  const m = Math.max(0, Math.round((Date.now() / 1000 - secs) / 60));
  if (m < 60) return t("clip.min", { n: m });
  if (m < 48 * 60) return t("clip.hours", { n: Math.round(m / 60) });
  return when(secs);
}

function setMode(next) {
  mode = next;
  finder.dataset.mode = mode;
  input.placeholder = t(mode === "clip" ? "clip.placeholder" : "find.placeholder");
  input.setAttribute("aria-label", input.placeholder);
  rows = [];
  if (input.value.trim()) search(false);
  else idle();
}

function drawClips(animate) {
  box.replaceChildren();
  rows.forEach((r, i) => {
    const row = el("div", animate ? "row" : "row still");
    row.setAttribute("role", "option");
    row.setAttribute("aria-selected", String(i === sel));
    const lines = r.text.trim().split(/\n+/);
    const url = /^https?:\/\//i.test(r.text.trim());
    const tile = el("div", "tile", url ? "url" : "txt");
    tile.style.background = url ? COLORS.vid : COLORS.doc;
    const col = el("div", "col");
    const rest = lines.slice(1).join(" ");
    col.append(el("div", "nm", lines[0].slice(0, 160)), el("div", "pa", rest.slice(0, 200)));
    row.append(tile, col, el("div", "dt", ago(r.when)));
    row.addEventListener("click", () => {
      sel = i;
      drawClips(false);
    });
    row.addEventListener("dblclick", () => copyClip());
    box.append(row);
  });
  box.classList.add("has");
  box.querySelector('[aria-selected="true"]')?.scrollIntoView({ block: "nearest" });
}

function copyClip() {
  const r = rows[sel];
  if (!r) return;
  invoke("clip_copy", { id: r.id }).then(
    () => toast(t("clip.copied")),
    () => toast(t("find.fail")),
  );
}

async function searchClips(describe) {
  const text = input.value;
  const mine = ++seq;
  finder.classList.toggle("busy", describe);
  if (describe) $("speed").textContent = t("find.thinking");
  let f;
  try {
    f = await invoke("clip_search", { text, describe });
  } catch (e) {
    finder.classList.remove("busy");
    return toast(String(e));
  }
  if (mine !== seq) return;
  finder.classList.remove("busy");
  if (f.note === "off") return hint(t("clip.off.title"), t("clip.off.body"));
  rows = f.items;
  sel = 0;
  $("speed").textContent = describe ? t("clip.asked_ai") : "";
  if (!rows.length) hint(t("clip.none.title"), t("clip.none.body"));
  else drawClips(true);
  if (f.note === "ai_failed") toast(t("find.ai_failed"));
  else if (f.note === "no_key") toast(t("find.no_key"));
}

function act(action) {
  const r = rows[sel];
  if (!r) return;
  invoke("finder_act", { path: r.path, action }).then(
    () => action === "copy" && toast(t("find.copied")),
    (e) => toast(String(e) || t("find.fail")),
  );
}

function toast(text) {
  box.querySelector(".toast")?.remove();
  box.append(el("div", "toast", text));
  clearTimeout(toastTimer);
  toastTimer = setTimeout(() => box.querySelector(".toast")?.remove(), 2500);
}

function draw(animate) {
  box.replaceChildren();
  rows.forEach((r, i) => {
    const row = el("div", animate ? "row" : "row still");
    row.setAttribute("role", "option");
    row.setAttribute("aria-selected", String(i === sel));
    if (animate) row.style.animationDelay = `${Math.min(i, 8) * 55}ms`;
    const tile = el("div", "tile", r.ext.slice(0, 4));
    tile.style.background = COLORS[KIND[r.ext]] ?? "#cfd6e4";
    const col = el("div", "col");
    const more = el("div", "more");
    const why = r.why.length ? t("find.matched", { list: r.why.join(", ") }) : "";
    more.append(el("span", "why", why));
    for (const [id, key, hot] of [["open", "find.open", "Enter"], ["reveal", "find.reveal", "Ctrl+Enter"], ["copy", "find.copy", "Ctrl+C"]]) {
      const b = el("button", "", t(key));
      b.append(el("kbd", "", hot));
      b.addEventListener("click", (e) => {
        e.stopPropagation();
        sel = i;
        act(id);
      });
      more.append(b);
    }
    const dir = el("div", "pa", r.dir);
    dir.title = r.dir;
    col.append(el("div", "nm", r.name), dir, more);
    row.append(tile, col, el("div", "dt", when(r.modified)));
    row.addEventListener("click", () => {
      sel = i;
      draw(false);
    });
    row.addEventListener("dblclick", () => act("open"));
    box.append(row);
  });
  box.classList.add("has");
  box.querySelector('[aria-selected="true"]')?.scrollIntoView({ block: "nearest" });
}

function speed(f, described) {
  const s = $("speed");
  if (f.scanning && !f.rows.length) s.textContent = t("find.indexing", { n: f.known });
  else if (described && f.ai_ms) s.textContent = t("find.speed_ai", { ms: f.ms, ai: f.ai_ms });
  else s.textContent = t("find.speed", { ms: f.ms });
}

async function search(describe) {
  if (mode === "clip") return searchClips(describe);
  const text = input.value;
  const mine = ++seq;
  if (!text.trim()) return idle();
  finder.classList.toggle("busy", describe);
  if (describe) $("speed").textContent = t("find.thinking");
  let f;
  try {
    f = await invoke("finder_search", { text, describe });
  } catch (e) {
    finder.classList.remove("busy");
    return toast(String(e));
  }
  if (mine !== seq) return; // a newer search is already running
  finder.classList.remove("busy");
  rows = f.rows;
  sel = 0;
  if (!rows.length) {
    hint(t(f.scanning ? "find.scanning" : "find.none.title", { query: text.trim() }), f.scanning ? "" : t("find.none.body"));
  } else draw(true);
  speed(f, describe);
  if (f.note === "ai_failed") toast(t("find.ai_failed"));
  else if (f.note === "no_key") toast(t("find.no_key"));
}

input.addEventListener("input", () => {
  clearTimeout(plainTimer);
  clearTimeout(aiTimer);
  plainTimer = setTimeout(() => search(false), 40);
  // A sentence, not a word: after a short pause the AI turns it into filters.
  if (wordsOf(input.value) >= 3) aiTimer = setTimeout(() => search(true), IDLE_AI_MS);
});

document.addEventListener("keydown", (e) => {
  if (e.key === "Tab") {
    e.preventDefault();
    return setMode(mode === "files" ? "clip" : "files");
  }
  if (e.key === "Escape") {
    e.preventDefault();
    return void invoke("finder_close");
  }
  if (e.key === "ArrowDown" || e.key === "ArrowUp") {
    if (!rows.length) return;
    e.preventDefault();
    sel = (sel + (e.key === "ArrowDown" ? 1 : rows.length - 1)) % rows.length;
    return mode === "clip" ? drawClips(false) : draw(false);
  }
  if (e.key === "Enter") {
    e.preventDefault();
    if (e.ctrlKey) return act("reveal");
    // Enter on a description that has not reached the AI yet asks it now.
    if (wordsOf(input.value) >= 3 && aiTimer) {
      clearTimeout(aiTimer);
      aiTimer = 0;
      return void search(true);
    }
    return mode === "clip" ? copyClip() : act("open");
  }
  if (e.key.toLowerCase() === "c" && e.ctrlKey && !e.shiftKey && input.selectionStart === input.selectionEnd && rows.length) {
    e.preventDefault();
    act("copy");
  }
});

function opened() {
  finder.classList.remove("open");
  mode = "files";
  finder.dataset.mode = mode;
  input.placeholder = t("find.placeholder");
  input.value = "";
  rows = [];
  box.classList.remove("has");
  $("speed").textContent = "";
  requestAnimationFrame(() => {
    finder.classList.add("open");
    setTimeout(() => {
      input.focus();
      idle();
    }, 380);
  });
}

listen("finder://open", opened);
listen("finder://off", () => {
  finder.classList.add("open");
  hint(t("find.off"), "");
});

const s = await invoke("get_settings");
lang = s.ui_lang;
await init(s.ui_lang);
apply();
