// The voice command card: listening ring, what was heard, the steps, one approval, the result.
// Rust runs everything; this page only draws what it is told (agent://... events).
import { init, t, apply } from "../i18n.js";

const { invoke } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;
const $ = (id) => document.getElementById(id);
const REDUCED = matchMedia("(prefers-reduced-motion: reduce)").matches;
const ICON = "\u2022";

let steps = [];
let heardFinal = false;
let level = 0;
let waveOn = false;
let anchor = { x: 370, y: 430 };

/* ---------- the ring: a soft pearl ribbon that follows the voice ---------- */
const canvas = $("wave");
const ctx = canvas.getContext("2d");
function draw(ts) {
  ctx.clearRect(0, 0, 300, 300);
  if (waveOn) {
    const R = 96;
    const g = ctx.createLinearGradient(0, 0, 300, 300);
    g.addColorStop(0, "#ffb6ec");
    g.addColorStop(0.4, "#9bb4ff");
    g.addColorStop(0.75, "#7fe6d6");
    g.addColorStop(1, "#ffe58a");
    ctx.lineWidth = 5;
    ctx.lineCap = "round";
    for (let k = 0; k < 2; k++) {
      ctx.beginPath();
      for (let i = 0; i <= 120; i++) {
        const a = (i / 120) * Math.PI * 2;
        const calm = REDUCED ? 0 : 1;
        const w = calm * (Math.sin(a * 5 + ts / 260 + k * 1.7) * (4 + level * 40) + Math.sin(a * 9 - ts / 190) * (2 + level * 18));
        const r = R + w * (k ? 0.6 : 1);
        const x = 150 + Math.cos(a) * r;
        const y = 150 + Math.sin(a) * r;
        if (i) ctx.lineTo(x, y);
        else ctx.moveTo(x, y);
      }
      ctx.closePath();
      ctx.strokeStyle = g;
      ctx.globalAlpha = k ? 0.45 : 0.95;
      ctx.stroke();
    }
    ctx.globalAlpha = 1;
    requestAnimationFrame(draw);
  }
}
function ring(on) {
  waveOn = on;
  $("ring").classList.toggle("on", on);
  if (on) requestAnimationFrame(draw);
}

/* ---------- placing the card above Pebble ---------- */
function place() {
  const r = $("ring");
  r.style.left = `${anchor.x}px`;
  r.style.top = `${anchor.y}px`;
  // the card's bottom edge sits just above Pebble
  $("cmd").style.bottom = `${Math.max(8, window.innerHeight - anchor.y + 80)}px`;
}

/* ---------- the card ---------- */
function reset() {
  steps = [];
  heardFinal = false;
  stopTyping();
  $("said").textContent = "";
  $("said").classList.remove("bad", "live");
  $("steps").replaceChildren();
  $("ask").hidden = true;
  $("result").hidden = true;
  $("result").classList.remove("bad");
  $("undo").hidden = true;
  $("cmd").classList.remove("asking");
}

function setState(state, text) {
  const cmd = $("cmd");
  cmd.dataset.state = state;
  cmd.classList.add("on");
  $("dot").classList.toggle("pulse", ["listening", "thinking", "working"].includes(state));
  $("st").textContent = t(`agent.state.${state}`);
  ring(state === "listening");
  if (state !== "listening") $("said").classList.remove("live");
  if (["notice", "stopped", "refused"].includes(state)) stopTyping();
  if (state === "notice" || state === "stopped") {
    $("said").textContent = text;
    $("said").classList.add("bad");
  } else if (state === "refused") {
    $("said").textContent = text;
    $("said").classList.add("bad");
  }
}

/* ---------- live words: typed onto the card while the person speaks ---------- */
const norm = (w) => w.toLowerCase().replace(/[^\p{L}\p{N}]/gu, "");

// Words not typed yet. They come out one at a time, faster when more are waiting, so a batch
// from the AI flows in like typing instead of landing all at once.
let queue = [];
let pumpTimer = 0;

function addWord(w) {
  const span = document.createElement("span");
  span.className = "w";
  span.textContent = w;
  $("said").append(span, " ");
}

function pump() {
  pumpTimer = 0;
  if (!queue.length) return;
  addWord(queue.shift());
  // about 0.4 s to type what is waiting, never slower than 150 ms or faster than 40 ms a word
  if (queue.length) pumpTimer = setTimeout(pump, Math.max(40, Math.min(150, 400 / queue.length)));
}

function stopTyping() {
  clearTimeout(pumpTimer);
  pumpTimer = 0;
  queue = [];
}

