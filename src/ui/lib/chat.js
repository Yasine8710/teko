// Chat window (Kumo Sky): Kumo on top of the card, the conversation, a composer for text, photos,
// files and voice notes, and a rail with your chats.
// Every piece of message text is shown with textContent, so nothing a model or a file says can
// inject markup. The only HTML set from outside is the mascot SVG that Teko draws itself.
import { init, t, apply } from "../i18n.js";

const { invoke } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;
const $ = (id) => document.getElementById(id);

const MAX_ATTACHMENTS = 6;
const MAX_IMAGE_BYTES = 5_000_000;
const MAX_TEXT_BYTES = 200_000;
const MAX_PDF_BYTES = 10_000_000;
const MAX_OFFICE_BYTES = 15_000_000;
const IMAGE_TYPES = ["image/png", "image/jpeg", "image/webp", "image/gif"];
const TEXT_EXT = /\.(txt|md|csv|json|log|xml|html?|css|js|ts|py|rs|java|c|cpp|h|cs|go|sh|ps1|ya?ml|toml|ini|sql)$/i;
const OFFICE_EXT = /\.(docx|xlsx|pptx)$/i;
const MARK_START = "\u0002";
const MARK_END = "\u0003";
const REC_BARS = 34;
const WAVE_BARS = 40;
/** Codes from the voice commands that have an `err.<code>` text. */
const VOICE_CODES = ["voice_provider", "no_key", "no_mic", "mic_blocked", "mic_muted", "mic_failed", "no_speech"];

let threadId = null; // null: a new chat that has no thread yet
let threadModel = ""; // the model picked for this chat ("" = default)
let running = null; // { run, el, turn, text } while an answer streams
let runCounter = 0;
let attachments = []; // what is sent: { kind, name, mime, data, dur_ms?, wave? }
const local = new WeakMap(); // attachment -> { size, audio } kept in this window only
let defaultModel = "";
let wipeArmed = null;
let mascot = {}; // mood -> SVG markup
let rec = null; // { t0, levels, timer, busy } while a voice note records or is written down
let small = false; // opened small beside Kumo by a Kumo drop, until Open in Chat

// ---------- small builders ----------

const SVG = {
  play: '<svg viewBox="0 0 24 24"><path d="M7 4l13 8-13 8z"/></svg>',
  pause: '<svg viewBox="0 0 24 24"><path d="M6 4h4v16H6zM14 4h4v16h-4z"/></svg>',
};

function el(tag, cls, text) {
  const e = document.createElement(tag);
  if (cls) e.className = cls;
  if (text !== undefined) e.textContent = text;
  return e;
}

function ext(name) {
  const m = /\.([a-z0-9]{1,5})$/i.exec(name || "");
  return m ? m[1].toLowerCase() : "";
}

function size(n) {
  if (!n) return "";
  if (n < 1024) return `${n} B`;
  if (n < 1_048_576) return `${Math.round(n / 1024)} KB`;
  return `${(n / 1_048_576).toFixed(1)} MB`;
}

function clock(ms) {
  const s = Math.max(0, Math.floor(ms / 1000));
  return `${Math.floor(s / 60)}:${String(s % 60).padStart(2, "0")}`;
}

/** Text with ```fenced``` blocks as <pre>; everything is a text node. */
function renderText(node, text) {
  node.replaceChildren();
  const parts = text.split("```");
  parts.forEach((part, i) => {
    if (i % 2 === 0) {
      let body = part;
      if (i > 0 && body.startsWith("\n")) body = body.slice(1);
      if (i < parts.length - 1 && body.endsWith("\n")) body = body.slice(0, -1);
      if (body) node.append(document.createTextNode(body));
    } else {
      const pre = document.createElement("pre");
      const nl = part.indexOf("\n");
      const code = nl === -1 ? part : part.slice(nl + 1); // drop the language tag line
      pre.textContent = code.endsWith("\n") ? code.slice(0, -1) : code;
      node.append(pre);
    }
  });
}

