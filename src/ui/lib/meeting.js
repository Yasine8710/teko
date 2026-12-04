// The red pill while Teko records a meeting (#121): the time so far and Stop.
import { init, t, apply } from "../i18n.js";
const { invoke } = window.__TAURI__.core;
const s = await invoke("get_settings").catch(() => null);
await init(s?.ui_lang || "en");
apply();
const clock = document.getElementById("clock");
const tick = async () => {
  const s = await invoke("meeting_elapsed").catch(() => null);
  if (s == null) return;
  const h = Math.floor(s / 3600), m = Math.floor((s % 3600) / 60), sec = String(s % 60).padStart(2, "0");
  clock.textContent = h ? `${h}:${String(m).padStart(2, "0")}:${sec}` : `${m}:${sec}`;
};
tick();
setInterval(tick, 1000);
document.getElementById("stop").addEventListener("click", async (e) => {
  const b = e.currentTarget;
  b.disabled = true;
  b.textContent = t("meeting.stopping");
  await invoke("meeting_stop");
});
document.body.dataset.ready = "1";
