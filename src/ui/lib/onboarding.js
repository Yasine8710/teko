// First run: Kumo's halo. Four tasks around Kumo in any order (language, AI key, microphone, a
// first try on sample text); each one done fills a quarter of the halo. Only the key really matters.
// The first try talks to the AI directly. It never reads or pastes into another app.
import { init, t, apply } from "../i18n.js";

const { invoke } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;
const $ = (id) => document.getElementById(id);

const TASKS = ["lang", "key", "mic", "try"];
const ANGLE = { lang: -135, key: -45, mic: 45, try: 135 };
const LANG_NAMES = { en: "English", fr: "Français", ar: "العربية", es: "Español", de: "Deutsch", fa: "فارسی", tr: "Türkçe", zh: "简体中文" };
const SAMPLE = "Our meeting is moved to thursday becuase the client cant come on monday.";
// Shown, marked as an example, when there is no key yet. Translate's example is in i18n.
const EXAMPLES = {
  fix: "Our meeting is moved to Thursday because the client can't come on Monday.",
  rewrite: "The client can't make Monday, so we've moved our meeting to Thursday.",
};
const MIC_MIN_MS = 1200; // the check takes ~0.3 s; Kumo listens long enough to be seen

let cur = null; // settings in force
const done = { lang: "", key: "", mic: "", try: "" }; // "" | "ok" | "skip"
let open = null;
let look = null;
let said = null; // "nice" | "all" | null
let act = null;
let runId = 0;
let finale = false;

const nodes = () => [...document.querySelectorAll(".node")];
const node = (id) => document.querySelector(`.node[data-task="${id}"]`);
const filled = () => TASKS.filter((x) => done[x] === "ok").length;
const allDone = () => TASKS.every((x) => done[x]);

function msg(id, text, kind = "") {
  $(id).textContent = text;
  $(id).className = `msg ${kind}`;
}

function sub(id) {
  if (done[id] === "ok") return id === "lang" ? LANG_NAMES[cur.ui_lang] ?? "" : t("ob.state.done");
  if (done[id] === "skip") return t("ob.state.skipped");
  return t(id === "key" ? "ob.state.needed" : "ob.state.optional");
}

function render() {
  const n = filled();
  const all = allDone();
  $("count").textContent = all ? t("ob.all_set") : t("ob.count", { n });
  $("count").classList.toggle("all", all);
  // Kumo asks for the key first; then the rest in order.
  const next = open || all ? null : !done.key ? "key" : TASKS.find((x) => !done[x]);
  for (const b of nodes()) {
    const id = b.dataset.task;
    b.querySelector(".sub").textContent = sub(id);
    b.classList.toggle("ok", done[id] === "ok");
    b.classList.toggle("here", open === id && done[id] !== "ok");
    b.classList.toggle("pulse", next === id);
    b.setAttribute("aria-label", `${b.querySelector("[data-i18n]").textContent}, ${sub(id)}`);
  }
  const tracks = document.querySelectorAll(".arcs .track");
  const fills = document.querySelectorAll(".arcs .fill");
  TASKS.forEach((id, i) => {
    tracks[i].classList.toggle("here", open === id && !done[id]);
    tracks[i].classList.toggle("skip", done[id] === "skip");
    fills[i].classList.toggle("on", done[id] === "ok");
  });
  // Kumo looks at the task being pointed at, smiles as the halo fills.
  const at = open || look;
  const a = at ? (ANGLE[at] * Math.PI) / 180 : 0;
  const flip = document.documentElement.dir === "rtl" ? -1 : 1; // the ring is mirrored right to left
  $("eyes").style.transform = at ? `translate(${Math.round(Math.cos(a) * 4) * flip}px, ${Math.round(Math.sin(a) * 4)}px)` : "";
  $("kumo").classList.toggle("smile", n >= 2);
  $("kumo").classList.toggle("blush", n >= 3);
  document.body.classList.toggle("finale", finale);
  $("say").textContent =
    said === "all" || finale ? t("ob.kumo.all", { shortcut: cur.shortcut })
    : said === "nice" ? t("ob.kumo.nice", { n })
    : look ? t(`ob.kumo.why.${look}`)
    : t("ob.kumo.hi");
  const real = done.key === "ok";
  $("finish").textContent = t(real ? "ob.go.real" : "ob.go.sample");
  $("finish").classList.toggle("primary", real);
  $("finish").classList.toggle("pulse", finale);
}