/** A file card: coloured type badge, name, and size (or the kind of file for old messages). */
function fileCard(a) {
  const card = el("div", "fcard");
  const k = a.kind === "image" ? "img" : a.kind === "pdf" ? "pdf" : ext(a.name) || "txt";
  const badge = el("span", "ext", (k === "img" ? "IMG" : k.toUpperCase()).slice(0, 4));
  badge.dataset.k = k;
  const info = el("div");
  info.append(el("div", "nm", a.name), el("div", "sz", size(local.get(a)?.size) || t(`chat.kind.${a.kind === "voice" ? "text" : a.kind}`)));
  card.append(badge, info);
  return card;
}

function bars(levels, cls = "bars") {
  const b = el("div", cls);
  for (const v of levels) {
    const i = document.createElement("i");
    i.style.height = `${Math.max(8, Math.min(100, v))}%`;
    b.append(i);
  }
  return b;
}

let playing = null;
/** A voice note: play (when the recording is still in this window), level bars, length. */
function voiceCard(a) {
  const v = el("div", "voice");
  const play = el("button", "play");
  play.type = "button";
  play.innerHTML = SVG.play;
  const audio = local.get(a)?.audio;
  play.disabled = !audio;
  play.title = audio ? t("chat.play") : t("chat.voice.gone");
  play.setAttribute("aria-label", play.title);
  const b = bars(a.wave?.length ? a.wave : Array(WAVE_BARS).fill(30));
  const dur = el("span", "dur", clock(a.dur_ms ?? 0));
  play.addEventListener("click", () => togglePlay(audio, play, b, dur, a.dur_ms ?? 0));
  v.append(play, b, dur);
  return v;
}

function togglePlay(audio, btn, b, dur, total) {
  if (playing) {
    const was = playing.btn;
    playing.stop();
    if (was === btn) return;
  }
  const url = URL.createObjectURL(wavBlob(audio));
  const player = new Audio(url);
  const marks = [...b.children];
  const tick = () => {
    const p = player.duration ? player.currentTime / player.duration : 0;
    marks.forEach((m, i) => m.classList.toggle("on", i / marks.length <= p));
    dur.textContent = clock(player.currentTime * 1000);
  };
  const timer = setInterval(tick, 60);
  const stop = () => {
    clearInterval(timer);
    player.pause();
    URL.revokeObjectURL(url);
    marks.forEach((m) => m.classList.remove("on"));
    dur.textContent = clock(total);
    btn.innerHTML = SVG.play;
    playing = null;
  };
  player.addEventListener("ended", stop);
  playing = { btn, stop };
  btn.innerHTML = SVG.pause;
  player.play().catch(stop);
}

function wavBlob(b64) {
  const bin = atob(b64);
  const bytes = new Uint8Array(bin.length);
  for (let i = 0; i < bin.length; i++) bytes[i] = bin.charCodeAt(i);
  return new Blob([bytes], { type: "audio/wav" });
}

function zoom(src) {
  $("lightimg").src = src;
  $("lightbox").hidden = false;
}

/** Everything a message carries: photos as polaroids (or a grid), files as cards, voice notes. */
function attachmentsView(list) {
  const box = el("div", "atts");
  const pics = list.filter((a) => a.kind === "image" && a.data);
  if (pics.length) {
    const wrap = el("div", pics.length <= 2 ? "polaroids" : "thumbs");
    for (const a of pics) {
      const img = document.createElement("img");
      img.src = `data:${a.mime};base64,${a.data}`;
      img.alt = a.name;
      img.addEventListener("click", () => zoom(img.src));
      wrap.append(img);
    }
    box.append(wrap);
  }
  for (const a of list) {
    if (a.kind === "voice") {
      const col = el("div");
      col.style.display = "grid";
      col.style.gap = "4px";
      col.append(voiceCard(a));
      const text = a.data ?? a.text;
      if (text) {
        const d = el("details", "transcript");
        d.append(el("summary", "", t("chat.transcript")), document.createTextNode(text));
        col.append(d);
      }
      box.append(col);
    } else if (!(a.kind === "image" && a.data)) box.append(fileCard(a));
  }
  return box;
}

// ---------- the conversation ----------

let moodTimer = null;
/** Kumo and the line under the title follow what the chat is doing. */
function mood(m, status, resetAfter = 0) {
  clearTimeout(moodTimer);
  const av = $("avatar");
  if (av.dataset.mood !== m || !$("avart").firstChild) {
    av.dataset.mood = m;
    const svg = mascot[m] ?? mascot.idle;
    if (svg) $("avart").innerHTML = svg; // Teko's own drawing
    else {
      const img = document.createElement("img");
      img.alt = "";
      img.src = `pebble/${m === "listening" ? "idle" : m}.svg`;
      $("avart").replaceChildren(img);
    }
  }
  $("sub").textContent = t(status);
  if (resetAfter) moodTimer = setTimeout(() => mood("idle", "chat.sub.idle"), resetAfter);
}

