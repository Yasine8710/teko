// Settings window: five tabs, every change saves at once, "Check my PC" runs the self-tests.
import { init, t, apply } from "../i18n.js";
import { createLangPicker } from "./langpicker.js";
import { watchNames } from "./a11y.js";
import { typeOut } from "./typeout.js";
import { ALWAYS, BUILT_INS, DEFAULT_RING, MAX_RING, icon } from "./dropicons.js";

const { invoke } = window.__TAURI__.core;
const $ = (id) => document.getElementById(id);

const CHECKS = ["capture", "ocr", "mic", "speaker", "search", "provider", "internet"];
const SHORTCUTS = ["shortcut", "chat_shortcut", "speak_shortcut", "translate_shortcut", "command_shortcut", "find_shortcut", "brook_shortcut", "dictate_shortcut", "highlight_shortcut"];
const MODIFIER_CODES = /^(Control|Shift|Alt|Meta)(Left|Right)$/;

let cur = null; // the settings in force
let busy = false;

function say(text, kind = "") {
  const m = $("msg");
  m.textContent = text;
  m.className = `msg ${kind}`;
}

function fill() {
  for (const field of SHORTCUTS) $(field).textContent = cur[field];
  $("lang").value = cur.ui_lang;
  for (const b of document.querySelectorAll("#theme [data-theme]")) {
    const on = b.dataset.theme === (cur.theme ?? "system");
    b.classList.toggle("primary", on);
    b.setAttribute("aria-pressed", String(on));
  }
  $("tone").value = cur.rewrite_tone;
  $("autoclose").value = String(cur.auto_close_secs);
  $("target").textContent = cur.translate_target || t("lang.auto");
  $("mic").value = cur.mic;
  $("voice_input").value = cur.voice_input ?? "provider";
  $("tts_voice").value = cur.tts_voice ?? "";
  $("tts_speed").value = cur.tts_speed ?? 1;
  $("tts-speed-value").textContent = t("set.tts_speed.value", { speed: cur.tts_speed ?? 1 });
  $("read_answers").checked = cur.read_answers ?? false;
  $("provider_fallback").checked = cur.provider_fallback ?? true;
  $("read_along").checked = cur.read_along ?? true;
  $("guide_enabled").checked = cur.guide_enabled ?? true;
  $("guide_voice").checked = cur.guide_voice ?? false;
  for (const b of document.querySelectorAll("#guide_mode [data-mode]")) {
    const on = b.dataset.mode === (cur.guide_mode ?? "ask");
    b.classList.toggle("primary", on);
    b.setAttribute("aria-pressed", String(on));
  }
  for (const b of document.querySelectorAll("#guide_style [data-style]")) {
    const on = b.dataset.style === (cur.guide_style ?? "comet");
    b.classList.toggle("primary", on);
    b.setAttribute("aria-pressed", String(on));
  }
  for (const b of document.querySelectorAll("#guide_text [data-text]")) {
    const on = b.dataset.text === (cur.guide_text ?? "stream");
    b.classList.toggle("primary", on);
    b.setAttribute("aria-pressed", String(on));
  }
  // once: a re-render after a save must not wipe the preview while it writes itself in
  if (!$("guide_text_demo").hasChildNodes()) $("guide_text_demo").textContent = t("guide_text.demo");
  $("provider").value = cur.provider;
  $("show").checked = cur.show_pebble;
  $("crash").checked = cur.crash_reports;
  $("dock").value = cur.dock;
  $("menu_style").value = cur.menu_style ?? "ring";
  $("highlight_mouse").value = cur.highlight_mouse ?? "off";
  fillLife();
  fillMascots();
  fillDrop();
  fillConvo();
  $("voice_engine").value = cur.voice_engine ?? "provider";
  $("sfx_enabled").checked = cur.sfx_enabled ?? true;
  $("command_enabled").checked = cur.command_enabled ?? true;
  $("find_enabled").checked = cur.find_enabled ?? true;
  $("dictate_enabled").checked = cur.dictate_enabled ?? true;
  $("memory_enabled").checked = cur.memory_enabled ?? true;
  renderActions();
  $("screenshot_save").checked = cur.screenshot_save ?? false;
  $("brook_folder").value = cur.brook_folder ?? "";
  $("brook_connections").value = cur.brook_connections ?? 8;
  $("brook-connections-value").textContent = String(cur.brook_connections ?? 8);
  $("brook_limit_kbps").value = String(cur.brook_limit_kbps ?? 0);
  $("brook_night_at").value = cur.brook_night_at ?? "01:00";
  $("usage_daily_limit").value = String(cur.usage_daily_limit ?? 0);
  $("clip_history").checked = cur.clip_history ?? false;
  $("brook_watch_clipboard").checked = cur.brook_watch_clipboard ?? false;
  $("sfx_volume").value = cur.sfx_volume ?? 60;
  $("sfx-volume-value").textContent = `${cur.sfx_volume ?? 60}%`;
}

const escHTML = (s) => String(s).replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" })[c]);

/** Per-contact rules (#123): "app|name" in convo_always / convo_never / convo_draft_for (#145). */
const RULE_FIELD = { always: "convo_always", never: "convo_never", draft: "convo_draft_for" };
const RULE_LABEL = { always: "set.convo.always", never: "set.convo.never", draft: "set.convo.draft_one" };
function renderRules() {
  const box = $("rule-list");
  const rules = [
    ...(cur.convo_always ?? []).map((k) => [k, "always"]),
    ...(cur.convo_never ?? []).map((k) => [k, "never"]),
    ...(cur.convo_draft_for ?? []).map((k) => [k, "draft"]),
  ];
  box.replaceChildren();
  if (!rules.length) {
    const row = document.createElement("div");
    row.className = "row";
    const help = document.createElement("div");
    help.className = "help";
    help.textContent = t("set.convo.rule_none");
    row.append(help);
    box.append(row);
    return;
  }
  for (const [key, kind] of rules) {
    const [app, name] = key.split("|");
    const row = document.createElement("div");
    row.className = "row rule";
    const text = document.createElement("div");
    const label = document.createElement("div");
    label.className = "label";
    label.textContent = name;
    const help = document.createElement("div");
    help.className = "help";
    help.textContent = `${CONVO_APPS.find(([id]) => id === app)?.[1] ?? app} \u00b7 ${t(RULE_LABEL[kind])}`;
    text.append(label, help);
    const ctl = document.createElement("div");
    ctl.className = "ctl";
    const del = document.createElement("button");
    del.className = "btn rule-delete";
    del.textContent = t("memory.delete");
    del.setAttribute("aria-label", `${t("memory.delete")}: ${name}`);
    del.addEventListener("click", () => {
      const field = RULE_FIELD[kind];
      save({ [field]: (cur[field] ?? []).filter((k) => k !== key) });
    });
    ctl.append(del);
    row.append(text, ctl);
    box.append(row);
  }
}

/** Per-contact styles (#147): { key: "app|name", style } in convo_person_styles. */
function renderPersonStyles() {
  const box = $("pstyle-list");
  box.replaceChildren();
  for (const p of cur.convo_person_styles ?? []) {
    const [app, name] = p.key.split("|");
    const row = document.createElement("div");
    row.className = "row pstyle";
    const text = document.createElement("div");
    const label = document.createElement("div");
    label.className = "label";
    label.textContent = `${name} \u00b7 ${CONVO_APPS.find(([id]) => id === app)?.[1] ?? app}`;
    const help = document.createElement("div");
    help.className = "help";
    help.textContent = p.style;
    text.append(label, help);
    const ctl = document.createElement("div");
    ctl.className = "ctl";
    const del = document.createElement("button");
    del.className = "btn pstyle-delete";
    del.textContent = t("memory.delete");
    del.setAttribute("aria-label", `${t("memory.delete")}: ${name}`);
    del.addEventListener("click", () => save({ convo_person_styles: (cur.convo_person_styles ?? []).filter((x) => x.key !== p.key) }));
    ctl.append(del);
    row.append(text, ctl);
    box.append(row);
  }
}

function addPersonStyle() {
  const name = $("pstyle-name").value.trim().toLowerCase().replace(/\s+/g, " ");
  const style = $("pstyle-style").value.trim();
  if (!name || !style) return;
  const key = `${$("pstyle-app").value}|${name}`;
  $("pstyle-name").value = "";
  $("pstyle-style").value = "";
  save({ convo_person_styles: [...(cur.convo_person_styles ?? []).filter((x) => x.key !== key), { key, style }] });
}

function addRule() {
  const name = $("rule-name").value.trim().toLowerCase().replace(/\s+/g, " ");
  if (!name) return;
  const key = `${$("rule-app").value}|${name}`;
  // One rule per person: adding one replaces the others.
  const next = Object.fromEntries(Object.values(RULE_FIELD).map((f) => [f, (cur[f] ?? []).filter((k) => k !== key)]));
  next[RULE_FIELD[$("rule-kind").value]].push(key);
  $("rule-name").value = "";
  save(next);
}

/** The chat apps of Settings > Conversations, in teko_core::convo::APPS order. */
const CONVO_APPS = [["whatsapp", "WhatsApp"], ["instagram", "Instagram"], ["messenger", "Messenger"], ["telegram", "Telegram"]];

