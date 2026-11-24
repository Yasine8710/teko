// The bubble beside Pebble: action keys, Ask, streamed answer, Replace (Tab) / Copy, Esc closes.
import { init, t, apply } from "../i18n.js";

const { invoke } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;

const $ = (id) => document.getElementById(id);
const bubble = $("bubble");
const ask = $("ask");
const answer = $("answer");
const ACTIONS = { f: "fix", r: "rewrite", t: "translate", e: "explain" };
const DONE_STATUS = { fix: "status.fixed", rewrite: "status.rewritten", translate: "status.translated" };
const REPLACES = new Set(["fix", "rewrite", "translate"]);

let session = { selection: "", mode: "ask" };
let runId = 0; // events for older runs are ignored
let current = null; // { id, kind, text }
let voiceId = null; // the transcription this bubble waits for
let typed = false; // once the user types, F/R/T/E are letters again

function setState(state, mood) {
  bubble.dataset.state = state;
  bubble.dataset.mood = mood;
}

function notice(key, kind = "oops", button = null) {
  const n = $("notice");
  n.className = key ? `notice on ${kind}` : "notice";
  $("notice-text").textContent = key ? t(key) : "";
  n.querySelector("button")?.remove();
  if (key && button) n.append(button);
}

function noticeText(text) {
  notice("err.generic");
  $("notice-text").textContent = text;
}

function addKeyButton() {
  const b = document.createElement("button");
  b.className = "btn primary";
  b.style.paddingInlineEnd = "12px";
  b.textContent = t("button.add_key");
  b.addEventListener("click", () => invoke("open_settings"));
  return b;
}

function showNotice(code) {
  if (code === "no_key") notice("err.no_key", "oops", addKeyButton());
  else if (code) notice(`err.${code}`);
  else notice(null);
}

/** Resets the bubble for a new selection (or none: Ask mode). */
function open(s) {
  session = s;
  current = null;
  typed = false;
  runId++;
  const text = s.mode === "text";
  bubble.dataset.mode = s.mode;
  $("chips").hidden = !text;
  $("quote").hidden = !text;
  $("quote").textContent = text ? s.selection.trim() : "";
  ask.value = "";
  ask.placeholder = t(text ? "ask.placeholder_text" : "ask.placeholder");
  answer.textContent = "";
  $("status").textContent = "";
  for (const c of document.querySelectorAll(".chip")) c.classList.remove("on");
  voiceId = s.voice ?? null;
  if (voiceId) {
    // A spoken question: wait for the transcript, then answer it like a typed one.
    $("status").textContent = t("status.transcribing");
    setState("streaming", "thinking");
  } else setState("idle", "idle");
  showNotice(s.notice);
  bubble.classList.remove("shown");
  requestAnimationFrame(() => bubble.classList.add("shown"));
  ask.focus();
}

async function run(kind, question) {
  const id = ++runId;
  current = { id, kind, text: "" };
  for (const c of document.querySelectorAll(".chip")) c.classList.toggle("on", c.dataset.kind === kind);
  answer.textContent = "";
  $("status").textContent = t("status.thinking");
  notice(null);
  setState("streaming", "thinking");
  const action = kind === "ask" ? { kind, question } : { kind };
  try {
    await invoke("run_action", { id, action });
  } catch (code) {
    if (id !== runId) return;
    current = null;
    $("status").textContent = "";
    for (const c of document.querySelectorAll(".chip")) c.classList.remove("on");
    setState("idle", "oops");
    showNotice(String(code));
  }
}

function renderDiff(segs) {
  answer.textContent = "";
  for (const s of segs) {
    const el = s.kind === "same" ? document.createTextNode(s.text) : document.createElement(s.kind);
    if (s.kind !== "same") el.textContent = s.text;
    answer.append(el);
  }
}