function scrollDown() {
  $("msgs").scrollTop = $("msgs").scrollHeight;
}

/** One message; returns its bubble (or null for a voice or file message with no text). */
function addMessage(role, text, atts = []) {
  const turn = el("div", `turn ${role}`);
  if (atts.length) turn.append(attachmentsView(atts));
  let bubble = null;
  if (text || role === "assistant") {
    bubble = el("div", `msg ${role}`);
    renderText(bubble, text);
    turn.append(bubble);
  }
  $("msgs").append(turn);
  scrollDown();
  return { turn, bubble };
}

function addActions(turn, bubble) {
  const acts = el("div", "acts");
  const copy = el("button", "", t("chat.copy"));
  copy.type = "button";
  copy.addEventListener("click", () => {
    navigator.clipboard.writeText(bubble.textContent).then(
      () => {
        copy.textContent = t("chat.copied");
        setTimeout(() => (copy.textContent = t("chat.copy")), 1400);
      },
      () => {},
    );
  });
  acts.append(copy);
  turn.append(acts);
}

function addNote(text, kind = "") {
  const n = el("div", `note ${kind}`, text);
  $("msgs").append(n);
  scrollDown();
  return n;
}

function welcome() {
  const w = el("div", "welcome");
  w.append(el("h1", "", t("chat.welcome.title")), el("p", "", t("chat.welcome.body")));
  const starts = el("div", "starts");
  for (const key of ["chat.start.1", "chat.start.2", "chat.start.3"]) {
    const b = el("button", "", t(key));
    b.type = "button";
    b.addEventListener("click", () => {
      $("input").value = t(key);
      send();
    });
    starts.append(b);
  }
  w.append(starts);
  $("msgs").replaceChildren(w);
}

function setHeader() {
  // a Kumo drop's chat has its file's name before the first message
  $("title").textContent = $("title").dataset.name || t("chat.new_title");
  $("rename").hidden = threadId === null && !$("title").dataset.name;
  $("delete").hidden = threadId === null;
  $("title").classList.toggle("named", !$("rename").hidden);
  $("title").title = $("rename").hidden ? "" : t("chat.rename");
}

// ---------- rail: thread list and search ----------

const CHAT_ICON = '<svg viewBox="0 0 24 24"><path d="M20 12a8 8 0 0 1-11.6 7.1L4 20l1-4.2A8 8 0 1 1 20 12z"/></svg>';

/** A chat's icon from what started it: a dropped folder, a file's type, a picture, or plain words. */
function badge(lead) {
  const slash = lead.indexOf("/");
  const kind = lead.slice(0, slash);
  const name = lead.slice(slash + 1);
  // shortcut: a text attachment with no extension is taken as a folder; "my.app" folders show ".app"
  const k = !lead ? "chat" : kind === "image" ? "img" : kind === "pdf" ? "pdf" : ext(name) || (kind === "text" ? "dir" : "chat");
  const b = el("span", "ext");
  b.dataset.k = k;
  if (k === "chat") b.innerHTML = CHAT_ICON;
  else b.textContent = (k === "img" ? "IMG" : k === "dir" ? "DIR" : k.toUpperCase()).slice(0, 4);
  return b;
}

function when(ms) {
  return new Date(ms).toLocaleDateString(document.documentElement.lang, { day: "numeric", month: "short" });
}

function snippet(node, s) {
  // Matches sit between control characters; build <mark> nodes, never HTML.
  let on = false;
  let buf = "";
  const flush = () => {
    if (!buf) return;
    if (on) node.append(el("mark", "", buf));
    else node.append(document.createTextNode(buf));
    buf = "";
  };
  for (const ch of s) {
    if (ch === MARK_START || ch === MARK_END) {
      flush();
      on = ch === MARK_START;
    } else buf += ch;
  }
  flush();
}

