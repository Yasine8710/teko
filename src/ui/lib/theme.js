// Every window links this: the theme setting (light, dark or system) becomes data-theme on <html>,
// and changes made in Settings arrive live. With no attribute, theme.css follows Windows.
const tauri = window.__TAURI__;

function set(theme) {
  const t = theme === "light" || theme === "dark" ? theme : "system";
  document.documentElement.dataset.theme = t;
}

tauri?.core
  ?.invoke("get_settings")
  .then((s) => set(s?.theme))
  .catch(() => {});
tauri?.event?.listen("theme://changed", ({ payload }) => set(payload));