/** Settings > Conversations: the switch, the apps, how Teko writes. The phone part is tgStatus. */
function fillConvo() {
  const on = cur.convo_enabled ?? false;
  $("convo_enabled").checked = on;
  for (const e of document.querySelectorAll(".convo-more")) e.hidden = !on;
  const apps = cur.convo_apps ?? [];
  $("convo-apps").innerHTML = CONVO_APPS.map(([id, name]) =>
    `<div class="row"><div><label class="label" for="convo-app-${id}">${name}</label>${id === "instagram" || id === "messenger" ? `<div class="help">${escHTML(t("set.convo.strict"))}</div>` : ""}</div><div class="ctl"><button class="btn" data-convo-sign="${id}"${apps.includes(id) ? "" : " hidden"}>${escHTML(t("set.convo.signin"))}</button><input type="checkbox" id="convo-app-${id}" data-convo-app="${id}"${apps.includes(id) ? " checked" : ""}></div></div>`
  ).join("");
  if (document.activeElement !== $("convo_style")) $("convo_style").value = cur.convo_style ?? "";
  $("convo_note").checked = cur.convo_note ?? true;
  if (document.activeElement !== $("convo_note_text")) $("convo_note_text").value = cur.convo_note_text ?? "";
  $("convo_note_text").disabled = !$("convo_note").checked;
  $("convo_draft").checked = cur.convo_draft ?? false;
  $("convo_media").checked = cur.convo_media ?? true;
  for (const k of ["convo_auto_from", "convo_auto_to", "convo_digest_at"]) {
    if (document.activeElement !== $(k)) $(k).value = cur[k] ?? "";
  }
  for (const id of ["rule-app", "pstyle-app"]) {
    if (!$(id).options.length) $(id).replaceChildren(...CONVO_APPS.map(([a, name]) => new Option(name, a)));
  }
  renderRules();
  renderPersonStyles();
}

/** The calendar (#149): linked or not; the address itself is never shown again. */
async function calStatus() {
  const on = await invoke("cal_status").catch(() => false);
  $("cal-forget").hidden = !on;
  $("cal-state").textContent = `\u00b7 ${t(on ? "set.convo.cal.linked" : "set.convo.cal.unlinked")}`;
}

/** The phone: whether a bot is linked and the person's chat paired. */
async function tgStatus() {
  const st = (await invoke("tg_status").catch(() => null)) ?? { linked: false, bot: "", paired: false, code: "" };
  $("tg-forget").hidden = !st.linked;
  $("tg-pair-row").hidden = !st.linked;
  $("tg-state").textContent = st.paired ? t("set.convo.tg.paired") : t("set.convo.tg.unpaired");
  $("tg-pair").textContent = st.paired ? t("set.convo.tg.paired.help") : t("set.convo.tg.pair", { code: st.code, bot: st.bot ? `@${st.bot}` : t("set.convo.tg.yourbot") });
  $("tg-test").disabled = !st.paired;
  return st;
}

/** Waits for the /start on the phone while Conversations is open. */
let tgWatch = null;
function watchPairing() {
  clearInterval(tgWatch);
  tgWatch = setInterval(async () => {
    if (tab !== "convo") return clearInterval(tgWatch);
    const st = await tgStatus();
    if (!st.linked || st.paired) clearInterval(tgWatch);
  }, 2000);
}

/** Settings > Kumo > Drop files on Kumo: the switch, the catch and the ring's seats. */
function fillDrop() {
  const on = cur.pebble_drop ?? false;
  $("pebble_drop").checked = on;
  for (const r of document.querySelectorAll(".drop-more")) r.hidden = !on;
  $("pebble_drop_catch").value = cur.pebble_drop_catch === "inhale" ? "inhale" : "mist";
  fillSeats();
}

// ---------- the ring's seats ----------
// The ring has MAX_RING seats in ring order. A seat holds a built-in or one of the person's own
// actions (Ask AI or Open with, ids own1..own6). Moving, adding and removing save at once; a
// seat's fields save with Save. Removing an own action deletes it. There is never a seventh.

let seat = 0; // the seat whose editor is open
let adding = false; // the add picker is open
let draft = null; // a new own action not saved yet: { id, name, kind, prompt, program }
let asking = false; // the remove / delete confirmation is showing
let resetArmed = false;

const ringNow = () => [...(cur.pebble_drop_actions ?? DEFAULT_RING)];
const ownList = () => [...(cur.pebble_drop_own ?? [])];
const ownAt = (id) => ownList().find((o) => o.id === id);
const seatName = (id) => ownAt(id)?.name || cur.pebble_drop_names?.[id] || t(`drop.a.${id}`);
/** What sits in each seat: the saved ring, then a draft being made. */
const seated = () => [...ringNow(), ...(draft && !ringNow().includes(draft.id) ? [draft.id] : [])];

function nextOwnId() {
  const used = new Set([...ownList().map((o) => o.id), draft?.id]);
  for (let n = 1; n <= MAX_RING; n++) if (!used.has(`own${n}`)) return `own${n}`;
  return null;
}

function fillSeats() {
  const ids = seated();
  const meter = $("drop-meter");
  meter.innerHTML = Array.from({ length: MAX_RING }, (_, i) => `<i class="${i < ids.length ? "on" : ""}"></i>`).join("") + `<span>&nbsp;${escHTML(t("set.drop_seats.count", { n: ids.length, max: MAX_RING }))}</span>`;
  if (seat >= ids.length) seat = Math.max(0, ids.length - 1);
  if (!ids.length) adding = true;
  $("drop-seats").innerHTML = Array.from({ length: MAX_RING }, (_, i) => {
    const id = ids[i];
    if (id === undefined) {
      const next = i === ids.length;
      return `<button class="seat free" type="button" data-free="${i}" aria-pressed="${next && adding}"${next ? "" : " disabled tabindex=\"-1\""} aria-label="${escHTML(next ? t("set.drop_add") : t("set.drop_free"))}"><span class="dot">${next ? icon("plus") : ""}</span><span class="nm">${escHTML(next ? t("set.drop_add") : t("set.drop_free"))}</span></button>`;
    }
    const o = draft?.id === id ? draft : ownAt(id);
    const name = draft?.id === id ? draft.name || t("set.drop_new") : seatName(id);
    return `<button class="seat${id === "shred" ? " red" : ""}" type="button" draggable="${draft?.id === id ? "false" : "true"}" data-seat="${i}" aria-pressed="${!adding && i === seat}"><span class="dot">${icon(id, o?.kind)}</span><span class="nm">${escHTML(name)}</span>${o ? `<span class="own">${escHTML(t("set.drop_yours"))}</span>` : ""}</button>`;
  }).join("");
  $("drop-reset").textContent = resetArmed ? t("set.drop_reset.sure") : t("set.drop_reset");
  fillPanel();
}

function fillPanel() {
  const p = $("drop-panel");
  const ids = seated();
  if (adding) {
    if (ids.length >= MAX_RING) {
      adding = false;
      return fillPanel();
    }
    const free = BUILT_INS.filter((b) => !ids.includes(b));
    const left = MAX_RING - ids.length;
    p.innerHTML = `<h3>${escHTML(t("set.drop_add_to", { n: ids.length + 1 }))}</h3><p class="sub">${escHTML(t("set.drop_seats.free", { n: left }))}</p>
      <div class="pickgrid">${free.map((b) => `<button type="button" data-add="${b}"><span class="pi">${icon(b)}</span>${escHTML(seatName(b))}</button>`).join("")}
      <button type="button" class="new" data-new="ai"><span class="pi">${icon("", "ai")}</span>${escHTML(t("set.drop_new_ai"))}</button>
      <button type="button" class="new" data-new="open"><span class="pi">${icon("", "open")}</span>${escHTML(t("set.drop_new_open"))}</button></div>`;
    return;
  }
  const id = ids[seat];
  if (id === undefined) {
    p.innerHTML = "";
    return;
  }
  const built = BUILT_INS.includes(id);
  const o = draft?.id === id ? draft : ownAt(id);
  let body = `<label class="f" for="seat-name">${escHTML(t("set.drop_name"))}</label><input type="text" id="seat-name" maxlength="24" value="${escHTML(built ? (cur.pebble_drop_names?.[id] ?? "") : o.name)}" placeholder="${escHTML(built ? t(`drop.a.${id}`) : t(o.kind === "open" ? "set.drop_name.open_ph" : "set.drop_name.ai_ph"))}">`;
  if (id === "shred") {
    const opts = [0, 3, 5, 10].map((n) => `<option value="${n}"${(cur.pebble_drop_undo ?? 5) === n ? " selected" : ""}>${escHTML(n ? t("set.drop_undo.secs", { n }) : t("set.drop_undo.off"))}</option>`).join("");
    body += `<label class="f" for="pebble_drop_undo">${escHTML(t("set.drop_undo"))}</label><select id="pebble_drop_undo">${opts}</select><div class="hint">${escHTML(t("set.drop_undo.help"))}</div>`;
  }
  if (id === "tidy") body += `<label class="f" for="seat-tidy">${escHTML(t("set.drop_tidy_to"))}</label><input type="text" id="seat-tidy" value="${escHTML(cur.pebble_drop_tidy_to ?? "")}" placeholder="${escHTML(t("set.drop_tidy_to.ph"))}"><div class="hint">${escHTML(t("set.drop_tidy_to.help"))}</div>`;
  if (o) {
    body += `<label class="f">${escHTML(t("set.drop_what"))}</label><div class="kind" role="group"><button type="button" data-kind="ai" aria-pressed="${o.kind === "ai"}">${escHTML(t("set.drop_kind.ai"))}</button><button type="button" data-kind="open" aria-pressed="${o.kind === "open"}">${escHTML(t("set.drop_kind.open"))}</button></div>`;
    body += o.kind === "ai"
      ? `<label class="f" for="seat-prompt">${escHTML(t("set.drop_prompt"))}</label><textarea id="seat-prompt" maxlength="2000" placeholder="${escHTML(t("set.drop_prompt.ph"))}">${escHTML(o.prompt)}</textarea><div class="hint">${escHTML(t("set.drop_prompt.help"))}</div>`
      : `<label class="f" for="seat-program">${escHTML(t("set.drop_program"))}</label><input type="text" id="seat-program" maxlength="260" value="${escHTML(o.program)}" placeholder="${escHTML(t("set.drop_program.ph"))}"><div class="hint">${escHTML(t("set.drop_program.help"))}</div>`;
  }
  const saved = !draft || draft.id !== id;
  const what = built ? t(`set.drop_about.${id}`) : t("set.drop_about.own");
  const renamed = built && cur.pebble_drop_names?.[id];
  const ask = asking ? `<div class="confirm">${escHTML(built ? t("set.drop_remove_q", { name: seatName(id) }) : t("set.drop_delete_q", { name: o.name || t("set.drop_new") }))}<div class="seat-acts"><button class="btn danger" type="button" id="seat-yes">${escHTML(t(built ? "set.drop_remove" : "set.drop_delete"))}</button><button class="btn" type="button" id="seat-no">${escHTML(t("set.drop_keep"))}</button></div></div>` : "";
  p.innerHTML = `<h3>${escHTML(t("set.drop_seat", { n: seat + 1, name: draft?.id === id ? draft.name || t("set.drop_new") : seatName(id) }))}</h3><p class="sub">${escHTML(what)}</p>${body}<div class="err" id="seat-err" hidden></div>${ask}
    <div class="seat-acts"><button class="btn" type="button" id="seat-left"${seat === 0 || !saved ? " disabled" : ""}>← ${escHTML(t("set.drop_earlier"))}</button><button class="btn" type="button" id="seat-right"${seat >= ringNow().length - 1 || !saved ? " disabled" : ""}>${escHTML(t("set.drop_later"))} →</button><span class="sp"></span>${renamed ? `<button class="btn quiet" type="button" id="seat-original">${escHTML(t("set.drop_original"))}</button>` : ""}${id === ALWAYS ? "" : `<button class="btn danger" type="button" id="seat-out">${escHTML(t(built ? "set.drop_remove" : "set.drop_delete"))}</button>`}<button class="btn primary" type="button" id="seat-save">${escHTML(t("set.drop_save"))}</button></div>`;
}

