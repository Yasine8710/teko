// Chat window: threads and search on the left, the conversation on the right.
// Every piece of message text is shown with textContent, so nothing a model or a file says can
// inject markup.
import { init, t, apply } from "../i18n.js";

const { invoke } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;
const $ = (id) => document.getElementById(id);

const MAX_ATTACHMENTS = 6;
const MAX_IMAGE_BYTES = 5_000_000;
const MAX_TEXT_BYTES = 200_000;
const IMAGE_TYPES = ["image/png", "image/jpeg", "image/webp", "image/gif"];
const TEXT_EXT = /\.(txt|md|csv|json|log|xml|html?|css|js|ts|py|rs|java|c|cpp|h|cs|go|sh|ps1|ya?ml|toml|ini|sql)$/i;
const MARK_START = "\u0002";
const MARK_END = "\u0003";

let threadId = null; // null: a new chat that has no thread yet
let threadModel = ""; // the model picked for this chat ("" = default)
let running = null; // { run, el, text } while an answer streams
let runCounter = 0;
let attachments = []; // { kind, name, mime, data }
let defaultModel = "";
let wipeArmed = null;

// ---------- rendering ----------

/** Text with ```fenced``` blocks as <pre>; everything is a text node. */
function renderText(el, text) {
  el.replaceChildren();
  const parts = text.split("```");
  parts.forEach((part, i) => {
    if (i % 2 === 0) {
      // Drop the line breaks that sit against a fence.
      let body = part;
      if (i > 0 && body.startsWith("\n")) body = body.slice(1);
      if (i < parts.length - 1 && body.endsWith("\n")) body = body.slice(0, -1);
      if (body) el.append(document.createTextNode(body));
    } else {
      const pre = document.createElement("pre");
      const nl = part.indexOf("\n");
      const code = nl === -1 ? part : part.slice(nl + 1); // drop the language tag line
      pre.textContent = code.endsWith("\n") ? code.slice(0, -1) : code;
      el.append(pre);
    }
  });
}

function chipsFor(list) {
  const box = document.createElement("div");
  box.className = "chips";
  for (const a of list) {
    const c = document.createElement("span");
    c.className = "chip";
    c.textContent = `${a.kind === "image" ? "🖼" : "📄"} ${a.name}`;
    box.append(c);
  }
  return box;
}

let moodTimer = null;
/** Pebble in the header and the line under the title follow what the chat is doing. */
function mood(m, status, resetAfter = 0) {
  clearTimeout(moodTimer);
  $("avatar").dataset.mood = m;
  $("avimg").src = `pebble/${m}.svg`;
  $("sub").textContent = t(status);
  $("sub").classList.toggle("live", m === "thinking");
  if (resetAfter) moodTimer = setTimeout(() => mood("idle", "chat.sub.idle"), resetAfter);
}

function addMessage(role, text, atts = []) {
  const el = document.createElement("div");
  el.className = `msg ${role}`;
  renderText(el, text);
  if (atts.length) el.append(chipsFor(atts));
  $("msgs").append(el);
  $("msgs").scrollTop = $("msgs").scrollHeight;
  return el;
}

function addNote(text, kind = "") {
  const n = document.createElement("div");
  n.className = `note ${kind}`;
  n.textContent = text;
  $("msgs").append(n);
  $("msgs").scrollTop = $("msgs").scrollHeight;
  return n;
}

