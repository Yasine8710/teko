// Conversation takeover card ("Knock"). Rust shows this window above Kumo and sends
// convo://ask: someone wrote first (or Teko needs the person's word) and Teko waits for a yes.
// The person answers here or on their phone; the first answer wins (convo://settled hides it).
// The person can also type the reply: Teko sends it from its hidden window (convo_reply).
// The window takes the keyboard only once the reply box is clicked (convo_focus).
// convo://pill lists the chats Teko is holding ("Teko is talking with Sara").
import { init, t } from "../i18n.js";

const { invoke } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;
const $ = (id) => document.getElementById(id);
const REDUCED = matchMedia("(prefers-reduced-motion: reduce)").matches;
const APPS = { whatsapp: "WhatsApp", instagram: "Instagram", messenger: "Messenger", telegram: "Telegram" };

let shown = null; // the request on screen: { id, app, name, first, ask, draft }

function show(req) {
  shown = req;
  const card = $("card");
  $("av").dataset.app = req.app;
  $("initial").textContent = (req.name || "?").trim().charAt(0).toUpperCase();
  const asked = req.ask || req.draft; // Teko waits for the person's words, not a yes
  $("who-name").textContent = asked ? req.name : t("convo.wrote", { name: req.name });
  $("who-app").textContent = t("convo.where", { app: APPS[req.app] ?? req.app });
  const words = $("first-words");
  words.textContent = req.first ?? "";
  // Short messages type themselves in; long ones just appear (and wrap).
  const short = (req.first ?? "").length <= 34;
  words.classList.toggle("typing", short && !REDUCED);
  card.style.setProperty("--type-steps", String(Math.max(1, (req.first ?? "").length)));
  card.style.setProperty("--type-ms", `${Math.min(1.4, 0.04 * (req.first ?? "").length + 0.3)}s`);
  $("ask").hidden = !asked;
  $("ask").textContent = req.draft ? t("convo.draft_ask") : (req.ask ?? "");
  $("mine").textContent = asked ? t("convo.later") : t("convo.mine");
  $("teko").textContent = asked ? t("convo.open_chat") : t("convo.teko");
  // Draft mode (#145): Teko's reply sits in the box; Send sends it, or the person changes it first.
  $("reply").value = req.draft ?? "";
  $("send").disabled = !req.draft;
  card.hidden = false;
  card.classList.remove("in", "out");
  void card.offsetWidth;
  card.classList.add("in");
}

async function hide() {
  const card = $("card");
  if (card.hidden) return;
  const leaving = shown;
  shown = null;
  card.classList.remove("in");
  card.classList.add("out");
  await new Promise((r) => setTimeout(r, REDUCED ? 0 : 220));
  if (shown && shown !== leaving) return; // a new request came in while this one left
  card.hidden = true;
  card.classList.remove("out");
  $("reply").blur();
  invoke("convo_focus", { on: false }).catch(() => {});
}

function answer(yes) {
  if (!shown) return;
  const id = shown.id;
  hide();
  invoke("convo_answer", { id, yes }).catch(() => {});
}

async function typeReply() {
  if (document.activeElement === $("reply")) return;
  await invoke("convo_focus", { on: true }).catch(() => {});
  $("reply").focus();
}

function sendReply(e) {
  e.preventDefault();
  const words = $("reply").value.trim();
  if (!shown || !words) return;
  const id = shown.id;
  hide();
  invoke("convo_reply", { id, words }).catch(() => {});
}

function pill(list) {
  const p = $("pill");
  p.hidden = !list.length;
  if (!list.length) return;
  $("pill-words").textContent = list.length === 1 ? t("convo.talking", { name: list[0].name }) : t("convo.talking_many", { n: list.length });
}

await init();
$("mine").addEventListener("click", () => answer(false));
$("teko").addEventListener("click", () => answer(true));
$("reply").placeholder = t("convo.reply");
$("reply").setAttribute("aria-label", t("convo.reply"));
$("send").setAttribute("aria-label", t("convo.send"));
$("reply").addEventListener("pointerdown", typeReply);
$("reply").addEventListener("input", () => ($("send").disabled = !$("reply").value.trim()));
$("reply-form").addEventListener("submit", sendReply);
$("pill").addEventListener("click", () => invoke("convo_stop_all").catch(() => {}));
await listen("convo://ask", ({ payload }) => show(payload));
await listen("convo://settled", ({ payload }) => shown?.id === payload?.id && hide());
await listen("convo://pill", ({ payload }) => pill(payload ?? []));
const now = await invoke("convo_scene").catch(() => null);
if (now?.ask) show(now.ask);
pill(now?.active ?? []);
document.body.dataset.ready = "1";