/** Saves the ring (and what goes with it), then redraws the seats. */
async function saveRing(patch) {
  await save(patch);
  fillSeats();
}

function moveSeat(from, to) {
  const ring = ringNow();
  if (to < 0 || to >= ring.length || from === to || draft) return;
  const [id] = ring.splice(from, 1);
  ring.splice(to, 0, id);
  seat = to;
  adding = false;
  saveRing({ pebble_drop_actions: ring });
}

function seatError(key) {
  const e = $("seat-err");
  e.textContent = t(key);
  e.hidden = false;
}

function saveSeat() {
  const id = seated()[seat];
  const name = $("seat-name").value.trim();
  if (BUILT_INS.includes(id)) {
    const names = { ...(cur.pebble_drop_names ?? {}) };
    if (name) names[id] = name;
    else delete names[id];
    const patch = { pebble_drop_names: names };
    if (id === "tidy") patch.pebble_drop_tidy_to = $("seat-tidy").value.trim();
    if (id === "shred") patch.pebble_drop_undo = Number($("pebble_drop_undo").value);
    return saveRing(patch);
  }
  const o = { ...(draft?.id === id ? draft : ownAt(id)), name };
  if ($("seat-prompt")) o.prompt = $("seat-prompt").value.trim();
  if ($("seat-program")) o.program = $("seat-program").value.trim();
  if (!o.name) return seatError("set.drop_err.name");
  if (o.kind === "ai" && !o.prompt) return seatError("set.drop_err.prompt");
  if (o.kind === "open" && !o.program) return seatError("set.drop_err.program");
  const own = ownList().filter((x) => x.id !== id).concat(o);
  const ring = ringNow().includes(id) ? ringNow() : [...ringNow(), id];
  draft = null;
  return saveRing({ pebble_drop_own: own, pebble_drop_actions: ring });
}

function wireSeats() {
  const seats = $("drop-seats");
  seats.addEventListener("click", (e) => {
    const b = e.target.closest(".seat");
    if (!b || b.disabled) return;
    asking = false;
    if (draft && ringNow().includes(draft.id)) draft = null; // an unsaved edit of a saved action
    if (b.dataset.free !== undefined) adding = true;
    else {
      seat = Number(b.dataset.seat);
      adding = false;
    }
    fillSeats();
  });
  let dragFrom = null;
  seats.addEventListener("dragstart", (e) => {
    const b = e.target.closest(".seat[data-seat]");
    if (!b) return;
    dragFrom = Number(b.dataset.seat);
    b.classList.add("dragging");
    e.dataTransfer.effectAllowed = "move";
  });
  seats.addEventListener("dragover", (e) => {
    const b = e.target.closest(".seat[data-seat]");
    if (dragFrom === null || !b) return;
    e.preventDefault();
    for (const s of seats.querySelectorAll(".over")) s.classList.remove("over");
    b.classList.add("over");
  });
  seats.addEventListener("drop", (e) => {
    const b = e.target.closest(".seat[data-seat]");
    e.preventDefault();
    if (dragFrom !== null && b) moveSeat(dragFrom, Number(b.dataset.seat));
    dragFrom = null;
  });
  seats.addEventListener("dragend", () => {
    dragFrom = null;
    fillSeats();
  });
  $("drop-reset").addEventListener("click", () => {
    if (!resetArmed) {
      resetArmed = true;
      fillSeats();
      return;
    }
    resetArmed = false;
    draft = null;
    seat = 0;
    adding = false;
    saveRing({ pebble_drop_actions: [...DEFAULT_RING], pebble_drop_own: [], pebble_drop_names: {}, pebble_drop_tidy_to: "", pebble_drop_undo: 5 });
  });
  $("drop-panel").addEventListener("click", (e) => {
    const b = e.target.closest("button");
    if (!b) return;
    const ids = seated();
    if (b.dataset.add) {
      adding = false;
      seat = ids.length;
      return saveRing({ pebble_drop_actions: [...ringNow(), b.dataset.add] });
    }
    if (b.dataset.new) {
      const id = nextOwnId();
      if (!id || ids.length >= MAX_RING) return;
      draft = { id, name: "", kind: b.dataset.new, prompt: "", program: "" };
      adding = false;
      seat = ids.length;
      fillSeats();
      $("seat-name").focus();
      return;
    }
    if (b.dataset.kind) {
      const id = ids[seat];
      const o = draft?.id === id ? draft : { ...ownAt(id) };
      o.name = $("seat-name").value;
      if ($("seat-prompt")) o.prompt = $("seat-prompt").value;
      if ($("seat-program")) o.program = $("seat-program").value;
      o.kind = b.dataset.kind;
      if (draft?.id !== id) draft = o; // an edit not saved yet, kept like a new one
      return fillPanel();
    }
    switch (b.id) {
      case "seat-left": return moveSeat(seat, seat - 1);
      case "seat-right": return moveSeat(seat, seat + 1);
      case "seat-save": return saveSeat();
      case "seat-original": {
        const names = { ...(cur.pebble_drop_names ?? {}) };
        delete names[ids[seat]];
        return saveRing({ pebble_drop_names: names });
      }
      case "seat-out":
        asking = true;
        return fillPanel();
      case "seat-no":
        asking = false;
        return fillPanel();
      case "seat-yes": {
        const id = ids[seat];
        asking = false;
        if (draft?.id === id) {
          draft = null;
          seat = Math.max(0, seat - 1);
          return fillSeats();
        }
        seat = Math.max(0, seat - 1);
        return saveRing({ pebble_drop_actions: ringNow().filter((x) => x !== id), pebble_drop_own: ownList().filter((o) => o.id !== id) });
      }
    }
  });
}

/** Saves `patch` on top of the settings in force. On refusal the form snaps back. */
async function save(patch) {
  if (busy) return;
  busy = true;
  try {
    // Fresh from Teko, not our copy: the tray may have changed something since we loaded.
    const base = await invoke("get_settings");
    cur = await invoke("save_settings", { new: { ...base, ...patch } });
    say(t("msg.saved"), "ok");
    if (patch.ui_lang) await relabel();
  } catch (e) {
    say(String(e), "oops");
  } finally {
    busy = false;
    fill();
    await keyStatus();
    await loadModels();
  }
}

async function relabel() {
  await init(cur.ui_lang);
  apply();
  buildLife();
  fillAutoClose();
  $("advanced").label = t("set.advanced");
  if (!$("q").value) setHead(tab);
  await loadVoices();
}

const TABS = ["general", "ai", "voice", "pebble", "actions", "convo", "brook", "memory", "history", "privacy", "about"];
let tab = "general";

function setHead(name) {
  $("ptitle").textContent = t(`tab.${name}`);
  $("pdesc").textContent = t(`tab.${name}.desc`);
}

/** The rows of a panel rise in one after another. */
function rise(section) {
  let i = 0;
  for (const r of section.querySelectorAll(".row")) r.style.setProperty("--i", Math.min(i++, 8));
  section.classList.remove("rise");
  void section.offsetWidth;
  section.classList.add("rise");
}

function clearFilter() {
  for (const e of document.querySelectorAll(".nomatch")) e.classList.remove("nomatch");
  $("nores").hidden = true;
}

function showTab(name) {
  tab = name;
  $("q").value = "";
  clearFilter();
  for (const b of document.querySelectorAll("[data-tab]")) b.setAttribute("aria-selected", String(b.dataset.tab === name));
  for (const s of document.querySelectorAll("section")) s.hidden = s.id !== name;
  const pill = document.querySelector("nav .pill");
  pill.style.opacity = "1";
  pill.style.transform = `translateY(${TABS.indexOf(name) * 44}px)`;
  setHead(name);
  if (name === "history") loadHistory();
  if (name === "about") loadAbout();
  if (name === "convo") tgStatus().then((st) => st.linked && !st.paired && watchPairing());
  rise($(name));
  $("pbody").scrollTop = 0;
  say("");
}