function openTask(id) {
  open = id;
  look = id;
  said = null;
  $("ring").classList.add("small");
  $("ring").inert = true;
  $("foot").inert = true;
  $("say-wrap").hidden = true;
  $("sheet").hidden = false;
  $("sheet-title").textContent = t(`ob.${id}.title`);
  $("sheet-body").textContent = t(`ob.${id}.body`, { shortcut: cur.shortcut });
  for (const p of document.querySelectorAll("[data-panel]")) p.hidden = p.dataset.panel !== id;
  if (id === "lang") markLang();
  if (id === "try") showSample();
  render();
  const first = { lang: `[data-lang="${cur.ui_lang}"]`, key: "#key", mic: "#mic-test", try: '[data-act="fix"]' }[id];
  document.querySelector(`[data-panel="${id}"] ${first}`)?.focus();
}

function closeTask() {
  if (!open) return;
  const was = open;
  open = null;
  $("sheet").hidden = true;
  $("ring").classList.remove("small");
  $("ring").inert = false;
  $("foot").inert = false;
  $("say-wrap").hidden = false;
  render();
  node(was).focus();
}

function burst(ids) {
  const groups = document.querySelectorAll(".arcs .sp");
  for (const id of ids) {
    const g = groups[TASKS.indexOf(id)];
    g.classList.remove("burst");
    void g.getBoundingClientRect(); // restart the animation
    g.classList.add("burst");
  }
}

function mark(id, state = "ok") {
  done[id] = state;
  if (state === "ok") burst([id]);
  said = allDone() ? "all" : state === "ok" ? "nice" : null;
  look = null;
  render();
  setTimeout(() => {
    if (open === id) closeTask();
    if (allDone() && !finale) {
      finale = true;
      burst(TASKS);
      $("kumo").classList.add("jump");
      setTimeout(() => $("kumo").classList.remove("jump"), 1700);
      render();
    }
  }, 700);
}

// Language
function markLang() {
  for (const b of $("langs").children) b.setAttribute("aria-pressed", String(b.dataset.lang === cur.ui_lang));
}

async function relabel() {
  await init(cur.ui_lang);
  apply();
  $("get-key").textContent = `${t("ob.key.get")} ↗`;
  $("close").setAttribute("aria-label", t("chat.close"));
  if (open) {
    $("sheet-title").textContent = t(`ob.${open}.title`);
    $("sheet-body").textContent = t(`ob.${open}.body`, { shortcut: cur.shortcut });
  }
  if (!$("key-msg").textContent || $("key-msg").dataset.note) noteKey();
  render();
}

async function pickLanguage(code) {
  try {
    const base = await invoke("get_settings");
    cur = await invoke("save_settings", { new: { ...base, ui_lang: code } });
  } catch (e) {
    return msg("lang-msg", String(e), "oops");
  }
  markLang();
  await relabel();
  mark("lang");
}

// AI key
function noteKey() {
  msg("key-msg", t("ob.key.note"));
  $("key-msg").dataset.note = "1";
}

async function checkKey() {
  const key = $("key").value.trim();
  if (!key || $("key-check").disabled) return;
  $("key-check").disabled = true;
  delete $("key-msg").dataset.note;
  $("key").className = "";
  msg("key-msg", t("msg.checking"));
  try {
    await invoke("validate_key", { provider: "gemini", key });
    // The first run sets up the free Gemini key; a different provider is chosen in Settings.
    if (cur.provider !== "gemini") {
      const base = await invoke("get_settings");
      cur = await invoke("save_settings", { new: { ...base, provider: "gemini", model: "" } });
    }
    $("key").value = "";
    $("key").className = "good";
    msg("key-msg", t("ob.key.ok"), "ok");
    mark("key");
  } catch (e) {
    $("key").className = "bad";
    msg("key-msg", String(e), "oops");
  } finally {
    $("key-check").disabled = false;
  }
}

// Microphone
async function testMic() {
  $("mic-test").disabled = true;
  $("mic-open").hidden = true;
  $("meter").className = "meter on";
  $("kumo").classList.add("talk");
  msg("mic-msg", t("ob.mic.listening"));
  const started = Date.now();
  let r;
  try {
    r = await invoke("check_pc", { name: "mic" });
  } catch (e) {
    r = { ok: false, detail: String(e) };
  }
  await new Promise((res) => setTimeout(res, Math.max(0, MIC_MIN_MS - (Date.now() - started))));
  $("kumo").classList.remove("talk");
  $("mic-test").disabled = false;
  if (r.ok) {
    $("meter").className = "meter ok";
    msg("mic-msg", t("ob.mic.ok"), "ok");
    mark("mic");
  } else {
    $("meter").className = "meter";
    msg("mic-msg", t("ob.mic.fail"), "oops");
    $("mic-open").hidden = false;
  }
}