function item(id, title, sub, hit, lead) {
  const b = el("button", "item");
  b.setAttribute("role", "listitem");
  b.dataset.id = id;
  b.setAttribute("aria-current", String(id === threadId));
  const ss = el("span", "s");
  if (hit) snippet(ss, sub);
  else ss.textContent = sub;
  b.append(badge(lead ?? ""), el("span", "t", title), ss);
  b.addEventListener("click", () => openThread(id));
  return b;
}

async function refreshList() {
  const q = $("search").value.trim();
  const list = $("list");
  if (q) {
    const hits = await invoke("chat_search", { query: q });
    list.replaceChildren(...hits.map((h) => item(h.thread_id, h.thread_title, h.snippet, true)));
    if (!hits.length) list.replaceChildren(el("div", "empty", t("chat.no_results")));
    return;
  }
  const threads = await invoke("chat_threads");
  list.replaceChildren(...threads.map((th) => item(th.id, th.title, when(th.updated), false, th.lead)));
  if (!threads.length) list.replaceChildren(el("div", "empty", t("chat.empty")));
}

// ---------- model picker ----------

async function loadModels() {
  const info = await invoke("provider_models", { provider: (await invoke("get_settings")).provider });
  defaultModel = info.default;
  const sel = $("model");
  const txt = $("model-text");
  const fallback = info.error !== null || info.models.length === 0;
  sel.hidden = fallback;
  txt.hidden = !fallback;
  txt.placeholder = info.default;
  txt.value = threadModel;
  const ids = !threadModel || info.models.includes(threadModel) ? info.models : [threadModel, ...info.models];
  sel.replaceChildren(new Option(t("set.model.default", { model: info.default }), ""), ...ids.map((id) => new Option(id, id)));
  sel.value = threadModel;
}

async function pickModel(model) {
  threadModel = model;
  if (threadId !== null) {
    try {
      await invoke("chat_set_model", { id: threadId, model });
    } catch (e) {
      addNote(String(e), "oops");
    }
  }
}

// ---------- opening threads ----------

async function openThread(id) {
  if (running || rec) return;
  let open;
  try {
    open = await invoke("chat_open", { id });
  } catch (e) {
    return addNote(String(e), "oops");
  }
  threadId = open.thread.id;
  threadModel = open.thread.model;
  $("title").dataset.name = open.thread.title;
  setHeader();
  $("msgs").replaceChildren();
  for (const m of open.messages) {
    const role = m.role === "assistant" ? "assistant" : "user";
    const { turn, bubble } = addMessage(role, m.content, m.attachments ?? []);
    if (role === "assistant" && bubble) addActions(turn, bubble);
  }
  if (!open.messages.length) welcome();
  attachments = [];
  renderAttached();
  await loadModels();
  await refreshList();
  $("input").focus();
}

async function newChat() {
  if (running || rec) return;
  threadId = null;
  threadModel = "";
  $("title").dataset.name = "";
  setHeader();
  welcome();
  attachments = [];
  renderAttached();
  await loadModels();
  await refreshList();
  $("input").focus();
}

// ---------- attachments ----------

function renderAttached() {
  const box = $("attached");
  box.replaceChildren();
  attachments.forEach((a, i) => {
    const tile = el("div", "tile");
    tile.dataset.kind = a.kind;
    if (a.kind === "image") {
      const img = document.createElement("img");
      img.className = "thumb";
      img.src = `data:${a.mime};base64,${a.data}`;
      img.alt = a.name;
      tile.append(img);
    } else tile.append(a.kind === "voice" ? voiceCard(a) : fileCard(a));
    const x = el("button", "x", "✕");
    x.type = "button";
    x.setAttribute("aria-label", `${t("chat.remove")}: ${a.name}`);
    x.addEventListener("click", () => {
      attachments.splice(i, 1);
      renderAttached();
    });
    tile.append(x);
    box.append(tile);
  });
  sync();
}

function toBase64(file) {
  return new Promise((resolve, reject) => {
    const r = new FileReader();
    r.onload = () => resolve(String(r.result).split(",")[1] ?? "");
    r.onerror = () => reject(r.error);
    r.readAsDataURL(file);
  });
}

const FILE_CODES = { too_big: "chat.err.too_big", empty_file: "chat.err.empty_file", unreadable: "chat.err.unreadable" };