/** Searches every section at once: rows that do not match, and groups left empty, step aside. */
function search(raw) {
  const q = raw.trim().toLowerCase();
  if (!q) return showTab(tab);
  clearFilter();
  let any = false;
  for (const s of document.querySelectorAll("section")) {
    let sectionHit = false;
    for (const g of s.querySelectorAll(".grp")) {
      let groupHit = false;
      for (const r of g.querySelectorAll(".row")) {
        const hit = !r.hidden && r.textContent.toLowerCase().includes(q);
        r.classList.toggle("nomatch", !hit);
        groupHit ||= hit;
      }
      g.classList.toggle("nomatch", !groupHit);
      sectionHit ||= groupHit;
    }
    s.hidden = !sectionHit;
    if (sectionHit) rise(s);
    any ||= sectionHit;
  }
  for (const b of document.querySelectorAll("[data-tab]")) b.setAttribute("aria-selected", "false");
  document.querySelector("nav .pill").style.opacity = "0";
  $("ptitle").textContent = t("set.search.title");
  $("pdesc").textContent = t("set.search.for", { q: raw.trim() });
  $("nores").hidden = any;
  if (!any) $("nores-text").textContent = t("set.search.none", { q: raw.trim() });
  $("pbody").scrollTop = 0;
  say("");
}

/** "Ctrl+Shift+Space" from a keydown, or null while only modifiers are down. */
function accel(e, allowFunction) {
  if (MODIFIER_CODES.test(e.code)) return null;
  const mods = [e.ctrlKey && "Ctrl", e.altKey && "Alt", e.shiftKey && "Shift", e.metaKey && "Super"].filter(Boolean);
  const k = e.code.replace(/^Key/, "").replace(/^Digit/, "");
  return mods.length ? [...mods, k].join("+") : allowFunction && /^F([1-9]|1[0-9]|2[0-4])$/.test(k) ? k : "";
}

function listenForShortcut(field) {
  const btn = $(field);
  if (btn.classList.contains("listening")) return;
  btn.classList.add("listening");
  btn.textContent = t("set.shortcut.press");
  const done = () => {
    btn.classList.remove("listening");
    btn.removeEventListener("keydown", onKey);
    btn.removeEventListener("blur", done);
    btn.textContent = cur[field];
  };
  const onKey = (e) => {
    e.preventDefault();
    if (e.key === "Escape") return done();
    const a = accel(e, field === "chat_shortcut");
    if (a === null) return;
    if (a === "") return say(t("set.shortcut.needs_modifier"), "oops");
    done();
    save({ [field]: a });
  };
  btn.addEventListener("keydown", onKey);
  btn.addEventListener("blur", done);
}

async function keyStatus() {
  const p = cur.provider;
  $("key-row").hidden = p === "ollama";
  if (p === "ollama") return;
  const has = await invoke("has_key", { provider: p });
  $("key-help").textContent = t(has ? "set.key.have" : "set.key.none");
}

/** Checks the pasted key live and saves it only if the provider accepts it. */
async function saveKey() {
  const input = $("key");
  const key = input.value.trim();
  if (!key) return;
  say(t("msg.checking"));
  try {
    await invoke("validate_key", { provider: cur.provider, key });
    input.value = "";
    say(t("msg.key_saved"), "ok");
  } catch (e) {
    say(String(e), "oops");
  }
  await keyStatus();
  await loadModels();
}

async function testKey() {
  say(t("msg.checking"));
  try {
    await invoke("validate_key", { provider: cur.provider, key: null });
    say(t("msg.key_works"), "ok");
  } catch (e) {
    say(String(e), "oops");
  }
}

/** The provider's own model list. If it cannot be read, a free-text field takes its place. */
async function loadModels() {
  const sel = $("model");
  const txt = $("model-text");
  const wanted = cur.provider;
  const info = await invoke("provider_models", { provider: wanted });
  if (wanted !== cur.provider) return; // the user switched provider meanwhile
  const fallback = info.error !== null || info.models.length === 0;
  sel.hidden = fallback;
  txt.hidden = !fallback;
  txt.placeholder = info.default;
  txt.value = cur.model;
  $("model-help").textContent = fallback
    ? info.error ?? t("set.model.none")
    : t("set.model.help", { model: info.default });
  const opts = [["", t("set.model.default", { model: info.default })]];
  const ids = info.models.includes(cur.model) || !cur.model ? info.models : [cur.model, ...info.models];
  for (const id of ids) opts.push([id, id]);
  sel.replaceChildren(...opts.map(([v, label]) => new Option(label, v)));
  sel.value = cur.model;
}

async function deleteKey() {
  try {
    await invoke("delete_key", { provider: cur.provider });
    say(t("msg.key_deleted"), "ok");
  } catch (e) {
    say(String(e), "oops");
  }
  await keyStatus();
}

/** Start with Windows lives in the registry, so it is read from there and written there. */
async function loadAutostart() {
  $("autostart").checked = await invoke("get_autostart");
}

async function setAutostart(e) {
  try {
    await invoke("set_autostart", { on: e.target.checked });
    say(t("msg.saved"), "ok");
  } catch (err) {
    say(String(err), "oops");
  }
  await loadAutostart(); // shows what Windows really has
}

const AUTO_CLOSE_SECS = [0, 5, 10, 15, 30, 60, 120];

/** The auto-close choices, worded in the current language. Keeps the picked value. */
function fillAutoClose() {
  const sel = $("autoclose");
  sel.replaceChildren(
    ...AUTO_CLOSE_SECS.map((n) => new Option(n === 0 ? t("autoclose.never") : t("autoclose.secs", { n }), String(n))),
  );
  if (cur) sel.value = String(cur.auto_close_secs);
}

/** "Translate to": a button that opens the searchable language list under its row. */
function setupTargetPicker() {
  const pop = $("target-pop");
  const btn = $("target");
  const close = () => {
    pop.hidden = true;
    btn.setAttribute("aria-expanded", "false");
    btn.focus();
  };
  const picker = createLangPicker({
    allowAuto: true,
    onPick: (name) => {
      close();
      save({ translate_target: name });
    },
    onCancel: close,
  });
  pop.append(picker.el);
  btn.addEventListener("click", async () => {
    if (!pop.hidden) return close();
    pop.hidden = false;
    btn.setAttribute("aria-expanded", "true");
    await picker.open();
  });
}

/** The microphones Windows lists, with "Windows default" first. A saved one that is gone stays listed. */
async function loadMics() {
  let list = [];
  try {
    list = await invoke("list_mics");
  } catch {
    // The picker still works with just the default.
  }
  const sel = $("mic");
  const opts = [["", t("set.mic.default")], ...list.map((m) => [m.id, m.name])];
  if (cur.mic && !list.some((m) => m.id === cur.mic)) opts.push([cur.mic, cur.mic]);
  sel.replaceChildren(...opts.map(([v, label]) => new Option(label, v)));
  sel.value = cur.mic;
  $("mic-help").textContent = list.length ? t("set.mic.help") : t("set.mic.none");
}

/** Speech to text: Gemini, or whisper.cpp on this PC (downloaded on demand, #84). */
let localVoice = { ready: false, installing: false, size_mb: 0 };
async function loadLocalVoice() {
  try {
    localVoice = (await invoke("local_voice_state")) ?? localVoice;
  } catch {
    // Without the state the row still saves the choice.
  }
  showLocalVoice();
}
function showLocalVoice(pct) {
  const get = $("voice-local-get");
  get.hidden = localVoice.ready;
  get.disabled = localVoice.installing;
  get.textContent = localVoice.installing
    ? t("set.voice_local.getting", { pct: pct ?? 0 })
    : t("set.voice_local.get", { mb: localVoice.size_mb });
  $("voice-local-remove").hidden = !localVoice.ready;
  const local = $("voice_input").value === "local";
  $("voice-input-help").textContent = t(
    local && !localVoice.ready ? "set.voice_input.help_missing" : local ? "set.voice_input.help_local" : "set.voice_input.help"
  );
}
async function getLocalVoice() {
  localVoice = { ...localVoice, installing: true };
  showLocalVoice(0);
  try {
    await invoke("local_voice_install");
    localVoice = { ...localVoice, ready: true, installing: false };
    say(t("set.voice_local.done"), "ok");
  } catch {
    localVoice = { ...localVoice, installing: false };
    say(t("set.voice_local.failed"), "oops");
  }
  showLocalVoice();
}

/** AI > Today: requests and estimated tokens per provider, counted on this PC (#78). */
const PROVIDER_NAMES = { gemini: "Gemini", anthropic: "Claude", openai: "OpenAI", ollama: "Ollama" };
async function loadUsage() {
  let per = {};
  try {
    per = (await invoke("usage_today")) ?? {};
  } catch {
    // An unreadable count shows as none.
  }
  const parts = Object.entries(per).map(([p, c]) =>
    t("set.usage.line", { provider: PROVIDER_NAMES[p] ?? p, n: c.requests, tokens: c.tokens.toLocaleString(document.documentElement.lang) })
  );
  const limit = cur.usage_daily_limit ?? 0;
  const mine = per[cur.provider]?.requests ?? 0;
  let text = parts.length ? parts.join(" · ") : t("set.usage.none");
  if (limit) text += " · " + t("set.usage.of_limit", { pct: Math.round((100 * mine) / limit) });
  $("usage-today").textContent = text;
  $("usage-today").classList.toggle("warn", limit > 0 && mine >= limit * 0.8);
}

