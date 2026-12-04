// First run: hello, language, AI key, microphone, a 3-task practice on sample text, a short tour
// of the main shortcuts (#130), done.
// The practice talks to the AI directly. It never reads or pastes into another app.
import { init, t, apply } from "../i18n.js";

const { invoke } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;
const $ = (id) => document.getElementById(id);

const STEPS = ["hello", "lang", "key", "mic", "practice", "tour", "done"];
// The tour: each main feature with the person's own shortcut; Try opens the safe ones.
const TOUR = [
  { id: "voice", key: "command_shortcut", kumo: "thinking" },
  { id: "menu", key: "shortcut", kumo: "idle" },
  { id: "find", key: "find_shortcut", kumo: "happy", open: "finder_open" },
  { id: "chat", key: "chat_shortcut", kumo: "happy" },
];
let stop = 0;
const SAMPLE = "Our meeting is moved to thursday becuase the client cant come on monday.";
// Shown, marked as an example, when there is no key yet.
const EXAMPLES = {
  fix: "Our meeting is moved to Thursday because the client can't come on Monday.",
  rewrite: "The client can't make it on Monday, so we've moved our meeting to Thursday.",
  ask: "“Moved” means the meeting was changed to a different day. Here it is now on Thursday.",
};
const TASKS = [
  { id: "fix", action: () => ({ kind: "run", id: "fix" }), button: "action.fix" },
  { id: "rewrite", action: () => ({ kind: "run", id: "rewrite" }), button: "action.rewrite" },
  { id: "ask", action: (q) => ({ kind: "ask", question: q }), button: "ask.send" },
];

let cur = null; // settings in force
let step = 0;
let task = 0;
let runId = 0;

function show(n) {
  step = n;
  for (const s of document.querySelectorAll(".step")) s.hidden = Number(s.dataset.step) !== n;
  [...$("dots").children].forEach((d, i) => d.classList.toggle("on", i === n));
  if (STEPS[n] === "practice") startPractice();
  if (STEPS[n] === "tour") {
    stop = 0;
    setStop();
  }
  if (STEPS[n] === "done") $("done-body").textContent = t("ob.done.body", { shortcut: cur.shortcut });
  document.querySelector(`[data-step="${n}"] .btn.primary`)?.focus();
}

function setStop() {
  const s = TOUR[stop];
  $("tour-count").textContent = t("ob.practice.count", { n: stop + 1, total: TOUR.length });
  $("tour-kumo").src = `pebble/${s.kumo}.svg`;
  $("tour-title").textContent = t(`ob.tour.${s.id}`);
  $("tour-body").textContent = t(`ob.tour.${s.id}.body`, { keys: cur[s.key] ?? "" });
  $("tour-keys").replaceChildren(...String(cur[s.key] ?? "").split("+").filter(Boolean).map((k) => {
    const kbd = document.createElement("kbd");
    kbd.textContent = k;
    return kbd;
  }));
  $("tour-try").hidden = !s.open;
  $("tour-next").focus();
}

function say(id, text, kind = "") {
  const m = $(id);
  m.textContent = text;
  m.className = `msg ${kind}`;
}

async function relabel() {
  await init(cur.ui_lang);
  apply();
  // The practice button's label depends on the task.
  if (STEPS[step] === "practice") $("task-run").textContent = t(TASKS[task].button);
}

async function pickLanguage(code) {
  try {
    const base = await invoke("get_settings");
    cur = await invoke("save_settings", { new: { ...base, ui_lang: code } });
  } catch (e) {
    return say("lang-msg", String(e), "oops");
  }
  markLang();
  await relabel();
}

function markLang() {
  for (const b of $("langs").children) b.setAttribute("aria-pressed", String(b.dataset.lang === cur.ui_lang));
}

async function saveKey() {
  const key = $("key").value.trim();
  if (!key) return;
  $("key-save").disabled = true;
  say("key-msg", t("msg.checking"));
  try {
    await invoke("validate_key", { provider: "gemini", key });
    // The wizard sets up the free Gemini key; a different provider is chosen in Settings.
    if (cur.provider !== "gemini") {
      const base = await invoke("get_settings");
      cur = await invoke("save_settings", { new: { ...base, provider: "gemini", model: "" } });
    }
    $("key").value = "";
    say("key-msg", t("msg.key_saved"), "ok");
    setTimeout(() => step === 2 && show(3), 700);
  } catch (e) {
    say("key-msg", String(e), "oops");
  } finally {
    $("key-save").disabled = false;
  }
}

