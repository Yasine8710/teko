// The bubble beside Pebble: the choice menu first, then the streamed answer. Keys are Orbit's:
// menu: arrows, Enter, 1-9, Esc; answer: Ctrl+Alt+C copy, V replace, D dismiss, S settings.
import { init, t, apply } from "../i18n.js";
import { createLangPicker } from "./langpicker.js";
import { createMenu } from "./menu.js";
import { renderMarkdown } from "./md.js";
import { applyFormat, toPlain, toHtml } from "./format.js";

const { invoke } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;

const $ = (id) => document.getElementById(id);
const bubble = $("bubble");
const ask = $("ask");
const answer = $("answer");
// What the status line says when an action that edits the text is done. Answers say nothing.
const DONE_STATUS = {
  fix: "status.fixed",
  rewrite: "status.rewritten",
  translate: "status.translated",
  simplify: "status.simplified",
};

let session = { selection: "", mode: "ask", actions: [] };
let runId = 0; // events for older runs are ignored
let current = null; // { id, action, kind, text }
let last = null; // the arguments of the last run, for Try again
let voiceId = null; // the transcription this bubble waits for
let autoClose = 0; // seconds of quiet after an answer before the bubble closes itself; 0 never
let closeTimer = null;
let typed = false; // once the user types, the action keys are letters again
let pending = null; // an action chosen with nothing selected: it runs on the text typed next
let menuPhase = false; // the choice menu is up and the card is not

const menu = createMenu({
  root: $("menu"),
  invoke,
  reduced: () => matchMedia("(prefers-reduced-motion: reduce)").matches,
  onPick: (id) => leaveMenu(id),
  onClose: () => close(),
  label: "Teko",
});

/** A selection that is one http(s) link. */
const fileLink = (text) => /^https?:\/\/\S+$/.test((text ?? "").trim());

function startMenu(s) {
  menuPhase = true;
  document.body.classList.add("menu-phase");
  document.activeElement?.blur?.();
  $("menu").focus();
  menu.open({
    style: s.menu_style,
    actions: [...s.actions, ...(s.finder ? [{ id: "finder" }] : []), ...(fileLink(s.selection) ? [{ id: "download" }] : []), { id: "screenshot" }, { id: "screentext" }],
    labelOf: (a) => a.label ?? t(`action.${a.id}`),
    askLabel: t("action.ask"),
  });
}

function showCard() {
  menuPhase = false;
  document.body.classList.remove("menu-phase");
  bubble.classList.remove("shown");
  fit().finally(() => requestAnimationFrame(() => bubble.classList.add("shown")));
}

/** The menu is done: the card takes the window and grows out where Pebble is, then the pick runs. */
function leaveMenu(id) {
  showCard();
  if (id === "finder") {
    invoke("finder_open").catch((e) => noticeText(String(e)));
    return;
  }
  if (id === "download") {
    invoke("brook_add", { url: session.selection.trim() }).then(close).catch((e) => noticeText(String(e)));
    return;
  }
  if (id === "screenshot" || id === "screentext") {
    invoke(id === "screenshot" ? "screen_shot" : "screen_pick").catch((e) => noticeText(String(e)));
    return;
  }
  // No selection: an action that works on text waits for the text to be typed or pasted.
  // A website, program or keys action (#258, #259) runs at once, with or without a selection.
  const view = session.actions.find((a) => a.id === id);
  const plain = view?.does && view.does !== "ai";
  if (session.mode === "ask" && id !== "ask" && !plain) {
    pending = view?.label ?? t(`action.${id}`);
    ask.placeholder = t("ask.placeholder_pending", { action: pending });
    ask.focus();
    return;
  }
  ask.focus();
  if (id !== "ask") run(id);
}