/** Privacy > Export and Import (#83): the import is shown first and applied only on Apply. */
let backupText = null;
async function exportBackup() {
  try {
    const path = await invoke("backup_export");
    say(t("set.backup.exported", { path }), "ok");
  } catch {
    say(t("set.backup.write_failed"), "oops");
  }
}
async function pickedBackup(e) {
  const file = e.target.files?.[0];
  e.target.value = "";
  if (!file) return;
  const text = await file.text();
  let p;
  try {
    p = await invoke("backup_preview", { text });
  } catch (code) {
    say(t(code === "newer" ? "set.backup.newer" : "set.backup.not_teko"), "oops");
    return;
  }
  backupText = text;
  // The row label the person knows the setting by, else the field name in plain words.
  const ALIAS = { rewrite_tone: "tone", show_pebble: "show", crash_reports: "crash", auto_close_secs: "autoclose", ui_lang: "lang" };
  const label = (f) => {
    const k = `set.${f}`;
    if (t(k) !== k) return t(k);
    const row = $(ALIAS[f] ?? f)?.closest(".row")?.querySelector(".label");
    return row?.textContent.trim() || f.replace(/_/g, " ");
  };
  const items = p.changed.map(label);
  if (p.new_memory) items.push(t("set.backup.memory", { n: p.new_memory }));
  if (!items.length) items.push(t("set.backup.same"));
  $("backup-changes").replaceChildren(...items.map((x) => Object.assign(document.createElement("li"), { textContent: x })));
  $("backup-preview").hidden = false;
  $("backup-apply").disabled = !p.changed.length && !p.new_memory;
}
async function applyBackup() {
  if (backupText === null) return;
  try {
    cur = await invoke("backup_import", { text: backupText });
    fill();
    say(t("set.backup.done"), "ok");
  } catch (e) {
    say(String(e), "oops");
  }
  backupText = null;
  $("backup-preview").hidden = true;
}

/** Actions tab: edit, hide and reset the built-ins; up to 4 of your own. Only differences are saved. */
let builtins = [];
/** What the editor is open on: a built-in id, a custom index, or -1 for a new custom action. */
let editing = null;
const PROVIDERS = ["gemini", "anthropic", "openai", "ollama"];

function el(tag, cls, text) {
  const e = document.createElement(tag);
  if (cls) e.className = cls;
  if (text != null) e.textContent = text;
  return e;
}

function actionsCfg() {
  const a = cur.actions ?? {};
  return { overrides: structuredClone(a.overrides ?? {}), custom: structuredClone(a.custom ?? []) };
}

function actionRow({ label, help, on, tag, onToggle, onEdit, onDelete }) {
  const row = el("div", "row");
  row.style.opacity = on === false ? "0.6" : "";
  const text = el("div");
  text.style.cssText = "flex:1;min-width:0";
  text.append(el("div", "label", label), el("div", "help", help));
  const ctl = el("div", "ctl");
  if (onToggle) {
    const c = el("input");
    c.type = "checkbox";
    c.className = "action-on";
    c.checked = on;
    c.title = t("actions.show");
    c.addEventListener("change", () => onToggle(c.checked));
    ctl.append(c);
  }
  const e = el("button", "btn action-edit", t("actions.edit"));
  e.addEventListener("click", onEdit);
  ctl.append(e);
  if (tag) ctl.append(el("span", "tag", tag));
  if (onDelete) {
    const d = el("button", "btn action-delete", t("actions.delete"));
    d.addEventListener("click", onDelete);
    ctl.append(d);
  }
  row.append(text, ctl);
  return row;
}

async function saveActions(cfg) {
  editing = null;
  await save({ actions: cfg });
}

function field(label, help, control) {
  const row = el("div", "row");
  const text = el("div");
  text.append(el("div", "label", label), el("div", "help", help));
  const ctl = el("div", "ctl");
  ctl.append(control);
  row.append(text, ctl);
  return row;
}

function renderActions() {
  const cfg = actionsCfg();
  const box = $("actions-builtin");
  box.replaceChildren();
  for (const b of builtins) {
    const o = cfg.overrides[b.id] ?? {};
    const edited = !!(o.name || o.prompt || o.provider || o.model);
    box.append(
      actionRow({
        label: o.name || t(`action.${b.id}`),
        help: (o.prompt || b.prompt).replace(/\s+/g, " ").slice(0, 90),
        on: !o.hidden,
        tag: edited ? t("actions.edited") : "",
        onToggle: (on) => {
          cfg.overrides[b.id] = { ...(cfg.overrides[b.id] ?? {}), hidden: !on };
          saveActions(cfg);
        },
        onEdit: () => {
          editing = b.id;
          renderActions();
        },
      }),
    );
  }
  $("actions-custom-title").textContent = `${t("set.actions_custom")} · ${t("actions.count", { n: cfg.custom.length })}`;
  const cbox = $("actions-custom");
  cbox.replaceChildren();
  cfg.custom.forEach((c, i) =>
    cbox.append(
      actionRow({
        label: c.name,
        help: c.prompt.replace(/\s+/g, " ").slice(0, 90),
        onEdit: () => {
          editing = i;
          renderActions();
        },
        onDelete: () => {
          cfg.custom.splice(i, 1);
          cfg.custom.forEach((x, k) => (x.id = `custom${k + 1}`));
          saveActions(cfg);
        },
      }),
    ),
  );
  const add = el("div", "row");
  const addText = el("div");
  addText.append(el("div", "label", t("actions.new")), el("div", "help", t("actions.new.help")));
  const addCtl = el("div", "ctl");
  const addBtn = el("button", "btn", t("actions.new"));
  addBtn.id = "action-new";
  addBtn.disabled = cfg.custom.length >= 4;
  addBtn.addEventListener("click", () => {
    editing = -1;
    renderActions();
  });
  addCtl.append(addBtn);
  add.append(addText, addCtl);
  cbox.append(add);
  renderActionEditor(cfg);
}

function renderActionEditor(cfg) {
  const wrap = $("actions-editor");
  wrap.hidden = editing === null;
  if (editing === null) return;
  const builtin = typeof editing === "string";
  const info = builtin ? builtins.find((b) => b.id === editing) : null;
  const o = builtin ? (cfg.overrides[editing] ?? {}) : (cfg.custom[editing] ?? { edit: true });
  const defName = builtin ? t(`action.${editing}`) : t("actions.default_name");
  $("actions-editor-title").textContent = builtin
    ? t("actions.editing", { name: defName })
    : editing === -1
      ? t("actions.new_title")
      : t("actions.editing", { name: o.name });
  const name = el("input");
  name.type = "text";
  name.id = "action-name";
  name.maxLength = 24;
  name.value = o.name || (builtin || editing !== -1 ? defName : "");
  if (!builtin && editing === -1) name.placeholder = defName;
  const prompt = el("textarea");
  prompt.id = "action-prompt";
  prompt.rows = 4;
  prompt.maxLength = 2000;
  prompt.value = o.prompt || info?.prompt || "";
  const prov = el("select");
  prov.id = "action-provider";
  prov.append(new Option(t("actions.same"), ""));
  for (const p of PROVIDERS) prov.append(new Option($("provider").querySelector(`option[value="${p}"]`)?.textContent ?? p, p));
  prov.value = o.provider ?? "";
  const model = el("input");
  model.type = "text";
  model.id = "action-model";
  model.value = o.model ?? "";
  const apps = el("input");
  apps.type = "text";
  apps.id = "action-apps";
  apps.spellcheck = false;
  apps.placeholder = "code.exe, outlook.exe";
  apps.value = (o.apps ?? []).join(", ");
  const appList = () => [...new Set(apps.value.split(/[,;\s]+/).map((x) => x.trim()).filter(Boolean))];
  const card = $("actions-editor-card");
  card.replaceChildren(
    field(t("actions.name"), t("actions.name.help"), name),
    field(t("actions.prompt"), t("actions.prompt.help"), prompt),
    field(t("actions.provider"), t("actions.provider.help"), prov),
    field(t("actions.model"), t("actions.model.help"), model),
    field(t("actions.apps"), t("actions.apps.help"), apps),
  );
  let replaces = null;
  if (!builtin) {
    replaces = el("input");
    replaces.type = "checkbox";
    replaces.id = "action-replaces";
    replaces.checked = o.edit ?? true;
    card.insertBefore(field(t("actions.replaces"), t("actions.replaces.help"), replaces), card.children[2]);
  }
  const row = el("div", "row");
  row.append(el("div"));
  const ctl = el("div", "ctl");
  if (builtin) {
    const reset = el("button", "btn", t("actions.reset"));
    reset.id = "action-reset";
    reset.addEventListener("click", () => {
      const keep = cfg.overrides[editing]?.hidden;
      if (keep) cfg.overrides[editing] = { hidden: true };
      else delete cfg.overrides[editing];
      saveActions(cfg);
    });
    ctl.append(reset);
  }
  const cancel = el("button", "btn", t("actions.cancel"));
  cancel.id = "action-cancel";
  cancel.addEventListener("click", () => {
    editing = null;
    renderActions();
  });
  const ok = el("button", "btn primary", t("actions.save"));
  ok.id = "action-save";
  ok.addEventListener("click", () => {
    const n = name.value.trim();
    const p = prompt.value.trim();
    if (builtin) {
      cfg.overrides[editing] = {
        hidden: !!o.hidden,
        name: n && n !== defName ? n : null,
        prompt: p && p !== info.prompt ? p : null,
        provider: prov.value || null,
        model: model.value.trim() || null,
        apps: appList(),
      };
    } else {
      const c = { id: "", name: n, prompt: p, edit: replaces.checked, provider: prov.value || null, model: model.value.trim() || null, apps: appList() };
      if (editing === -1) cfg.custom.push(c);
      else cfg.custom[editing] = c;
      cfg.custom.forEach((x, k) => (x.id = `custom${k + 1}`));
    }
    saveActions(cfg);
  });
  ctl.append(cancel, ok);
  row.append(ctl);
  card.append(row);
}

/** Memory: the lines Pebble remembers. Add, edit, pause, delete, forget all. */
function memoryUsed(it) {
  if (!it.enabled) return t("memory.paused");
  if (!it.uses) return t("memory.unused");
  return it.uses === 1 ? t("memory.used_once") : t("memory.used", { n: it.uses });
}