function showPartial({ text }) {
  const said = $("said");
  if (heardFinal || said.classList.contains("bad")) return;
  if ($("cmd").dataset.state === "listening") said.classList.add("live");
  const words = text.split(/\s+/).filter(Boolean);
  const spans = [...said.querySelectorAll(".w")];
  // Words already shown stay where they are; a word the AI heard better changes in place.
  spans.slice(0, words.length).forEach((s, i) => {
    if (s.textContent === words[i]) return;
    if (norm(s.textContent) !== norm(words[i])) s.classList.remove("fix"), void s.offsetWidth, s.classList.add("fix");
    s.textContent = words[i];
  });
  for (const s of spans.slice(words.length)) {
    if (s.nextSibling?.nodeType === Node.TEXT_NODE) s.nextSibling.remove();
    s.remove();
  }
  queue = words.slice(spans.length);
  if (REDUCED) {
    queue.forEach(addWord);
    queue = [];
  } else if (!pumpTimer) pump();
}

function showPlan({ heard, steps: list }) {
  if (heard) {
    heardFinal = true;
    stopTyping();
    const said = $("said");
    said.classList.remove("live");
    // The live words stay when they already say it (taking the plan's capitals and commas);
    // otherwise the plan's words replace them.
    const words = heard.split(/\s+/).filter(Boolean);
    const spans = said.querySelectorAll(".w");
    if (spans.length === words.length && words.every((w, i) => norm(w) === norm(spans[i].textContent))) {
      words.forEach((w, i) => (spans[i].textContent = w));
    } else said.textContent = heard;
  }
  $("steps").replaceChildren();
  steps = list.map((s, i) => {
    const row = document.createElement("div");
    row.className = "step" + (s.ask ? " ask-me" : "");
    const ic = document.createElement("span");
    ic.className = "ic";
    ic.textContent = ICON;
    const label = document.createElement("span");
    label.textContent = s.text;
    const how = document.createElement("span");
    how.className = "how";
    row.append(ic, label, how);
    $("steps").append(row);
    setTimeout(() => row.classList.add("in"), REDUCED ? 0 : 90 * i);
    return { row, ic, how };
  });
}

function stepEvent({ i, state, how }) {
  const s = steps[i];
  if (!s) return;
  s.row.classList.remove("run", "done", "fail");
  s.row.classList.add(state);
  s.ic.textContent = state === "done" ? "\u2713" : state === "fail" ? "!" : ICON;
  if (how) s.how.textContent = how;
  s.how.title = how ?? "";
}

function showAsk({ items }) {
  $("ask-title").textContent = items.map((a) => a.title).join(" \u00b7 ");
  $("ask-detail").textContent = items.map((a) => a.detail).join(" ");
  $("ask").hidden = false;
  $("cmd").dataset.state = "ask";
  $("st").textContent = t("agent.state.ask");
  $("dot").classList.remove("pulse");
  $("yes").focus();
}

function showResult({ ok, text, undoable }) {
  $("ask").hidden = true;
  $("cmd").dataset.state = ok ? "done" : "failed";
  $("st").textContent = t(ok ? "agent.state.done" : "agent.state.failed");
  $("dot").classList.remove("pulse");
  $("result").hidden = false;
  $("result").classList.toggle("bad", !ok);
  $("rtext").textContent = text;
  $("undo").hidden = !undoable;
}

function apply_(event, p) {
  if (event === "agent://state") {
    if (p.state === "listening") {
      reset();
      invoke("agent_place").then((a) => {
        if (a) anchor = a;
        place();
      });
    }
    setState(p.state, p.text);
    if (["notice", "refused", "stopped"].includes(p.state)) {
      $("steps").replaceChildren();
    }
  } else if (event === "agent://partial") showPartial(p);
  else if (event === "agent://plan") showPlan(p);
  else if (event === "agent://step") stepEvent(p);
  else if (event === "agent://ask") showAsk(p);
  else if (event === "agent://result") showResult(p);
}

listen("agent://state", ({ payload }) => apply_("agent://state", payload));
listen("agent://partial", ({ payload }) => apply_("agent://partial", payload));
listen("agent://plan", ({ payload }) => apply_("agent://plan", payload));
listen("agent://step", ({ payload }) => apply_("agent://step", payload));
listen("agent://ask", ({ payload }) => apply_("agent://ask", payload));
listen("agent://result", ({ payload }) => apply_("agent://result", payload));
listen("agent://level", ({ payload }) => {
  level += (Math.min(1, payload.v * 6) - level) * 0.5;
});

$("yes").addEventListener("click", () => invoke("agent_decide", { yes: true }));
$("no").addEventListener("click", () => invoke("agent_decide", { yes: false }));
$("undo").addEventListener("click", () => invoke("agent_undo"));
document.addEventListener("keydown", (e) => {
  if (e.key === "Escape") {
    e.preventDefault();
    if (!e.repeat) invoke(!$("ask").hidden ? "agent_decide" : "agent_cancel", !$("ask").hidden ? { yes: false } : undefined);
  } else if (e.key === "Enter" && !$("ask").hidden) {
    e.preventDefault();
    invoke("agent_decide", { yes: true });
  }
});

const s = await invoke("get_settings");
await init(s.ui_lang);
apply();
$("again-key").textContent = s.command_shortcut ?? "Ctrl+Alt+G";
const log = await invoke("agent_state").catch(() => []);
for (const [event, payload] of log) apply_(event, payload);
place();
