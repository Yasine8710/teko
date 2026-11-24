// A searchable language list: type to filter, arrows and Enter to choose, Esc to cancel.
// The matching lives in Rust (`search_languages`) so Settings and the bubble can never disagree.
import { t } from "../i18n.js";

const { invoke } = window.__TAURI__.core;

/**
 * @param {{ allowAuto?: boolean, onPick: (name: string) => void, onCancel?: () => void }} opts
 *   onPick gets the English language name, or "" for "Same as my language" (allowAuto).
 */
export function createLangPicker({ allowAuto = false, onPick, onCancel = () => {} }) {
  const root = document.createElement("div");
  root.className = "langpick";
  const input = document.createElement("input");
  input.type = "search";
  input.autocomplete = "off";
  input.spellcheck = false;
  input.setAttribute("role", "combobox");
  input.setAttribute("aria-expanded", "true");
  input.setAttribute("aria-label", t("lang.search"));
  input.placeholder = t("lang.search");
  const list = document.createElement("div");
  list.className = "langpick-list";
  list.setAttribute("role", "listbox");
  root.append(input, list);

  let items = [];
  let active = 0;
  let seq = 0; // an older search that answers late is ignored

  function render() {
    list.replaceChildren();
    if (!items.length) {
      const none = document.createElement("div");
      none.className = "langpick-none";
      none.textContent = t("lang.none");
      list.append(none);
      return;
    }
    items.forEach((l, i) => {
      const b = document.createElement("button");
      b.type = "button";
      b.className = `langpick-item${i === active ? " on" : ""}`;
      b.setAttribute("role", "option");
      b.setAttribute("aria-selected", String(i === active));
      b.tabIndex = -1;
      const name = document.createElement("span");
      name.textContent = l.auto ? t("lang.auto") : l.name;
      b.append(name);
      if (!l.auto && l.native !== l.name) {
        const native = document.createElement("span");
        native.className = "native";
        native.dir = "auto";
        native.textContent = l.native;
        b.append(native);
      }
      b.addEventListener("click", () => onPick(l.auto ? "" : l.name));
      list.append(b);
    });
    list.querySelector(".on")?.scrollIntoView({ block: "nearest" });
  }

  async function load(query) {
    const mine = ++seq;
    const found = await invoke("search_languages", { query });
    if (mine !== seq) return;
    items = [...(allowAuto && !query.trim() ? [{ auto: true }] : []), ...found];
    active = 0;
    render();
  }

  input.addEventListener("input", () => load(input.value));
  input.addEventListener("keydown", (e) => {
    if (e.key === "ArrowDown" || e.key === "ArrowUp") {
      e.preventDefault();
      active = Math.max(0, Math.min(items.length - 1, active + (e.key === "ArrowDown" ? 1 : -1)));
      render();
    } else if (e.key === "Enter") {
      e.preventDefault();
      const l = items[active];
      if (l) onPick(l.auto ? "" : l.name);
    } else if (e.key === "Escape") {
      e.preventDefault();
      e.stopPropagation(); // the window's own Esc must not also close
      onCancel();
    }
  });

  return {
    el: root,
    /** Clears the search, lists everything and focuses the box. Resolves when the list is drawn. */
    async open() {
      input.value = "";
      await load("");
      input.focus();
    },
  };
}