function memoryRow(it) {
  const row = document.createElement("div");
  row.className = "row";
  row.style.opacity = it.enabled ? "" : "0.6";
  const text = document.createElement("div");
  text.style.flex = "1";
  text.style.minWidth = "0";
  const label = document.createElement("div");
  label.className = "label";
  label.textContent = it.text;
  const help = document.createElement("div");
  help.className = "help";
  help.textContent = memoryUsed(it);
  text.append(label, help);
  const ctl = document.createElement("div");
  ctl.className = "ctl";
  const on = document.createElement("input");
  on.type = "checkbox";
  on.className = "memory-on";
  on.checked = it.enabled;
  on.title = t("memory.on");
  on.addEventListener("change", () => memoryCall("memory_enable", { id: it.id, on: on.checked }));
  const edit = document.createElement("button");
  edit.className = "btn memory-edit";
  edit.textContent = t("memory.edit");
  const del = document.createElement("button");
  del.className = "btn memory-delete";
  del.textContent = t("memory.delete");
  del.addEventListener("click", () => memoryCall("memory_delete", { id: it.id }));
  edit.addEventListener("click", () => {
    if (edit.dataset.editing) return;
    edit.dataset.editing = "1";
    const box = document.createElement("input");
    box.type = "text";
    box.maxLength = 240;
    box.value = it.text;
    box.className = "memory-text";
    label.replaceWith(box);
    box.focus();
    edit.textContent = t("memory.save");
    const save = () => memoryCall("memory_update", { id: it.id, text: box.value });
    edit.removeEventListener("click", save);
    edit.addEventListener("click", save);
    box.addEventListener("keydown", (e) => {
      if (e.key === "Enter") save();
      if (e.key === "Escape") renderMemory(memoryItems);
    });
  });
  ctl.append(on, edit, del);
  row.append(text, ctl);
  return row;
}

let memoryItems = [];
function renderMemory(items) {
  memoryItems = items ?? [];
  $("memory-count").textContent = memoryItems.length === 1 ? t("memory.count_one") : t("memory.count", { n: memoryItems.length });
  const box = $("memory-list");
  box.replaceChildren();
  if (!memoryItems.length) {
    const row = document.createElement("div");
    row.className = "row";
    const help = document.createElement("div");
    help.className = "help";
    help.textContent = t("memory.empty");
    row.append(help);
    box.append(row);
  }
  for (const it of memoryItems) box.append(memoryRow(it));
}

/** Settings > Conversations: what Teko said, one row per conversation (#146). */
function renderConvoLog(list) {
  const box = $("convo-log");
  box.replaceChildren();
  $("convo-log-wipe").hidden = !list?.length;
  if (!list?.length) {
    const row = document.createElement("div");
    row.className = "row";
    const help = document.createElement("div");
    help.className = "help";
    help.textContent = t("set.convo.log_empty");
    row.append(help);
    box.append(row);
    return;
  }
  for (const h of list) {
    const row = document.createElement("div");
    row.className = "row convo-log-row";
    const text = document.createElement("div");
    text.style.flex = "1";
    text.style.minWidth = "0";
    const label = document.createElement("div");
    label.className = "label";
    const app = CONVO_APPS.find(([id]) => id === h.app)?.[1] ?? h.app;
    const when = new Date(h.at * 1000).toLocaleString(cur.ui_lang, { day: "numeric", month: "short", hour: "2-digit", minute: "2-digit" });
    label.textContent = `${h.name} \u00b7 ${app} \u00b7 ${when}`;
    const help = document.createElement("div");
    help.className = "help";
    help.textContent = h.summary;
    const more = document.createElement("details");
    const sum = document.createElement("summary");
    sum.textContent = h.sent.length === 1 ? t("set.convo.log_one") : t("set.convo.log_many", { n: h.sent.length });
    const said = document.createElement("ol");
    for (const w of h.sent) {
      const li = document.createElement("li");
      li.textContent = w;
      said.append(li);
    }
    more.append(sum, said);
    text.append(label, help, more);
    const ctl = document.createElement("div");
    ctl.className = "ctl";
    const del = document.createElement("button");
    del.className = "btn convo-log-delete";
    del.textContent = t("memory.delete");
    del.setAttribute("aria-label", `${t("memory.delete")}: ${h.name}`);
    del.addEventListener("click", () => convoLogCall("convo_log_delete", { id: h.id }));
    ctl.append(del);
    row.append(text, ctl);
    box.append(row);
  }
}

async function convoLogCall(cmd, args) {
  try {
    renderConvoLog(await invoke(cmd, args));
  } catch (e) {
    say(String(e), "oops");
  }
}

function renderReminders(list) {
  const box = $("remind-list");
  box.replaceChildren();
  if (!list?.length) {
    const row = document.createElement("div");
    row.className = "row";
    const help = document.createElement("div");
    help.className = "help";
    help.textContent = t("remind.empty");
    row.append(help);
    box.append(row);
    return;
  }
  for (const r of list) {
    const row = document.createElement("div");
    row.className = "row";
    const text = document.createElement("div");
    text.style.flex = "1";
    text.style.minWidth = "0";
    const label = document.createElement("div");
    label.className = "label";
    label.textContent = r.text;
    const help = document.createElement("div");
    help.className = "help";
    help.textContent = r.app
      ? t("remind.when_app", { app: r.app })
      : new Date(r.at * 1000).toLocaleString(cur.ui_lang, { weekday: "short", hour: "2-digit", minute: "2-digit" });
    text.append(label, help);
    const ctl = document.createElement("div");
    ctl.className = "ctl";
    const del = document.createElement("button");
    del.className = "btn remind-delete";
    del.textContent = t("memory.delete");
    del.setAttribute("aria-label", `${t("memory.delete")}: ${r.text}`);
    del.addEventListener("click", () => remindCall("remind_delete", { id: r.id }));
    ctl.append(del);
    row.append(text, ctl);
    box.append(row);
  }
}

async function remindCall(cmd, args) {
  try {
    renderReminders(await invoke(cmd, args));
  } catch (e) {
    say(String(e), "oops");
  }
}

async function memoryCall(cmd, args) {
  try {
    renderMemory(await invoke(cmd, args));
  } catch (e) {
    say(String(e), "oops");
  }
}

let memoryArmed = null;
async function wipeMemory() {
  const b = $("memory-wipe");
  if (!memoryArmed) {
    b.textContent = t("set.memory_wipe.confirm");
    memoryArmed = setTimeout(disarmMemory, 4000);
    return;
  }
  disarmMemory();
  try {
    await invoke("memory_wipe");
    renderMemory([]);
    say(t("msg.memory_wiped"), "ok");
  } catch (e) {
    say(String(e), "oops");
  }
}

function disarmMemory() {
  clearTimeout(memoryArmed);
  memoryArmed = null;
  $("memory-wipe").textContent = t("set.memory_wipe.button");
}

async function addMemory() {
  const v = $("memory-new").value.trim();
  if (!v) return;
  $("memory-new").value = "";
  await memoryCall("memory_add", { text: v });
}

/** History tab: the saved chats. Search, open in the chat window, delete one, delete all. */
function when(ms) {
  return new Date(ms).toLocaleString(document.documentElement.lang, { day: "numeric", month: "short", hour: "2-digit", minute: "2-digit" });
}

function historyRow(label, help, id) {
  const row = el("div", "row");
  const text = el("div");
  text.style.cssText = "flex:1;min-width:0";
  text.append(el("div", "label", label), el("div", "help", help));
  const ctl = el("div", "ctl");
  const open = el("button", "btn history-open", t("history.open"));
  open.addEventListener("click", () => invoke("open_chat_thread", { id }).catch((e) => say(String(e), "oops")));
  const del = el("button", "btn history-delete", t("history.delete"));
  del.addEventListener("click", async () => {
    try {
      await invoke("chat_delete", { id });
    } catch (e) {
      say(String(e), "oops");
    }
    loadHistory();
  });
  ctl.append(open, del);
  row.append(text, ctl);
  return row;
}

async function loadHistory() {
  const q = $("history-q").value.trim();
  const box = $("history-list");
  let rows = [];
  try {
    if (q) {
      const seen = new Set();
      for (const h of (await invoke("chat_search", { query: q })) ?? []) {
        if (seen.has(h.thread_id)) continue;
        seen.add(h.thread_id);
        rows.push(historyRow(h.thread_title, h.snippet.replace(/[\u0002\u0003]/g, ""), h.thread_id));
      }
    } else {
      for (const th of (await invoke("chat_threads")) ?? []) rows.push(historyRow(th.title, when(th.updated), th.id));
    }
  } catch (e) {
    say(String(e), "oops");
  }
  box.replaceChildren(...rows);
  if (!rows.length) {
    const row = el("div", "row");
    row.append(el("div", "help", t(q ? "history.no_results" : "history.empty")));
    box.append(row);
  }
}

async function loadAbout() {
  const v = await invoke("about_version").catch(() => "");
  $("about-version").textContent = t("about.version.help", { version: v });
}

/** Two clicks: the first arms the button, the second erases every chat for good. */
let historyArmed = null;
async function deleteHistory(ev) {
  const b = ev.currentTarget;
  if (!historyArmed) {
    b.textContent = t("set.history.confirm");
    historyArmed = setTimeout(disarmHistory, 4000);
    return;
  }
  disarmHistory();
  try {
    await invoke("chat_wipe");
    say(t("msg.history_deleted"), "ok");
    loadHistory();
  } catch (e) {
    say(String(e), "oops");
  }
}

function disarmHistory() {
  clearTimeout(historyArmed);
  historyArmed = null;
  $("history-delete").textContent = t("set.history.delete");
  $("history-wipe").textContent = t("set.history.delete");
}