// First try
function showSample() {
  if (act) return;
  $("result").textContent = SAMPLE;
  $("try-keys").replaceChildren(...String(cur.shortcut ?? "").split("+").filter(Boolean).map((k) => {
    const kbd = document.createElement("kbd");
    kbd.textContent = k;
    return kbd;
  }));
}

function renderResult(text, diff) {
  const el = $("result");
  el.replaceChildren();
  if (!diff) return void (el.textContent = text);
  for (const seg of diff) {
    const n = seg.kind === "same" ? document.createTextNode(seg.text) : document.createElement(seg.kind);
    if (seg.kind !== "same") n.textContent = seg.text;
    el.append(n);
  }
}

function pressAct(id) {
  for (const b of $("acts").children) b.setAttribute("aria-pressed", String(b.dataset.act === id));
}

async function runAct(id) {
  act = id;
  pressAct(id);
  const rid = ++runId;
  for (const b of $("acts").children) b.disabled = true;
  $("result").textContent = "";
  msg("try-msg", t("status.thinking"));
  // English speakers see Translate go into French; everyone else gets their own language.
  const action = { kind: "run", id, ...(id === "translate" && cur.ui_lang === "en" ? { target_lang: "French" } : {}) };
  try {
    await invoke("practice_run", { id: rid, action, text: SAMPLE });
  } catch (code) {
    for (const b of $("acts").children) b.disabled = false;
    if (code === "no_key") {
      // No key yet: show what Teko would do, marked as an example, so the try still teaches.
      renderResult(id === "translate" ? t("ob.try.translated") : EXAMPLES[id], null);
      msg("try-msg", t("ob.practice.example"));
      if (!done.try) mark("try");
      return;
    }
    $("result").textContent = SAMPLE;
    msg("try-msg", t(code === "empty" ? "err.empty" : "err.generic"), "oops");
  }
}

function onResult() {
  const mine = (p) => p.id === runId;
  listen("practice://delta", ({ payload }) => {
    if (mine(payload)) $("result").textContent += payload.text;
  });
  listen("practice://done", ({ payload }) => {
    if (!mine(payload)) return;
    renderResult(payload.text, payload.diff);
    for (const b of $("acts").children) b.disabled = false;
    msg("try-msg", "");
    if (!done.try) mark("try");
  });
  listen("practice://error", ({ payload }) => {
    if (!mine(payload)) return;
    for (const b of $("acts").children) b.disabled = false;
    msg("try-msg", payload.message, "oops");
  });
}

async function finish() {
  $("finish").disabled = true;
  try {
    await invoke("finish_onboarding");
  } catch (e) {
    $("finish").disabled = false;
    said = null;
    $("say").textContent = String(e);
  }
}

async function main() {
  cur = await invoke("get_settings");
  // Opened again from Settings > About > Tutorial: a saved key already counts.
  if (await invoke("has_key", { provider: cur.provider }).catch(() => false)) done.key = "ok";
  await relabel();
  for (const b of nodes()) {
    b.addEventListener("click", () => openTask(b.dataset.task));
    b.addEventListener("mouseenter", () => { look = b.dataset.task; said = null; render(); });
    b.addEventListener("focus", () => { look = b.dataset.task; said = null; render(); });
    b.addEventListener("mouseleave", () => { look = null; render(); });
  }
  $("close").addEventListener("click", closeTask);
  for (const b of $("langs").children) b.addEventListener("click", () => pickLanguage(b.dataset.lang));
  $("get-key").addEventListener("click", () => invoke("open_target", { kind: "aistudio" }));
  $("key-check").addEventListener("click", checkKey);
  $("key").addEventListener("keydown", (e) => e.key === "Enter" && checkKey());
  // A pasted key checks itself.
  $("key").addEventListener("input", (e) => {
    if (e.inputType === "insertFromPaste") return checkKey();
    $("key").className = ""; // editing a refused key clears the red border
  });
  $("mic-test").addEventListener("click", testMic);
  $("mic-none").addEventListener("click", () => mark("mic", "skip"));
  $("mic-open").addEventListener("click", () => invoke("open_target", { kind: "mic" }));
  for (const b of $("acts").children) b.addEventListener("click", () => runAct(b.dataset.act));
  $("finish").addEventListener("click", finish);
  document.addEventListener("keydown", (e) => {
    if (e.key === "Escape") return closeTask();
    if (e.target.tagName === "INPUT" || e.ctrlKey || e.altKey || e.metaKey) return;
    const i = "1234".indexOf(e.key);
    if (i >= 0 && e.key.length === 1) openTask(TASKS[i]);
  });
  onResult();
  render();
  document.body.dataset.ready = "1";
}

main().catch((e) => { $("say").textContent = String(e); });
