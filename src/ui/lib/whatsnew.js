// "What's new": the changes in this version, shown once after an update (#79). Esc closes it.
import { init, t, apply } from "../i18n.js";

const { invoke } = window.__TAURI__.core;
const $ = (id) => document.getElementById(id);

const close = () => invoke("whatsnew_close");

async function main() {
  const s = await invoke("get_settings");
  await init(s.ui_lang);
  apply();
  const version = await invoke("whatsnew_version");
  $("ver").textContent = t("whatsnew.version", { version: version ?? "" });
  // whatsnew.item1, item2, ... until one is missing.
  for (let i = 1; i < 10; i++) {
    const key = `whatsnew.item${i}`;
    if (t(key) === key) break;
    const li = document.createElement("li");
    li.textContent = t(key);
    $("items").append(li);
  }
  $("close").addEventListener("click", close);
  document.addEventListener("keydown", (e) => {
    if (e.key === "Escape") close();
  });
  $("close").focus();
  document.body.dataset.ready = "1";
}

main();