async function addFile(file) {
  if (attachments.length >= MAX_ATTACHMENTS) return addNote(t("chat.err.too_many"), "oops");
  const name = (file.name || "image").replace(/[\u0000-\u001f]/g, "").slice(0, 120);
  const tooBig = () => addNote(t("chat.err.too_big", { name }), "oops");
  let a;
  if (IMAGE_TYPES.includes(file.type)) {
    if (file.size > MAX_IMAGE_BYTES) return tooBig();
    a = { kind: "image", name: file.name ? name : "pasted-image.png", mime: file.type, data: await toBase64(file) };
  } else if (file.type === "application/pdf" || ext(name) === "pdf") {
    if (file.size > MAX_PDF_BYTES) return tooBig();
    a = { kind: "pdf", name, mime: "application/pdf", data: await toBase64(file) };
  } else if (OFFICE_EXT.test(name)) {
    if (file.size > MAX_OFFICE_BYTES) return tooBig();
    try {
      a = await invoke("chat_read_file", { name, data: await toBase64(file) });
    } catch (code) {
      return addNote(t(FILE_CODES[String(code)] ?? "chat.err.unreadable", { name }), "oops");
    }
  } else if (file.type.startsWith("text/") || TEXT_EXT.test(name)) {
    if (file.size > MAX_TEXT_BYTES) return tooBig();
    a = { kind: "text", name, mime: null, data: await file.text() };
  } else {
    return addNote(t("chat.err.type", { name }), "oops");
  }
  if (attachments.length >= MAX_ATTACHMENTS) return addNote(t("chat.err.too_many"), "oops");
  local.set(a, { size: file.size });
  attachments.push(a);
  renderAttached();
}

function addFiles(list) {
  // In order, one at a time, so the limit and the tray order hold.
  return [...list].reduce((p, f) => p.then(() => addFile(f)), Promise.resolve());
}

async function screenshot() {
  if (attachments.length >= MAX_ATTACHMENTS) return addNote(t("chat.err.too_many"), "oops");
  $("shot").disabled = true;
  try {
    attachments.push(await invoke("chat_screenshot"));
    renderAttached();
  } catch (e) {
    addNote(String(e), "oops");
  } finally {
    $("shot").disabled = !!running;
  }
}

// ---------- voice notes ----------

function voiceError(code) {
  const c = String(code);
  if (c === "no_key") return keyNote();
  addNote(VOICE_CODES.includes(c) ? t(`err.${c}`) : c, "oops");
  mood("oops", "chat.sub.oops", 2600);
}

async function startVoice() {
  if (rec || running) return;
  if (attachments.length >= MAX_ATTACHMENTS) return addNote(t("chat.err.too_many"), "oops");
  $("mic").disabled = true;
  try {
    await invoke("chat_rec_start");
  } catch (code) {
    $("mic").disabled = false;
    return voiceError(code);
  }
  $("mic").disabled = false;
  rec = { t0: performance.now(), levels: [], busy: false };
  $("rec-bars").replaceChildren(...Array.from({ length: REC_BARS }, () => document.createElement("i")));
  $("rec-label").textContent = t("chat.rec.listening");
  $("rec").classList.remove("busy");
  rec.timer = setInterval(() => ($("rec-time").textContent = clock(performance.now() - rec.t0)), 250);
  $("rec-time").textContent = "0:00";
  mood("listening", "chat.rec.listening");
  sync();
}

function onLevel(level) {
  if (!rec || rec.busy) return;
  // Speech RMS is about 0.02-0.3: the square root spreads it over the bar height.
  const v = Math.min(1, Math.sqrt(Math.max(0, level)) * 1.8);
  rec.levels.push(v);
  $("avatar").style.setProperty("--lv", v.toFixed(2));
  const marks = $("rec-bars").children;
  for (let i = 0; i < marks.length; i++) {
    const lv = rec.levels[rec.levels.length - marks.length + i];
    marks[i].style.height = `${lv === undefined ? 8 : Math.max(8, Math.round(lv * 100))}%`;
  }
}

/** The bars of a finished note: the loudest level of each slice, 0-100. */
function waveOf(levels) {
  if (!levels.length) return [];
  const n = Math.min(WAVE_BARS, levels.length);
  const out = [];
  for (let i = 0; i < n; i++) {
    const slice = levels.slice(Math.floor((i * levels.length) / n), Math.floor(((i + 1) * levels.length) / n));
    out.push(Math.round(Math.max(...slice, 0) * 100));
  }
  return out;
}

