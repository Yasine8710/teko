// Settings window: five tabs, every change saves at once, "Check my PC" runs the self-tests.
import { init, t, apply } from "../i18n.js";

const { invoke } = window.__TAURI__.core;
const $ = (id) => document.getElementById(id);

const CHECKS = ["capture", "ocr", "mic", "speaker", "search", "provider", "internet"];
const MODIFIER_CODES = /^(Control|Shift|Alt|Meta)(Left|Right)$/;

let cur = null; // the settings in force
let busy = false;

function say(text, kind = "") {
  const m = $("msg");
  m.textContent = text;
  m.className = `msg ${kind}`;
}

function fill() {
  $("shortcut").textContent = cur.shortcut;
  $("lang").value = cur.ui_lang;
  $("provider").value = cur.provider;
  $("show").checked = cur.show_pebble;
  $("dock").value = cur.dock;
}

/** Saves `patch` on top of the settings in force. On refusal the form snaps back. */
async function save(patch) {
  if (busy) return;
  busy = true;
  try {
    cur = await invoke("save_settings", { new: { ...cur, ...patch } });
    say(t("msg.saved"), "ok");
    if (patch.ui_lang) await relabel();
  } catch (e) {
    say(String(e), "oops");
  } finally {
    busy = false;
    fill();
    await keyStatus();
  }
}

async function relabel() {
  await init(cur.ui_lang);
  apply();
}

function showTab(name) {
  for (const b of document.querySelectorAll("[data-tab]")) b.setAttribute("aria-selected", String(b.dataset.tab === name));
  for (const s of document.querySelectorAll("section")) s.hidden = s.id !== name;
  say("");
}

/** "Ctrl+Shift+Space" from a keydown, or null while only modifiers are down. */
function accel(e) {
  if (MODIFIER_CODES.test(e.code)) return null;
  const mods = [e.ctrlKey && "Ctrl", e.altKey && "Alt", e.shiftKey && "Shift", e.metaKey && "Super"].filter(Boolean);
  const k = e.code.replace(/^Key/, "").replace(/^Digit/, "");
  return mods.length ? [...mods, k].join("+") : "";
}

function listenForShortcut() {
  const btn = $("shortcut");
  btn.classList.add("listening");
  btn.textContent = t("set.shortcut.press");
  const done = () => {
    btn.classList.remove("listening");
    btn.removeEventListener("keydown", onKey);
    btn.removeEventListener("blur", done);
    btn.textContent = cur.shortcut;
  };
  const onKey = (e) => {
    e.preventDefault();
    if (e.key === "Escape") return done();
    const a = accel(e);
    if (a === null) return;
    if (a === "") return say(t("set.shortcut.needs_modifier"), "oops");
    done();
    save({ shortcut: a });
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

async function saveKey() {
  const input = $("key");
  const key = input.value.trim();
  if (!key) return;
  try {
    await invoke("set_key", { provider: cur.provider, key });
    input.value = "";
    say(t("msg.key_saved"), "ok");
  } catch (e) {
    say(String(e), "oops");
  }
  await keyStatus();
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

async function main() {
  cur = await invoke("get_settings");
  await relabel();
  fill();
  for (const b of document.querySelectorAll("[data-tab]")) b.addEventListener("click", () => showTab(b.dataset.tab));
  showTab("general");
  $("shortcut").addEventListener("click", listenForShortcut);
  $("lang").addEventListener("change", (e) => save({ ui_lang: e.target.value }));
  $("provider").addEventListener("change", (e) => save({ provider: e.target.value, model: "" }));
  $("show").addEventListener("change", (e) => save({ show_pebble: e.target.checked }));
  $("dock").addEventListener("change", (e) => save({ dock: e.target.value }));
  $("key-save").addEventListener("click", saveKey);
  $("key").addEventListener("keydown", (e) => e.key === "Enter" && saveKey());
  $("key-delete").addEventListener("click", deleteKey);
  $("check-run").addEventListener("click", runChecks);
  await keyStatus();
  document.body.dataset.ready = "1";
}

main().catch((e) => say(String(e), "oops"));