function setState(state, mood) {
  bubble.dataset.state = state;
  if (state !== "done") $("fmt-bar").hidden = true;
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

/** No Windows voice for the language that was read (#190): name it, offer Windows' speech page. */
function noVoice(lang) {
  const b = document.createElement("button");
  b.className = "btn primary";
  b.style.paddingInlineEnd = "12px";
  b.textContent = t("button.install_voice");
  b.addEventListener("click", () => invoke("open_target", { kind: "speech" }));
  notice("err.no_voice", "oops", b);
  let language = lang;
  try {
    language = new Intl.DisplayNames([document.documentElement.lang || "en"], { type: "language" }).of(lang) || lang;
  } catch {}
  $("notice-text").textContent = t("err.no_voice", { language });
}

function showNotice(code) {
  if (code === "no_key") notice("err.no_key", "oops", addKeyButton());
  else if (typeof code === "string" && code.startsWith("no_voice:")) noVoice(code.slice(9));
  else if (code === "shot_copied" || code === "shot_saved") notice(`err.${code}`, "ok");
  else if (code) notice(`err.${code}`);
  else notice(null);
}

function chip(a) {
  const b = document.createElement("button");
  b.className = "chip";
  b.dataset.id = a.id;
  b.dataset.key = a.key;
  const k = document.createElement("kbd");
  k.textContent = a.key.toUpperCase();
  const label = document.createElement("span");
  label.textContent = a.label ?? t(`action.${a.id}`);
  b.append(k, label);
  b.addEventListener("click", () => run(a.id));
  return b;
}

const picker = createLangPicker({
  onPick: (name) => {
    closeLangs();
    run("translate", undefined, name);
  },
  onCancel: () => closeLangs(),
});
$("lang-pop").append(picker.el);

function closeLangs() {
  $("lang-pop").hidden = true;
  document.querySelector(".chip.caret")?.setAttribute("aria-expanded", "false");
  ask.focus();
}

function caret() {
  const b = document.createElement("button");
  b.className = "chip caret";
  b.textContent = "▾";
  b.title = t("chip.translate_to");
  b.setAttribute("aria-label", t("chip.translate_to"));
  b.setAttribute("aria-expanded", "false");
  b.addEventListener("click", async () => {
    const open = $("lang-pop").hidden;
    $("lang-pop").hidden = !open;
    b.setAttribute("aria-expanded", String(open));
    if (open) await picker.open();
    else ask.focus();
  });
  return b;
}

/** In the Ask box (no selection): the tools that start somewhere else, like picking a screen area. */
function renderTools(on) {
  const box = $("tools");
  box.hidden = !on;
  box.replaceChildren();
  if (!on) return;
  const b = document.createElement("button");
  b.className = "chip";
  b.dataset.tool = "screen";
  const k = document.createElement("kbd");
  k.textContent = "Alt+S";
  const label = document.createElement("span");
  label.textContent = t("tool.screen");
  b.append(k, label);
  b.addEventListener("click", pickScreen);
  box.append(b);
}

function pickScreen() {
  invoke("screen_pick").catch((e) => noticeText(String(e)));
}

/** The best-fitting actions as chips; the rest sit behind "More". */
function renderChips(actions) {
  const primary = actions.filter((a) => a.primary).map(chip);
  const extra = actions.filter((a) => !a.primary).map(chip);
  $("chips").replaceChildren(...primary);
  $("more").replaceChildren(...extra);
  // Translate gets a caret: pick another language for this one translation.
  const tr = $("chips").querySelector('.chip[data-id="translate"]');
  if (tr) tr.after(caret());
  if (!extra.length) return;
  const more = document.createElement("button");
  more.className = "chip more-btn";
  more.setAttribute("aria-expanded", "false");
  more.textContent = t("chip.more");
  more.addEventListener("click", () => {
    const open = $("more").hidden;
    $("more").hidden = !open;
    more.setAttribute("aria-expanded", String(open));
  });
  $("chips").append(more);
}

function markChip(id) {
  for (const c of document.querySelectorAll(".chip[data-id]")) c.classList.toggle("on", c.dataset.id === id);
}

/** Resets the bubble for a new selection (or none: Ask mode). */
function open(s) {
  session = s;
  pending = null;
  current = null;
  typed = false;
  runId++;
  const text = s.mode === "text";
  bubble.dataset.mode = s.mode;
  session.actions ??= [];
  autoClose = s.auto_close ?? 0;
  bubble.classList.remove("can-replace");
  stopAutoClose();
  answer.classList.remove("collapsed");
  $("expand").hidden = true;
  renderChips(text ? session.actions : []);
  $("chips").hidden = !text;
  $("more").hidden = true;
  last = null;
  showYou(null);
  ask.value = "";
  ask.placeholder = t(text ? "ask.placeholder_text" : "ask.placeholder");
  answer.textContent = "";
  $("status").textContent = "";
  markChip(null);
  voiceId = s.voice ?? null;
  if (voiceId) {
    // A spoken question: wait for the transcript, then answer it like a typed one.
    $("status").textContent = t("status.transcribing");
    setState("streaming", "thinking");
  } else setState("idle", "idle");
  $("lang-pop").hidden = true;
  $("shot").hidden = !s.shot;
  if (s.shot) $("shot-img").src = s.shot;
  renderTools(s.mode === "ask" && !s.voice && !s.shot);
  showNotice(s.notice);
  bubble.classList.remove("shown");
  menuPhase = false;
  document.body.classList.remove("menu-phase");
  // The ring opens with or without a selection; with none it offers what needs no text.
  if (!s.voice && (text || (!s.shot && !s.notice))) return startMenu(s);
  requestAnimationFrame(() => bubble.classList.add("shown"));
  ask.focus();
}

/** The "before" half: the selection an action works on (`q` null), or what was asked. */
function showYou(q, label = "label.you_asked") {
  const sel = q === null;
  const text = sel ? (session.mode === "text" ? session.selection.trim() : "") : q.trim();
  $("you").hidden = !text;
  $("you-lbl").textContent = t(sel ? "label.your_text" : label);
  $("quote").textContent = text;
}

/** Shows the result as it streams: answers are markdown, edited text stays exactly as written. */
function showText(text) {
  const md = current?.kind === "answer";
  answer.classList.toggle("md", md);
  if (md) renderMarkdown(answer, text);
  else answer.textContent = text;
}

/** `shown` is what the "You asked" line shows when the question sent carries extra words. */
async function run(actionId, question, targetLang, followUp = false, shown) {
  const id = ++runId;
  stopAutoClose();
  last = [actionId, question, targetLang, followUp, shown];
  const view = session.actions.find((a) => a.id === actionId);
  current = { id, action: actionId, kind: view?.kind ?? "answer", text: "" };
  markChip(actionId);
  answer.textContent = "";
  answer.classList.remove("collapsed", "rich");
  $("expand").hidden = true;
  // With a selection the "before" is always your text (your question stays in the Ask box).
  if (session.mode === "text" || !(actionId === "ask" || actionId === "ask_picture")) showYou(null);
  else showYou(shown ?? question ?? "", shown !== undefined ? "label.your_text" : "label.you_asked");
  $("result-lbl").textContent = t(current.kind === "answer" ? "label.answer" : "label.result");
  $("used").hidden = true;
  $("status").textContent = t("status.thinking");
  notice(null);
  setState("streaming", "thinking");
  const action =
    actionId === "ask_picture"
      ? { kind: "ask_picture", question: question ?? "" }
      : actionId === "ask"
        ? { kind: followUp ? "follow_up" : "ask", question }
        : { kind: "run", id: actionId, ...(targetLang ? { target_lang: targetLang } : {}) };
  try {
    await invoke("run_action", { id, action });
  } catch (code) {
    if (id !== runId) return;
    current = null;
    $("status").textContent = "";
    markChip(null);
    setState("idle", "oops");
    showNotice(String(code));
  }
}

/** Your text with what was taken out struck through; the result with what came in. */
function renderDiff(segs) {
  const quote = $("quote");
  answer.classList.remove("md");
  answer.textContent = "";
  quote.textContent = "";
  for (const s of segs) {
    const mark = () => {
      const n = document.createElement(s.kind);
      n.textContent = s.text;
      return n;
    };
    if (s.kind === "del") quote.append(mark());
    else if (s.kind === "ins") answer.append(mark());
    else {
      quote.append(s.text);
      answer.append(s.text);
    }
  }
}

let usedMemories = null;
$("used-manage").addEventListener("click", () => invoke("open_settings"));
listen("ai://memories", ({ payload }) => {
  usedMemories = payload;
});

function showUsed(id) {
  const box = $("used");
  const items = usedMemories && usedMemories.id === id ? usedMemories.items : [];
  box.hidden = !items.length;
  box.open = false;
  if (!items.length) return;
  $("used-sum").textContent = items.length === 1 ? t("used.one") : t("used.many", { n: items.length });
  $("used-list").replaceChildren(
    ...items.map((x) => {
      const li = document.createElement("li");
      li.textContent = x;
      return li;
    }),
  );
}

function onDone({ id, text, diff, note }) {
  if (!current || id !== current.id) return;
  showUsed(id);
  current.text = text;
  if (diff) renderDiff(diff);
  else showText(text);
  const unchanged = diff && diff.every((s) => s.kind === "same");
  const key = unchanged ? "status.unchanged" : DONE_STATUS[current.action];
  // When the model asked for was busy, say which one answered instead.
  const said = key ? t(key) : "";
  $("status").textContent = note ? [said, t("status.fallback", { model: note })].filter(Boolean).join(" · ") : said;
  // Text read from the screen has no window to paste back into.
  const pasteable = session.mode === "text" && session.source !== "screen";
  $("replace").hidden = !(current.kind !== "answer" && pasteable) || unchanged;
  bubble.classList.toggle("can-replace", !$("replace").hidden);
  // One primary button: Replace when the result can go back into your app, else Copy.
  $("copy").classList.toggle("primary", $("replace").hidden);
  $("copy").textContent = t("button.copy");
  $("to-chat").hidden = false;
  ask.placeholder = t("ask.follow_up");
  setState("done", "happy");
  collapseIfLong();
  armAutoClose();
}

/** A long finished answer collapses to its first lines with a Show full answer button. */
function collapseIfLong() {
  const long = answer.scrollHeight > 150;
  answer.classList.toggle("collapsed", long);
  const b = $("expand");
  b.hidden = !long;
  b.textContent = t("button.show_full");
}

function toggleExpand() {
  const collapsed = answer.classList.toggle("collapsed");
  $("expand").textContent = t(collapsed ? "button.show_full" : "button.show_less");
}

/** Closes the bubble after `autoClose` quiet seconds; any key, pointer move or focus starts over. */
function armAutoClose() {
  stopAutoClose();
  if (!autoClose) return;
  closeTimer = setTimeout(() => {
    if (ask.value === "") close();
    else armAutoClose(); // they are typing a follow-up: keep waiting
  }, autoClose * 1000);
}

function stopAutoClose() {
  clearTimeout(closeTimer);
  closeTimer = null;
}

for (const ev of ["pointermove", "keydown", "focusin"]) {
  bubble.addEventListener(ev, () => {
    if (closeTimer) armAutoClose();
  });
}

/** What Copy and Replace hand over: formatting goes as HTML beside the plain text, for apps that take it. */
function clip() {
  if (current.formatted) return { text: toPlain(answer), html: toHtml(answer) };
  return current.kind === "answer" ? { text: current.text, html: toHtml(answer) } : { text: current.text };
}

function replace() {
  if (bubble.dataset.state !== "done" || $("replace").hidden) return;
  invoke("bubble_replace", current?.formatted ? clip() : {}).catch((code) => {
    if (String(code) === "copied") notice("msg.paste_failed", "ok");
    else noticeText(String(code));
  });
}

function copy() {
  if (!current) return;
  invoke("copy_text", clip())
    .then(() => ($("copy").textContent = t("button.copied")))
    .catch((e) => noticeText(String(e)));
}

// The formatting toolbar (#257): it shows over words selected in a finished result.
const FMT = [
  ["bold", "M7 5h6a3.5 3.5 0 010 7H7zM7 12h7a3.5 3.5 0 010 7H7z"],
  ["italic", "M14 5h-4M14 19h-4M14 5l-4 14"],
  ["list", "M9 6h11M9 12h11M9 18h11M4 6h.01M4 12h.01M4 18h.01"],
  ["heading", "M5 5v14M15 5v14M5 12h10M19 10l2-1v10"],
  ["clear", "M5 5l14 14M14 5h5v5M10 19H5v-5"],
];
const fmtBar = $("fmt-bar");

function placeFmtBar() {
  const sel = getSelection();
  const r = sel.rangeCount ? sel.getRangeAt(0) : null;
  if (bubble.dataset.state !== "done" || !current || !r || r.collapsed || !answer.contains(r.commonAncestorContainer))
    return void (fmtBar.hidden = true);
  if (!fmtBar.childElementCount) {
    fmtBar.setAttribute("aria-label", t("fmt.bar"));
    fmtBar.replaceChildren(
      ...FMT.map(([k, d]) => {
        const b = document.createElement("button");
        b.type = "button";
        b.dataset.fmt = k;
        b.title = t(`fmt.${k}`);
        b.setAttribute("aria-label", b.title);
        const svg = document.createElementNS("http://www.w3.org/2000/svg", "svg");
        svg.setAttribute("viewBox", "0 0 24 24");
        svg.setAttribute("aria-hidden", "true");
        const path = document.createElementNS("http://www.w3.org/2000/svg", "path");
        path.setAttribute("d", d);
        svg.append(path);
        b.append(svg);
        return b;
      }),
    );
  }
  fmtBar.hidden = false;
  const box = $("result").getBoundingClientRect();
  const s = r.getBoundingClientRect();
  const [w, h] = [fmtBar.offsetWidth, fmtBar.offsetHeight];
  const x = Math.min(Math.max(s.left + s.width / 2 - w / 2, 4), innerWidth - w - 4);
  const y = s.top - h - 6 >= 4 ? s.top - h - 6 : s.bottom + 6;
  fmtBar.style.left = `${x - box.left}px`;
  fmtBar.style.top = `${y - box.top}px`;
}

document.addEventListener("selectionchange", placeFmtBar);
answer.addEventListener("scroll", () => (fmtBar.hidden = true));
fmtBar.addEventListener("pointerdown", (e) => e.preventDefault()); // keeps the selection
fmtBar.addEventListener("click", (e) => {
  const kind = e.target.closest("button")?.dataset.fmt;
  if (!kind || !current || !applyFormat(answer, kind)) return;
  current.formatted = true;
  $("copy").textContent = t("button.copy");
  placeFmtBar();
});

function copyChord() {
  if (bubble.dataset.state === "done") copy();
}

/** Orbit: Ctrl+Alt+S opens Settings when the notice offers the fix. */
function settingsChord() {
  if ($("notice").querySelector("button")) invoke("open_settings");
}

function close() {
  runId++;
  current = null;
  invoke("bubble_close");
}

document.addEventListener("keydown", (e) => {
  if (menuPhase) {
    if (menu.key(e)) e.preventDefault();
    else if (e.key === "Escape" || (e.ctrlKey && e.altKey && e.code === "KeyD")) {
      e.preventDefault();
      close();
    }
    return;
  }
  if (e.target.closest?.(".langpick")) return; // the language box handles its own keys
  if (e.key === "Escape") {
    e.preventDefault();
    if (e.repeat) return; // holding Esc must not close the bubble
    // Esc order: stop voice (a spoken request still being written down), then speech, then empty a
    // follow-up you started typing, then close.
    const field = e.target;
    if (voiceId) {
      voiceId = null;
      $("status").textContent = "";
      setState("idle", "idle");
      return;
    }
    invoke("stop_speech")
      .then((stopped) => {
        if (stopped) return;
        if (field === ask && ask.value !== "") {
          ask.value = "";
          typed = false;
          return;
        }
        close();
      })
      .catch((err) => noticeText(String(err)));
    return;
  }
  if (e.ctrlKey && e.altKey && !e.metaKey && !e.shiftKey) {
    // Orbit's answer-box chords, by physical key so AltGr layouts work.
    const chord = { KeyC: copyChord, KeyV: replace, KeyD: close, KeyS: settingsChord }[e.code];
    if (chord) {
      e.preventDefault();
      return chord();
    }
  }
  if (e.key === "Tab") return e.preventDefault(), replace();
  if (e.target === ask && e.key === "Enter") {
    e.preventDefault();
    const q = ask.value.trim();
    if (q) run("ask", pending ? `${pending} this text:

${q}` : q, undefined, bubble.dataset.state === "done", pending ? q : undefined);
    return;
  }
  // Alt+S in the Ask box (a bare S would fire while you start typing a question).
  if (e.altKey && !e.ctrlKey && !e.metaKey && e.key.toLowerCase() === "s" && !$("tools").hidden) {
    e.preventDefault();
    return pickScreen();
  }
  const plain = !e.ctrlKey && !e.altKey && !e.metaKey && e.key.length === 1;
  // Only the chips you can see have keys: the rest would fire while you start typing a question.
  const shown = (a) => a.primary || !$("more").hidden;
  const action = session.mode === "text" ? session.actions.find((a) => shown(a) && a.key === e.key.toLowerCase()) : null;
  if (plain && action && !typed && ask.value === "") {
    e.preventDefault();
    run(action.id);
  } else if (plain) {
    typed = true;
  }
});
ask.addEventListener("input", () => (typed = ask.value !== ""));

$("replace").addEventListener("click", replace);
$("copy").addEventListener("click", copy);
$("expand").addEventListener("click", toggleExpand);
$("retry").addEventListener("click", () => last && bubble.dataset.state === "done" && run(...last));
$("ask-picture").addEventListener("click", () => run("ask_picture", ask.value.trim()));
$("to-chat").addEventListener("click", () => invoke("continue_in_chat").catch((e) => noticeText(String(e))));

// The window is sized to the bubble (plus the shadow padding around it). While the menu is up the
// window belongs to the menu, so the card's size is ignored.
function fit() {
  if (menuPhase) return Promise.resolve();
  const r = bubble.getBoundingClientRect();
  const cs = getComputedStyle(document.body);
  const w = r.width + parseFloat(cs.paddingLeft) + parseFloat(cs.paddingRight);
  const h = r.height + parseFloat(cs.paddingTop) + parseFloat(cs.paddingBottom);
  return invoke("bubble_resize", { w, h })
    .then((p) => {
      bubble.classList.toggle("flip-x", !!p?.flip_x);
      bubble.classList.toggle("flip-y", !!p?.flip_y);
    })
    .catch(() => {});
}
new ResizeObserver(fit).observe(bubble);

listen("ai://delta", ({ payload }) => {
  if (!current || payload.id !== current.id) return;
  current.text += payload.text;
  showText(current.text);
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
  // "What is on my screen": pick an area first; the picture is only sent after a click there.
  if (payload.action === "screentext") {
    invoke("screen_pick").catch((e) => noticeText(String(e)));
    return;
  }
  // A spoken "fix this" with a selection runs the built-in action (unless the user hid it).
  const direct = payload.action && session.actions.some((a) => a.id === payload.action);
  if (direct) run(payload.action);
  else run("ask", payload.text);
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