function endRecUi() {
  clearInterval(rec?.timer);
  rec = null;
  $("avatar").style.setProperty("--lv", "0");
  sync();
}

async function cancelVoice() {
  if (!rec || rec.busy) return;
  endRecUi();
  mood("idle", "chat.sub.idle");
  await invoke("chat_rec_cancel").catch(() => {});
  $("input").focus();
}

/** Stops the note, writes it down, and sends it right away with anything else in the tray. */
async function sendVoice() {
  if (!rec || rec.busy) return;
  rec.busy = true;
  clearInterval(rec.timer);
  $("rec").classList.add("busy");
  $("rec-label").textContent = t("chat.rec.writing");
  mood("thinking", "chat.rec.writing");
  sync();
  const levels = rec.levels;
  let note;
  try {
    note = await invoke("chat_rec_stop");
  } catch (code) {
    endRecUi();
    return voiceError(code);
  }
  endRecUi();
  const v = { kind: "voice", name: t("chat.voice"), mime: "audio/wav", data: note.transcript, dur_ms: note.dur_ms, wave: waveOf(levels) };
  local.set(v, { audio: note.audio });
  attachments.push(v);
  send();
}

// ---------- sending ----------

/** One round button at a time: mic when there is nothing to send, send when there is, stop while
 * Kumo answers. While a note records, send sends the note. */
function sync() {
  const has = $("input").value.trim() !== "" || attachments.length > 0;
  $("field").hidden = !!rec;
  $("rec").hidden = !rec;
  $("stop").hidden = !running;
  $("send").hidden = !!running || (!has && !rec);
  $("mic").hidden = !!running || !!rec || has;
  $("send").classList.toggle("live", !!rec);
  $("send").disabled = !!rec?.busy;
  $("rec-cancel").disabled = !!rec?.busy;
  $("input").disabled = !!running;
  for (const id of ["shot", "photo", "file"]) $(id).disabled = !!running;
}

const CODE_TEXT = { no_key: "chat.err.no_key", empty: "err.empty", too_big: "chat.err.too_big_all", generic: "err.generic" };

function keyNote() {
  const n = addNote(t("chat.err.no_key"), "oops");
  const b = el("button", "btn", t("button.add_key"));
  b.addEventListener("click", () => invoke("open_settings"));
  n.append(" ", b);
  mood("oops", "chat.sub.oops", 2600);
}

async function send() {
  if (rec) return sendVoice();
  if (running) return;
  const text = $("input").value.trim();
  if (!text && !attachments.length) return;
  const run = ++runCounter;
  const sent = attachments;
  $("msgs").querySelector(".welcome")?.remove();
  const mine = addMessage("user", text, sent);
  const { turn, bubble } = addMessage("assistant", "", []);
  bubble.classList.add("streaming");
  running = { run, el: bubble, turn, text: "" };
  sync();
  mood("thinking", "chat.sub.thinking");
  try {
    const tid = await invoke("chat_send", {
      req: {
        run,
        thread: threadId,
        text,
        attachments: sent,
        model: threadId === null ? threadModel : null,
        title: threadId === null ? $("title").dataset.name || null : null,
      },
    });
    $("input").value = "";
    autosize();
    attachments = [];
    renderAttached();
    if (threadId === null) {
      threadId = tid;
      const voice = sent.find((a) => a.kind === "voice")?.data ?? "";
      const src = text || voice || sent[0]?.name || "";
      $("title").dataset.name ||= src.split("\n").find((l) => l.trim())?.trim().slice(0, 48) || t("chat.new_title");
      setHeader();
    }
    if (!$("drawer").hidden) refreshList();
  } catch (code) {
    turn.remove();
    if (!text) mine.turn.remove(); // a voice or file message that never left: back to the tray
    running = null;
    sync();
    const c = String(code);
    if (c === "no_key") keyNote();
    else {
      addNote(CODE_TEXT[c] ? t(CODE_TEXT[c]) : c, "oops");
      mood("oops", "chat.sub.oops", 2600);
    }
    renderAttached();
    $("input").focus();
  }
}

