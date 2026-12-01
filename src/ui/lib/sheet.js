// The shortcut cheat sheet beside Kumo (#76). Rust says sheet://show each time Ctrl+Alt is held;
// the rows are read fresh then, so changed shortcuts show at once.
import { init, t, apply } from "../i18n.js";

const { invoke } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;
const $ = (id) => document.getElementById(id);

async function fill() {
  const s = await invoke("get_settings");
  await init(s.ui_lang);
  apply();
  const rows = (await invoke("sheet_rows")) ?? [];
  $("rows").replaceChildren(
    ...rows.map((r) => {
      const li = document.createElement("li");
      const name = document.createElement("span");
      name.textContent = t(r.id);
      const keys = document.createElement("kbd");
      keys.textContent = r.keys;
      li.append(name, keys);
      return li;
    })
  );
  document.body.dataset.ready = "1";
}

listen("sheet://show", fill);
fill();