function welcome() {
  const w = document.createElement("div");
  w.className = "welcome";
  w.innerHTML = "<h1></h1><p></p>";
  w.querySelector("h1").textContent = t("chat.welcome.title");
  w.querySelector("p").textContent = t("chat.welcome.body");
  const starts = document.createElement("div");
  starts.className = "starts";
  for (const key of ["chat.start.1", "chat.start.2", "chat.start.3"]) {
    const b = document.createElement("button");
    b.textContent = t(key);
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
  $("title").textContent = threadId === null ? t("chat.new_title") : $("title").dataset.name;
  $("rename").hidden = $("delete").hidden = threadId === null;
}

// ---------- thread list and search ----------

function when(ms) {
  return new Date(ms).toLocaleDateString(document.documentElement.lang, { day: "numeric", month: "short" });
}

function snippet(el, s) {
  // Matches sit between control characters; build <mark> nodes, never HTML.
  let on = false;
  let buf = "";
  const flush = () => {
    if (!buf) return;
    if (on) {
      const m = document.createElement("mark");
      m.textContent = buf;
      el.append(m);
    } else el.append(document.createTextNode(buf));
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

function item(id, title, sub, hit) {
  const b = document.createElement("button");
  b.className = "item";
  b.setAttribute("role", "listitem");
  b.dataset.id = id;
  b.setAttribute("aria-current", String(id === threadId));
  const tt = document.createElement("span");
  tt.className = "t";
  tt.textContent = title;
  const ss = document.createElement("span");
  ss.className = "s";
  if (hit) snippet(ss, sub);
  else ss.textContent = sub;
  b.append(tt, ss);
  b.addEventListener("click", () => openThread(id));
  return b;
}

async function refreshList() {
  const q = $("search").value.trim();
  const list = $("list");
  if (q) {
    const hits = await invoke("chat_search", { query: q });
    list.replaceChildren(...hits.map((h) => item(h.thread_id, h.thread_title, h.snippet, true)));
    if (!hits.length) list.textContent = t("chat.no_results");
    if (!hits.length) list.firstChild.className = "empty";
    return;
  }
  const threads = await invoke("chat_threads");
  list.replaceChildren(...threads.map((th) => item(th.id, th.title, when(th.updated), false)));
  if (!threads.length) {
    const e = document.createElement("div");
    e.className = "empty";
    e.textContent = t("chat.empty");
    list.replaceChildren(e);
  }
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
  sel.replaceChildren(
    new Option(t("set.model.default", { model: info.default }), ""),
    ...ids.map((id) => new Option(id, id)),
  );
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
  if (running) return;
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
  for (const m of open.messages) addMessage(m.role === "assistant" ? "assistant" : "user", m.content, m.attachments ?? []);
  if (!open.messages.length) welcome();
  attachments = [];
  renderAttached();
  await loadModels();
  await refreshList();
  $("input").focus();
}

async function newChat() {
  if (running) return;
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
    const c = document.createElement("span");
    c.className = "chip";
    c.textContent = `${a.kind === "image" ? "🖼" : "📄"} ${a.name}`;
    const x = document.createElement("button");
    x.textContent = "✕";
    x.setAttribute("aria-label", t("chat.remove"));
    x.addEventListener("click", () => {
      attachments.splice(i, 1);
      renderAttached();
    });
    c.append(x);
    box.append(c);
  });
}

function toBase64(file) {
  return new Promise((resolve, reject) => {
    const r = new FileReader();
    r.onload = () => resolve(String(r.result).split(",")[1] ?? "");
    r.onerror = () => reject(r.error);
    r.readAsDataURL(file);
  });
}

async function addFile(file) {
  if (attachments.length >= MAX_ATTACHMENTS) return addNote(t("chat.err.too_many"), "oops");
  const name = (file.name || "image").replace(/[\u0000-\u001f]/g, "").slice(0, 120);
  if (IMAGE_TYPES.includes(file.type)) {
    if (file.size > MAX_IMAGE_BYTES) return addNote(t("chat.err.too_big", { name }), "oops");
    attachments.push({ kind: "image", name: file.name ? name : "pasted-image.png", mime: file.type, data: await toBase64(file) });
  } else if (file.type.startsWith("text/") || TEXT_EXT.test(file.name)) {
    if (file.size > MAX_TEXT_BYTES) return addNote(t("chat.err.too_big", { name }), "oops");
    attachments.push({ kind: "text", name, mime: null, data: await file.text() });
  } else {
    return addNote(t("chat.err.type", { name }), "oops");
  }
  renderAttached();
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
    $("shot").disabled = false;
  }
}

// ---------- sending ----------

function setRunning(on) {
  $("send").hidden = on;
  $("stop").hidden = !on;
  $("input").disabled = on;
  $("shot").disabled = on;
}

const CODE_TEXT = { no_key: "chat.err.no_key", empty: "err.empty", too_big: "chat.err.too_big_all", generic: "err.generic" };