function finishRun() {
  running?.el.classList.remove("streaming");
  running = null;
  sync();
  $("input").focus();
}

// ---------- header and drawer actions ----------

function startRename() {
  const e = $("title-edit");
  e.value = $("title").dataset.name;
  $("title").hidden = true;
  e.hidden = false;
  e.focus();
  e.select();
}

async function endRename(save) {
  const e = $("title-edit");
  if (e.hidden) return;
  e.hidden = true;
  $("title").hidden = false;
  const name = e.value.trim();
  if (!save || !name || name === $("title").dataset.name) return;
  try {
    // not saved yet: the name goes with the first message
    if (threadId !== null) await invoke("chat_rename", { id: threadId, title: name });
    $("title").dataset.name = name;
    setHeader();
    refreshList();
  } catch (err) {
    addNote(String(err), "oops");
  }
}

async function deleteThread() {
  if (threadId === null || running) return;
  await invoke("chat_delete", { id: threadId });
  await newChat();
}

/** Two clicks: the first arms the button, the second deletes everything for good. */
async function wipe() {
  const b = $("wipe");
  if (!wipeArmed) {
    b.textContent = t("chat.wipe.confirm");
    wipeArmed = setTimeout(disarm, 4000);
    return;
  }
  disarm();
  try {
    await invoke("chat_wipe");
  } catch (e) {
    return addNote(String(e), "oops");
  }
  await newChat();
}

function disarm() {
  clearTimeout(wipeArmed);
  wipeArmed = null;
  $("wipe").textContent = t("chat.wipe");
}

// ---------- start ----------

function autosize() {
  const ta = $("input");
  ta.style.height = "44px";
  ta.style.height = `${Math.min(ta.scrollHeight, 150)}px`;
}

/** The card rises in; closing lets it sink first, then the window hides. */
// ---------- the small chat a Kumo drop opens ----------

function setSmall(on) {
  small = on;
  document.body.classList.toggle("small", on);
  // the small chat beside Kumo has no rail; Open in Chat brings it back
  $("drawer").hidden = on;
  if (!on) refreshList();
  if (!on) $("input").placeholder = t("chat.placeholder");
  $("grow").hidden = !on;
  if (!on) $("offer").hidden = true;
}

/** A Kumo drop's question: a new chat with the files, sent at once, in the small window. */
async function takeAsk() {
  const ask = await invoke("chat_take_ask").catch(() => null);
  if (!ask) return;
  if (rec) await cancelVoice();
  if (running) {
    invoke("chat_stop", { run: running.run }).catch(() => {});
    finishRun();
  }
  await newChat();
  setSmall(true);
  $("title").dataset.name = ask.title ?? "";
  setHeader();
  attachments = ask.attachments;
  renderAttached();
  $("input").value = ask.text;
  showChat();
  // Ask anything brings only the files: the person says what they want
  $("input").placeholder = t(ask.text ? "chat.placeholder" : "chat.ask_drop");
  if (ask.text) await send();
}

/** Open in Chat: Rust grows the window while the page eases to its full sizes. */
function grow() {
  if (!small) return;
  setSmall(false);
  invoke("chat_grow").catch(() => {});
  $("input").focus();
}

function showChat() {
  requestAnimationFrame(() => requestAnimationFrame(() => $("card").classList.add("open")));
  $("input").focus();
}

function closeChat() {
  if (rec && !rec.busy) cancelVoice();
  playing?.stop();
  $("card").classList.remove("open");
  setTimeout(() => invoke("chat_close").catch(() => {}), 230);
}