/** Runs the self-tests one at a time (clipboard and foreground calls must not overlap). */
async function runChecks() {
  const run = $("check-run");
  const list = $("checks");
  run.disabled = true;
  list.textContent = "";
  for (const name of CHECKS) {
    const row = document.createElement("div");
    row.className = "check";
    row.innerHTML = '<span class="mark">…</span><span class="name"></span><span class="detail"></span>';
    row.querySelector(".name").textContent = t(`check.${name}`);
    list.append(row);
    let r;
    try {
      r = await invoke("check_pc", { name });
    } catch (e) {
      r = { ok: false, detail: String(e) };
    }
    row.classList.add(r.ok ? "ok" : "bad");
    row.querySelector(".mark").textContent = r.ok ? "✓" : "✕";
    row.querySelector(".detail").textContent = r.detail;
  }
  run.disabled = false;
}

const LIFE_GROUPS = [
  ["life", ["float", "blink", "wander", "tilt"]],
  ["pointer", ["notice", "follow", "poke"]],
  ["moves", ["hop", "wiggle", "spin", "stretch"]],
  ["faces", ["giggle", "think", "sleepy", "silly"]],
  ["hobbies", ["butterfly", "bubble", "stars", "hum"]],
  ["teko", ["teko", "clock"]],
];
const LIFE_MOVES = [
  ["moves", ["hop", "double_hop", "bounce", "wiggle", "shiver", "shake", "spin", "roll", "stretch", "nod", "peekaboo"]],
  ["faces", ["giggle", "wink", "hearts", "sparkle", "surprise", "curious", "think", "yawn", "sigh", "dizzy"]],
  ["hobbies", ["butterfly", "bubble", "stargaze", "hum", "sneeze", "hiccup", "wave", "morning", "doze"]],
  ["teko", ["answer", "error", "thinking", "listening", "reading", "copied", "captured"]],
];
let lifePresets = [];
let mascots = [];

/** The mascot choices (their pictures come from Teko, so the page keeps no art of its own). */
function fillMascots() {
  const box = $("mascots");
  const now = cur.pebble_mascot ?? "kumo";
  if (!box.children.length) {
    box.replaceChildren(...mascots.map((m) => {
      const b = document.createElement("button");
      b.type = "button";
      b.className = "mascot";
      b.dataset.mascot = m.id;
      b.setAttribute("role", "radio");
      b.innerHTML = `<span class="art" aria-hidden="true">${m.svg}</span><strong data-i18n="mascot.${m.id}"></strong><small data-i18n="mascot.${m.id}.sub"></small>`;
      b.addEventListener("click", () => save({ pebble_mascot: m.id }));
      return b;
    }));
    apply(box);
  }
  for (const b of box.children) b.setAttribute("aria-checked", String(b.dataset.mascot === now));
}

function lifeEffective() {
  const l = cur.pebble_life ?? { personality: "playful", custom: [], energy: 6 };
  if (l.personality === "custom") return { on: new Set(l.custom), energy: l.energy ?? 5 };
  const p = lifePresets.find((x) => x.personality === l.personality);
  return { on: new Set(p?.behaviors ?? []), energy: p?.energy ?? 0 };
}

function buildLife() {
  $("life-groups").innerHTML = LIFE_GROUPS.map(([g, list]) => `<div><h4>${t(`life.g.${g}`)}</h4>${list.map((k) => `<label><input type="checkbox" data-life="${k}"> ${t(`life.b.${k}`)}</label>`).join("")}</div>`).join("");
  $("life-moves").innerHTML = LIFE_MOVES.map(([g, list]) => `<div class="group"><span>${t(`life.m.${g}`)}</span>${list.map((n) => `<button class="btn" type="button" data-move="${n}">${t(`gesture.${n}`)}</button>`).join("")}</div>`).join("");
}

function fillLife() {
  const l = cur.pebble_life ?? { personality: "playful" };
  $("life_personality").value = l.personality;
  const { on, energy } = lifeEffective();
  document.querySelectorAll("[data-life]").forEach((c) => (c.checked = on.has(c.dataset.life)));
  $("life_energy").value = Math.max(1, energy || 1);
  $("life_energy").disabled = l.personality === "calm";
  $("life-help").textContent = t(`life.h.${l.personality}`);
}

/** A change to any switch makes the personality "Your own": the current switches, one changed. */
function saveLifeCustom(on, energy) {
  save({ pebble_life: { personality: "custom", custom: [...on], energy } });
}

/** Which voice rows show, and what the help under the engine says (privacy included). */
function showEngine(info) {
  const provider = (cur.voice_engine ?? "provider") === "provider";
  const usable = provider && info.available;
  $("provider-voice-row").hidden = !usable;
  $("windows-voice-row").hidden = usable;
  $("voice_engine").options[0].textContent = t("set.engine.provider", { name: info.provider || "AI" });
  $("voice_engine").value = cur.voice_engine ?? "provider";
  const help = !provider ? "set.engine.help.windows" : info.available ? "set.engine.help.provider" : "set.engine.help.none";
  $("engine-help").textContent = t(help, { name: info.provider || "AI" });
  const pv = $("provider_voice");
  pv.replaceChildren(new Option(t("set.provider_voice.default", { name: info.provider }), ""), ...info.voices.map((v) => new Option(v, v)));
  pv.value = info.voices.includes(cur.provider_voice) ? cur.provider_voice : "";
  $("provider-voice-help").textContent = t("set.provider_voice.help", { name: info.provider });
  return usable;
}

async function loadVoices() {
  const info = await invoke("provider_voices").catch(() => ({ provider: "", available: false, voices: [] }));
  const usable = showEngine(info);
  const select = $("tts_voice");
  try {
    const voices = await invoke("list_voices");
    const options = [["", t("set.tts_voice.default")]];
    if (cur.tts_voice && !voices.some((v) => v.id === cur.tts_voice)) {
      options.push([cur.tts_voice, t("set.tts_voice.missing")]);
    }
    for (const v of voices) options.push([v.id, `${v.name} (${v.lang})`]);
    select.disabled = false;
    select.replaceChildren(...options.map(([id, name]) => new Option(name, id)));
    select.value = cur.tts_voice ?? "";
    $("tts-voice-help").textContent = t(voices.length ? "set.tts_voice.help" : "set.tts_voice.none");
    $("tts-preview").disabled = voices.length === 0 && !usable;
  } catch (e) {
    select.replaceChildren(new Option(t("set.tts_voice.default"), ""));
    select.disabled = true;
    $("tts-preview").disabled = !usable;
    $("tts-voice-help").textContent = String(e);
  }
}

