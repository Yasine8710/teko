// Shows the saved crash report exactly as it would be sent, and lets the person decide.
import { init, t, apply } from "../i18n.js";

const { invoke } = window.__TAURI__.core;
const $ = (id) => document.getElementById(id);

async function main() {
  const s = await invoke("get_settings");
  await init(s.ui_lang);
  apply();
  const text = await invoke("crash_pending");
  $("report").textContent = text ?? "";
  if (!text) $("send").disabled = $("copy").disabled = true;
  $("send").addEventListener("click", () => invoke("crash_send").catch((e) => ($("msg").textContent = String(e))));
  $("discard").addEventListener("click", () => invoke("crash_discard"));
  $("copy").addEventListener("click", () =>
    navigator.clipboard
      .writeText($("report").textContent)
      .then(() => ($("copy").textContent = t("crash.copied")))
      .catch((e) => ($("msg").textContent = String(e))),
  );
  document.body.dataset.ready = "1";
}

main().catch((e) => ($("msg").textContent = String(e)));