async function main() {
  const s = await invoke("get_settings");
  await init(s.ui_lang);
  apply();
  mascot = (await invoke("chat_mascot").catch(() => null)) ?? {};
  mood("idle", "chat.sub.idle");
  $("x").addEventListener("click", closeChat);
  $("grow").addEventListener("click", grow);
  $("offer-go").addEventListener("click", grow);
  window.addEventListener("keydown", (e) => {
    if (e.key !== "Escape" || e.defaultPrevented || e.target === $("title-edit")) return;
    if (!$("lightbox").hidden) $("lightbox").hidden = true;
    else if (rec) cancelVoice();
    else closeChat();
  });
  $("lightbox").addEventListener("click", () => ($("lightbox").hidden = true));
  $("new").addEventListener("click", newChat);
  $("search").addEventListener("input", refreshList);
  $("send").addEventListener("click", send);
  $("mic").addEventListener("click", startVoice);
  $("rec-cancel").addEventListener("click", cancelVoice);
  $("stop").addEventListener("click", () => running && invoke("chat_stop", { run: running.run }));
  $("shot").addEventListener("click", screenshot);
  $("photo").addEventListener("click", () => $("pick-photo").click());
  $("file").addEventListener("click", () => $("pick-file").click());
  for (const id of ["pick-photo", "pick-file"]) {
    $(id).addEventListener("change", async (e) => {
      await addFiles(e.target.files);
      e.target.value = "";
    });
  }
  $("rename").addEventListener("click", startRename);
  // the small chat hides History, so its name is renamed in place
  $("title").addEventListener("click", () => !$("rename").hidden && startRename());
  $("delete").addEventListener("click", deleteThread);
  $("wipe").addEventListener("click", wipe);
  $("title-edit").addEventListener("keydown", (e) => {
    if (e.key === "Enter") endRename(true);
    if (e.key === "Escape") endRename(false);
  });
  $("title-edit").addEventListener("blur", () => endRename(true));
  $("model").addEventListener("change", (e) => pickModel(e.target.value));
  $("model-text").addEventListener("change", (e) => pickModel(e.target.value.trim()));
  $("input").addEventListener("input", () => {
    autosize();
    sync();
  });
  $("input").addEventListener("keydown", (e) => {
    if (e.key === "Enter" && !e.shiftKey && !e.isComposing) {
      e.preventDefault();
      send();
    }
  });
  $("input").addEventListener("paste", (e) => {
    const files = [...(e.clipboardData?.files ?? [])];
    if (!files.length) return;
    e.preventDefault();
    addFiles(files);
  });
  let depth = 0;
  window.addEventListener("dragenter", (e) => {
    e.preventDefault();
    depth++;
    $("drop").hidden = false;
  });
  window.addEventListener("dragleave", () => {
    if (--depth <= 0) {
      depth = 0;
      $("drop").hidden = true;
    }
  });
  window.addEventListener("dragover", (e) => e.preventDefault());
  window.addEventListener("drop", (e) => {
    e.preventDefault();
    depth = 0;
    $("drop").hidden = true;
    addFiles(e.dataTransfer?.files ?? []);
  });

  listen("chat://level", ({ payload }) => onLevel(Number(payload)));
  listen("chat://delta", ({ payload }) => {
    if (!running || payload.run !== running.run) return;
    running.text += payload.text;
    renderText(running.el, running.text);
    scrollDown();
  });
  listen("chat://memories", ({ payload }) => {
    if (!running || payload.run !== running.run) return;
    const n = payload.items.length;
    const note = addNote(`${n === 1 ? t("used.one") : t("used.many", { n })}: ${payload.items.join(" · ")}`);
    running.turn.before(note);
  });
  listen("chat://done", ({ payload }) => {
    if (!running || payload.run !== running.run) return;
    const { el: bubble, turn } = running;
    renderText(bubble, payload.text);
    if (!payload.text) turn.remove();
    else addActions(turn, bubble);
    if (payload.stopped) addNote(t("chat.stopped"));
    if (payload.note) addNote(t("status.fallback", { model: payload.note }));
    finishRun();
    if (small && payload.text) $("offer").hidden = false;
    if (payload.stopped || !payload.text) mood("idle", "chat.sub.idle");
    else mood("happy", "chat.sub.done", 2400);
    if (!$("drawer").hidden) refreshList();
  });
  listen("chat://error", ({ payload }) => {
    if (!running || payload.run !== running.run) return;
    running.turn.remove();
    addNote(payload.message, "oops");
    finishRun();
    mood("oops", "chat.sub.oops", 2600);
  });
  listen("chat://open", ({ payload }) => openThread(payload.id));
  listen("chat://wiped", () => newChat());
  listen("chat://show", () => {
    setSmall(false);
    showChat();
  });
  listen("chat://ask", takeAsk);

  const first = await invoke("chat_initial");
  if (first !== null && first !== undefined) await openThread(first);
  else await newChat();
  sync();
  document.body.dataset.ready = "1";
  showChat();
  await takeAsk();
}

main().catch((e) => addNote(String(e), "oops"));