async function testMic() {
  say("mic-msg", t("msg.checking"));
  $("mic-open").hidden = true;
  let r;
  try {
    r = await invoke("check_pc", { name: "mic" });
  } catch (e) {
    r = { ok: false, detail: String(e) };
  }
  if (r.ok) {
    say("mic-msg", t("ob.mic.ok"), "ok");
    $("mic-skip").textContent = t("ob.next");
  } else {
    say("mic-msg", t("ob.mic.fail"), "oops");
    $("mic-open").hidden = false;
  }
}

function render(el, text, diff) {
  el.replaceChildren();
  if (!diff) return void (el.textContent = text);
  for (const seg of diff) {
    const node = seg.kind === "same" ? document.createTextNode(seg.text) : document.createElement(seg.kind);
    if (seg.kind !== "same") node.textContent = seg.text;
    el.append(node);
  }
}

function startPractice() {
  task = 0;
  setTask();
}

function setTask() {
  const tk = TASKS[task];
  $("task-count").textContent = t("ob.practice.count", { n: task + 1, total: TASKS.length });
  $("sample").textContent = SAMPLE;
  $("question").hidden = tk.id !== "ask";
  $("question").value = "";
  $("result").replaceChildren();
  $("example").hidden = true;
  $("task-run").textContent = t(tk.button);
  $("task-run").disabled = false;
  $("task-next").hidden = true;
  say("practice-msg", t(`ob.task.${tk.id}`));
  if (tk.id === "ask") $("question").focus();
}

function taskDone() {
  $("task-run").disabled = false;
  $("task-next").hidden = false;
  $("task-next").focus();
}

async function runTask() {
  const tk = TASKS[task];
  const question = $("question").value.trim();
  if (tk.id === "ask" && !question) return say("practice-msg", t("err.empty"), "oops");
  const id = ++runId;
  $("task-run").disabled = true;
  $("result").replaceChildren();
  $("example").hidden = true;
  say("practice-msg", t("status.thinking"));
  try {
    await invoke("practice_run", { id, action: tk.action(question), text: tk.id === "ask" ? EXAMPLES.fix : SAMPLE });
  } catch (code) {
    if (code === "no_key") {
      // No key yet: show what Teko would do, marked as an example, so the practice still teaches.
      render($("result"), EXAMPLES[tk.id], null);
      $("example").hidden = false;
      say("practice-msg", "");
      return taskDone();
    }
    $("task-run").disabled = false;
    say("practice-msg", t(code === "empty" ? "err.empty" : "err.generic"), "oops");
  }
}

function onResult() {
  listen("practice://delta", ({ payload }) => {
    if (payload.id !== runId) return;
    $("result").textContent += payload.text;
  });
  listen("practice://done", ({ payload }) => {
    if (payload.id !== runId) return;
    render($("result"), payload.text, payload.diff);
    say("practice-msg", "");
    taskDone();
  });
  listen("practice://error", ({ payload }) => {
    if (payload.id !== runId) return;
    $("task-run").disabled = false;
    say("practice-msg", payload.message, "oops");
  });
}

async function finish() {
  $("finish").disabled = true;
  try {
    await invoke("finish_onboarding");
  } catch (e) {
    $("finish").disabled = false;
    say("practice-msg", String(e), "oops");
  }
}

async function main() {
  cur = await invoke("get_settings");
  $("dots").replaceChildren(...STEPS.map(() => document.createElement("i")));
  await relabel();
  markLang();
  for (const b of document.querySelectorAll("[data-next]")) b.addEventListener("click", () => show(step + 1));
  for (const b of $("langs").children) b.addEventListener("click", () => pickLanguage(b.dataset.lang));
  $("get-key").addEventListener("click", () => invoke("open_target", { kind: "aistudio" }));
  $("key-save").addEventListener("click", saveKey);
  $("key").addEventListener("keydown", (e) => e.key === "Enter" && saveKey());
  $("mic-test").addEventListener("click", testMic);
  $("mic-open").addEventListener("click", () => invoke("open_target", { kind: "mic" }));
  $("task-run").addEventListener("click", runTask);
  $("question").addEventListener("keydown", (e) => e.key === "Enter" && runTask());
  $("task-next").addEventListener("click", () => {
    if (task + 1 < TASKS.length) {
      task += 1;
      setTask();
    } else {
      show(STEPS.indexOf("tour"));
    }
  });
  $("tour-next").addEventListener("click", () => {
    if (stop + 1 < TOUR.length) {
      stop += 1;
      setStop();
    } else {
      show(STEPS.indexOf("done"));
    }
  });
  $("tour-skip").addEventListener("click", () => show(STEPS.indexOf("done")));
  $("tour-try").addEventListener("click", () => TOUR[stop].open && invoke(TOUR[stop].open).catch(() => {}));
  $("finish").addEventListener("click", finish);
  onResult();
  show(0);
  document.body.dataset.ready = "1";
}

main().catch((e) => say("key-msg", String(e), "oops"));
