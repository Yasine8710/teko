// The pill at the top: the red one while Teko records a meeting (#121), time so far; or focus
// time's (#127, focus.html: body data-kind="focus"), time left. Stop is on both.
import { init, t, apply } from "../i18n.js";
const { invoke } = window.__TAURI__.core;
const s = await invoke("get_settings").catch(() => null);
await init(s?.ui_lang || "en");
apply();
const kind = document.body.dataset.kind === "focus" ? "focus" : "meeting";
const clock = document.getElementById("clock");
const words = document.getElementById("words");
/** The first seconds of a meeting say to tell the others (#185); then "Teko is taking notes". */
const CONSENT_SECS = 10;
const consent = (on) => {
  if (document.body.classList.contains("consent") === on) return;
  document.body.classList.toggle("consent", on);
  words.classList.toggle("consent", on);
  words.textContent = t(on ? "meeting.consent" : "meeting.on");
};
const tick = async () => {
  const s = await invoke(`${kind}_elapsed`).catch(() => null);
  if (s == null) return;
  if (kind === "meeting") consent(s < CONSENT_SECS);
  const h = Math.floor(s / 3600), m = Math.floor((s % 3600) / 60), sec = String(s % 60).padStart(2, "0");
  clock.textContent = h ? `${h}:${String(m).padStart(2, "0")}:${sec}` : `${m}:${sec}`;
};
tick();
setInterval(tick, 1000);
document.getElementById("stop").addEventListener("click", async (e) => {
  const b = e.currentTarget;
  b.disabled = true;
  b.textContent = t("meeting.stopping");
  await invoke(`${kind}_stop`);
});
document.body.dataset.ready = "1";