async function main() {
  cur = await invoke("get_settings");
  lifePresets = await invoke("life_presets").catch(() => []);
  mascots = await invoke("mascot_previews").catch(() => []);
  builtins = (await invoke("actions_info").catch(() => [])) ?? [];
  await relabel();
  fill();
  for (const b of document.querySelectorAll("[data-tab]")) b.addEventListener("click", () => showTab(b.dataset.tab));
  showTab("general");
  $("q").addEventListener("input", (e) => search(e.target.value));
  $("q").addEventListener("keydown", (e) => {
    if (e.key === "Escape" && $("q").value) {
      e.preventDefault();
      $("q").value = "";
      search("");
    }
  });
  window.addEventListener("keydown", (e) => {
    if (e.ctrlKey && e.key.toLowerCase() === "k") {
      e.preventDefault();
      $("q").focus();
    }
  });
  for (const field of SHORTCUTS) $(field).addEventListener("click", () => listenForShortcut(field));
  $("lang").addEventListener("change", (e) => save({ ui_lang: e.target.value }));
  $("tone").addEventListener("change", (e) => save({ rewrite_tone: e.target.value }));
  $("autoclose").addEventListener("change", (e) => save({ auto_close_secs: Number(e.target.value) }));
  $("autostart").addEventListener("change", setAutostart);
  setupTargetPicker();
  $("tts_voice").addEventListener("change", (e) => save({ tts_voice: e.target.value }));
  $("voice_engine").addEventListener("change", async (e) => {
    await save({ voice_engine: e.target.value });
    await loadVoices();
  });
  $("provider_voice").addEventListener("change", (e) => save({ provider_voice: e.target.value }));
  $("sfx_enabled").addEventListener("change", (e) => save({ sfx_enabled: e.target.checked }));
  $("command_enabled").addEventListener("change", (e) => save({ command_enabled: e.target.checked }));
  $("find_enabled").addEventListener("change", (e) => save({ find_enabled: e.target.checked }));
  $("dictate_enabled").addEventListener("change", (e) => save({ dictate_enabled: e.target.checked }));
  for (const b of document.querySelectorAll("#theme [data-theme]")) b.addEventListener("click", () => save({ theme: b.dataset.theme }));
  $("memory_enabled").addEventListener("change", (e) => save({ memory_enabled: e.target.checked }));
  $("memory-add").addEventListener("click", addMemory);
  $("memory-new").addEventListener("keydown", (e) => e.key === "Enter" && addMemory());
  $("memory-wipe").addEventListener("click", wipeMemory);
  memoryCall("memory_list");
  remindCall("remind_list");
  convoLogCall("convo_log");
  $("convo-log-wipe").addEventListener("click", () => convoLogCall("convo_log_delete", { id: null }));
  $("screenshot_save").addEventListener("change", (e) => save({ screenshot_save: e.target.checked }));
  $("brook_folder").addEventListener("change", (e) => save({ brook_folder: e.target.value.trim() }));
  $("brook_connections").addEventListener("input", (e) => { $("brook-connections-value").textContent = e.target.value; });
  $("brook_connections").addEventListener("change", (e) => save({ brook_connections: Number(e.target.value) }));
  $("brook_limit_kbps").addEventListener("change", (e) => save({ brook_limit_kbps: Math.max(0, Math.floor(Number(e.target.value) || 0)) }));
  $("brook_night_at").addEventListener("change", (e) => e.target.value && save({ brook_night_at: e.target.value }));
  $("usage_daily_limit").addEventListener("change", async (e) => {
    await save({ usage_daily_limit: Math.min(1000000, Math.max(0, Math.floor(Number(e.target.value) || 0))) });
    loadUsage();
  });
  $("usage-refresh").addEventListener("click", loadUsage);
  $("clip_history").addEventListener("change", (e) => save({ clip_history: e.target.checked }));
  $("convo_enabled").addEventListener("change", (e) => save({ convo_enabled: e.target.checked }));
  $("convo-apps").addEventListener("change", (e) => {
    const id = e.target.dataset.convoApp;
    if (!id) return;
    const apps = new Set(cur.convo_apps ?? []);
    if (e.target.checked) apps.add(id);
    else apps.delete(id);
    save({ convo_apps: CONVO_APPS.map(([a]) => a).filter((a) => apps.has(a)) });
  });
  $("convo-apps").addEventListener("click", (e) => {
    const id = e.target.closest("[data-convo-sign]")?.dataset.convoSign;
    if (id) invoke("convo_sign_in", { id }).catch((err) => say(String(err), "oops"));
  });
  $("convo_style").addEventListener("change", (e) => save({ convo_style: e.target.value.trim() }));
  $("convo_note").addEventListener("change", (e) => save({ convo_note: e.target.checked }));
  $("convo_draft").addEventListener("change", (e) => save({ convo_draft: e.target.checked }));
  $("convo_media").addEventListener("change", (e) => save({ convo_media: e.target.checked }));
  $("convo_note_text").addEventListener("change", (e) => save({ convo_note_text: e.target.value.trim() }));
  for (const k of ["convo_auto_from", "convo_auto_to", "convo_digest_at"]) {
    $(k).addEventListener("change", (e) => save({ [k]: e.target.value }));
  }
  $("rule-add").addEventListener("click", addRule);
  $("pstyle-add").addEventListener("click", addPersonStyle);
  $("pstyle-style").addEventListener("keydown", (e) => e.key === "Enter" && addPersonStyle());
  $("rule-name").addEventListener("keydown", (e) => e.key === "Enter" && addRule());
  $("tg-save").addEventListener("click", async () => {
    const token = $("tg-token").value.trim();
    if (!token) return say(t("set.convo.tg.none"), "oops");
    try {
      const bot = await invoke("tg_set_token", { token });
      $("tg-token").value = "";
      say(t("set.convo.tg.linked", { bot: `@${bot}` }), "ok");
      await tgStatus();
      watchPairing();
    } catch (e) {
      say(String(e), "oops");
    }
  });
  $("tg-forget").addEventListener("click", () => invoke("tg_forget").then(tgStatus, (e) => say(String(e), "oops")));
  $("cal-save").addEventListener("click", async () => {
    const url = $("cal-url").value.trim();
    if (!url) return;
    $("cal-save").disabled = true;
    try {
      const n = await invoke("cal_set", { url });
      $("cal-url").value = "";
      say(t("set.convo.cal.linked_n", { n }), "ok");
    } catch (e) {
      say(String(e), "oops");
    }
    $("cal-save").disabled = false;
    calStatus();
  });
  $("cal-forget").addEventListener("click", () => invoke("cal_forget").then(calStatus, (e) => say(String(e), "oops")));
  calStatus();
  $("tg-test").addEventListener("click", () =>
    invoke("tg_test").then(() => say(t("set.convo.tg.sent"), "ok"), (e) => say(String(e), "oops"))
  );
  $("clip-wipe").addEventListener("click", () =>
    invoke("clip_wipe").then(() => say(t("set.clip.wiped"), "ok"), (e) => say(String(e), "oops"))
  );
  loadUsage();
  $("brook_watch_clipboard").addEventListener("change", (e) => save({ brook_watch_clipboard: e.target.checked }));
  $("sfx_volume").addEventListener("input", (e) => { $("sfx-volume-value").textContent = `${e.target.value}%`; });
  $("sfx_volume").addEventListener("change", (e) => save({ sfx_volume: Number(e.target.value) }));
  $("sfx-test").addEventListener("click", () => invoke("sfx_preview", { volume: Number($("sfx_volume").value) }).catch((e) => say(String(e), "oops")));
  $("tts_speed").addEventListener("input", (e) => { $("tts-speed-value").textContent = t("set.tts_speed.value", { speed: e.target.value }); });
  $("tts_speed").addEventListener("change", (e) => save({ tts_speed: Number(e.target.value) }));
  $("read_answers").addEventListener("change", (e) => save({ read_answers: e.target.checked }));
  $("provider_fallback").addEventListener("change", (e) => save({ provider_fallback: e.target.checked }));
  $("read_along").addEventListener("change", (e) => save({ read_along: e.target.checked }));
  $("guide_enabled").addEventListener("change", (e) => save({ guide_enabled: e.target.checked }));
  $("guide_voice").addEventListener("change", (e) => save({ guide_voice: e.target.checked }));
  for (const b of document.querySelectorAll("#guide_mode [data-mode]")) b.addEventListener("click", () => save({ guide_mode: b.dataset.mode }));
  for (const b of document.querySelectorAll("#guide_style [data-style]")) b.addEventListener("click", () => save({ guide_style: b.dataset.style }));
  let stopDemo = () => {};
  for (const b of document.querySelectorAll("#guide_text [data-text]")) {
    b.addEventListener("click", () => {
      save({ guide_text: b.dataset.text });
      stopDemo(); // the preview writes a sample line in the picked way, at Guide's real speed
      const text = t("guide_text.demo");
      stopDemo = typeOut($("guide_text_demo"), text, b.dataset.text, 250 + 18 * [...text].length);
    });
  }
  $("tts-preview").addEventListener("click", () => invoke("preview_speech", { text: t("set.tts_preview.text") }).catch((e) => say(String(e), "oops")));
  $("mic").addEventListener("change", (e) => save({ mic: e.target.value }));
  $("voice_input").addEventListener("change", async (e) => { await save({ voice_input: e.target.value }); showLocalVoice(); });
  $("voice-local-get").addEventListener("click", getLocalVoice);
  $("voice-local-remove").addEventListener("click", async () => {
    try {
      await invoke("local_voice_remove");
      localVoice = { ...localVoice, ready: false };
    } catch (e) {
      say(String(e), "oops");
    }
    showLocalVoice();
  });
  window.__TAURI__.event.listen("voice://local_progress", ({ payload }) => {
    if (localVoice.installing) showLocalVoice(Math.round((100 * payload.done) / Math.max(1, payload.total)));
  });
  loadLocalVoice();
  $("provider").addEventListener("change", (e) => save({ provider: e.target.value, model: "" }));
  $("show").addEventListener("change", (e) => save({ show_pebble: e.target.checked }));
  $("crash").addEventListener("change", (e) => save({ crash_reports: e.target.checked }));
  $("dock").addEventListener("change", (e) => save({ dock: e.target.value }));
  $("menu_style").addEventListener("change", (e) => save({ menu_style: e.target.value }));
  $("pebble_drop").addEventListener("change", (e) => save({ pebble_drop: e.target.checked }).then(fillDrop));
  $("pebble_drop_catch").addEventListener("change", (e) => save({ pebble_drop_catch: e.target.value }));
  wireSeats();
  $("highlight_mouse").addEventListener("change", (e) => save({ highlight_mouse: e.target.value }));
  $("life_personality").addEventListener("change", (e) => {
    if (e.target.value === "custom") return saveLifeCustom(lifeEffective().on, lifeEffective().energy);
    save({ pebble_life: { ...(cur.pebble_life ?? {}), personality: e.target.value } });
  });
  $("life-groups").addEventListener("change", (e) => {
    const c = e.target.closest("[data-life]");
    if (!c) return;
    const { on, energy } = lifeEffective();
    c.checked ? on.add(c.dataset.life) : on.delete(c.dataset.life);
    saveLifeCustom(on, energy);
  });
  $("life_energy").addEventListener("change", (e) => saveLifeCustom(lifeEffective().on, Number(e.target.value)));
  $("life-moves").addEventListener("click", (e) => {
    const b = e.target.closest("[data-move]");
    if (b) invoke("pebble_play", { name: b.dataset.move }).catch((err) => say(String(err), "oops"));
  });
  $("model").addEventListener("change", (e) => save({ model: e.target.value }));
  $("model-text").addEventListener("change", (e) => save({ model: e.target.value.trim() }));
  $("key-test").addEventListener("click", testKey);
  $("key-save").addEventListener("click", saveKey);
  $("key").addEventListener("keydown", (e) => e.key === "Enter" && saveKey());
  $("key-delete").addEventListener("click", deleteKey);
  $("history-delete").addEventListener("click", deleteHistory);
  $("history-wipe").addEventListener("click", deleteHistory);
  $("history-q").addEventListener("input", loadHistory);
  $("tutorial").addEventListener("click", () => invoke("replay_tutorial"));
  $("backup-export").addEventListener("click", exportBackup);
  $("backup-import").addEventListener("click", () => $("backup-file").click());
  $("backup-file").addEventListener("change", pickedBackup);
  $("backup-apply").addEventListener("click", applyBackup);
  $("backup-cancel").addEventListener("click", () => {
    backupText = null;
    $("backup-preview").hidden = true;
  });
  $("feedback").addEventListener("click", () => invoke("feedback_send").catch((e) => say(String(e), "oops")));
  $("check-run").addEventListener("click", runChecks);
  await keyStatus();
  await loadModels();
  await loadMics();
  await loadAutostart();
  watchNames();
  document.body.dataset.ready = "1";
}

main().catch((e) => say(String(e), "oops"));