function onDone({ id, text, diff }) {
  if (!current || id !== current.id) return;
  current.text = text;
  if (diff) renderDiff(diff);
  else answer.textContent = text;
  const unchanged = diff && diff.every((s) => s.kind === "same");
  const key = unchanged ? "status.unchanged" : DONE_STATUS[current.kind];
  $("status").textContent = key ? t(key) : "";
  $("replace").hidden = !(REPLACES.has(current.kind) && session.mode === "text") || unchanged;
  $("copy").textContent = t("button.copy");
  $("to-chat").hidden = false;
  setState("done", "happy");
}

function replace() {
  if (bubble.dataset.state !== "done" || $("replace").hidden) return;
  invoke("bubble_replace").catch((code) => {
    if (String(code) === "copied") notice("msg.paste_failed", "ok");
    else noticeText(String(code));
  });
}

function copy() {
  if (!current) return;
  invoke("copy_text", { text: current.text })
    .then(() => ($("copy").textContent = t("button.copied")))
    .catch((e) => noticeText(String(e)));
}

function close() {
  runId++;
  current = null;
  invoke("bubble_close");
}

document.addEventListener("keydown", (e) => {
  if (e.key === "Escape") return e.preventDefault(), close();
  if (e.key === "Tab") return e.preventDefault(), replace();
  if (e.target === ask && e.key === "Enter") {
    e.preventDefault();
    const q = ask.value.trim();
    if (q) run("ask", q);
    return;
  }
  const plain = !e.ctrlKey && !e.altKey && !e.metaKey && e.key.length === 1;
  const kind = ACTIONS[e.key.toLowerCase()];
  if (plain && kind && session.mode === "text" && !typed && ask.value === "") {
    e.preventDefault();
    run(kind);
  } else if (plain) {
    typed = true;
  }
});
ask.addEventListener("input", () => (typed = ask.value !== ""));

for (const c of document.querySelectorAll(".chip")) c.addEventListener("click", () => run(c.dataset.kind));
$("replace").addEventListener("click", replace);
$("copy").addEventListener("click", copy);
$("to-chat").addEventListener("click", () => invoke("continue_in_chat").catch((e) => noticeText(String(e))));

// The window is sized to the bubble (plus the shadow padding around it).
new ResizeObserver(() => {
  const r = bubble.getBoundingClientRect();
  const cs = getComputedStyle(document.body);
  const w = r.width + parseFloat(cs.paddingLeft) + parseFloat(cs.paddingRight);
  const h = r.height + parseFloat(cs.paddingTop) + parseFloat(cs.paddingBottom);
  invoke("bubble_resize", { w, h })
    .then((p) => {
      bubble.classList.toggle("flip-x", !!p?.flip_x);
      bubble.classList.toggle("flip-y", !!p?.flip_y);
    })
    .catch(() => {});
}).observe(bubble);

listen("ai://delta", ({ payload }) => {
  if (!current || payload.id !== current.id) return;
  current.text += payload.text;
  answer.textContent = current.text;
  answer.scrollTop = answer.scrollHeight;
});
listen("ai://done", ({ payload }) => onDone(payload));
listen("ai://error", ({ payload }) => {
  if (!current || payload.id !== current.id) return;
  current = null;
  $("status").textContent = "";
  setState("idle", "oops");
  noticeText(payload.message);
});
listen("bubble://open", ({ payload }) => open(payload));
listen("voice://text", ({ payload }) => {
  if (payload.id !== voiceId) return;
  voiceId = null;
  ask.value = payload.text;
  run("ask", payload.text);
});
listen("voice://error", ({ payload }) => {
  if (payload.id !== voiceId) return;
  voiceId = null;
  $("status").textContent = "";
  setState("idle", "oops");
  const code = payload.message;
  if (["too_short", "no_speech"].includes(code)) notice(`err.${code}`);
  else noticeText(code);
});
listen("bubble://notice", ({ payload }) => showNotice(payload));

const first = await invoke("bubble_state");
await init(first?.lang || "en");
apply();
if (first) open(first);