async function send() {
  if (running) return;
  const text = $("input").value.trim();
  if (!text && !attachments.length) return;
  const run = ++runCounter;
  const sent = attachments;
  const welcomeEl = $("msgs").querySelector(".welcome");
  welcomeEl?.remove();
  addMessage("user", text, sent);
  const el = addMessage("assistant", "", []);
  el.classList.add("streaming");
  running = { run, el, text: "" };
  setRunning(true);
  mood("thinking", "chat.sub.thinking");
  try {
    const tid = await invoke("chat_send", {
      req: { run, thread: threadId, text, attachments: sent, model: threadId === null ? threadModel : null },
    });
    $("input").value = "";
    attachments = [];
    renderAttached();
    if (threadId === null) {
      threadId = tid;
      $("title").dataset.name = text.split("\n").find((l) => l.trim())?.trim().slice(0, 48) || t("chat.new_title");
      setHeader();
    }
    refreshList();
  } catch (code) {
    el.remove();
    running = null;
    setRunning(false);
    const key = CODE_TEXT[String(code)];
    addNote(key ? t(key) : String(code), "oops");
    mood("oops", "chat.sub.oops", 2600);
    if (String(code) === "no_key") {
      const b = document.createElement("button");
      b.className = "btn";
      b.textContent = t("button.add_key");
      b.addEventListener("click", () => invoke("open_settings"));
      $("msgs").lastChild.append(" ", b);
    }
    $("input").focus();
  }
}

function finishRun() {
  running?.el.classList.remove("streaming");
  running = null;
  setRunning(false);
  $("input").focus();
}

// ---------- header and sidebar actions ----------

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
    await invoke("chat_rename", { id: threadId, title: name });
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
  ta.style.height = `${Math.min(ta.scrollHeight, 160)}px`;
}

/** The card rises in; closing lets it sink first, then the window hides. */
function showChat() {
  requestAnimationFrame(() => requestAnimationFrame(() => $("card").classList.add("open")));
  $("input").focus();
}

function closeChat() {
  $("card").classList.remove("open");
  setTimeout(() => invoke("chat_close").catch(() => {}), 230);
}

async function main() {
  const s = await invoke("get_settings");
  await init(s.ui_lang);
  apply();
  mood("idle", "chat.sub.idle");
  $("x").addEventListener("click", closeChat);
  $("fold").addEventListener("click", () => $("card").classList.toggle("collapsed"));
  window.addEventListener("keydown", (e) => {
    if (e.key === "Escape" && !e.defaultPrevented && e.target !== $("title-edit")) closeChat();
  });
  $("new").addEventListener("click", newChat);
  $("search").addEventListener("input", refreshList);
  $("send").addEventListener("click", send);
  $("stop").addEventListener("click", () => running && invoke("chat_stop", { run: running.run }));
  $("shot").addEventListener("click", screenshot);
  $("rename").addEventListener("click", startRename);
  $("delete").addEventListener("click", deleteThread);
  $("wipe").addEventListener("click", wipe);
  $("title-edit").addEventListener("keydown", (e) => {
    if (e.key === "Enter") endRename(true);
    if (e.key === "Escape") endRename(false);
  });
  $("title-edit").addEventListener("blur", () => endRename(true));
  $("model").addEventListener("change", (e) => pickModel(e.target.value));
  $("model-text").addEventListener("change", (e) => pickModel(e.target.value.trim()));
  $("input").addEventListener("input", autosize);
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
    files.forEach(addFile);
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
    [...(e.dataTransfer?.files ?? [])].forEach(addFile);
  });

  listen("chat://delta", ({ payload }) => {
    if (!running || payload.run !== running.run) return;
    running.text += payload.text;
    renderText(running.el, running.text);
    $("msgs").scrollTop = $("msgs").scrollHeight;
  });
  listen("chat://memories", ({ payload }) => {
    if (!running || payload.run !== running.run) return;
    const n = payload.items.length;
    const note = addNote(`${n === 1 ? t("used.one") : t("used.many", { n })}: ${payload.items.join(" · ")}`);
    running.el.before(note);
  });
  listen("chat://done", ({ payload }) => {
    if (!running || payload.run !== running.run) return;
    renderText(running.el, payload.text);
    if (!payload.text) running.el.remove();
    if (payload.stopped) addNote(t("chat.stopped"));
    if (payload.note) addNote(t("status.fallback", { model: payload.note }));
    finishRun();
    if (payload.stopped || !payload.text) mood("idle", "chat.sub.idle");
    else mood("happy", "chat.sub.done", 2400);
    refreshList();
  });
  listen("chat://error", ({ payload }) => {
    if (!running || payload.run !== running.run) return;
    running.el.remove();
    addNote(payload.message, "oops");
    finishRun();
    mood("oops", "chat.sub.oops", 2600);
  });
  listen("chat://open", ({ payload }) => openThread(payload.id));
  listen("chat://wiped", () => newChat());
  listen("chat://show", showChat);

  const first = await invoke("chat_initial");
  if (first !== null && first !== undefined) await openThread(first);
  else await newChat();
  document.body.dataset.ready = "1";
  showChat();
}

main().catch((e) => addNote(String(e), "oops"));
