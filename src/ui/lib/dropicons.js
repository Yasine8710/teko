// The Kumo drop ring's icons, shared by the ring (drop.js) and Settings > Kumo (settings.js).
// Built-ins by id; the person's own actions by kind ("ai" or "open").
export const P = {
  chat: "M5 5h14a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2h-8l-5 4v-4H5a2 2 0 0 1-2-2V7a2 2 0 0 1 2-2z M8 10h8 M8 13h5",
  smart: "M12 3l1.8 5.2L19 10l-5.2 1.8L12 17l-1.8-5.2L5 10l5.2-1.8z M19 16l.7 2 2 .7-2 .7-.7 2-.7-2-2-.7 2-.7z",
  shred: "M6 3h9l3 3v6H6z M7 15v6 M10 15v4 M13 15v6 M16 15v3",
  tidy: "M3 7h6l2 2h10v10H3z M9 14h7 M13 11l3 3-3 3",
  zip: "M4 8l8-4 8 4v9l-8 4-8-4z M4 8l8 4 8-4 M12 12v9",
  copypath: "M10 14a4 4 0 0 0 5.6 0l3-3a4 4 0 0 0-5.6-5.6l-1 1 M14 10a4 4 0 0 0-5.6 0l-3 3a4 4 0 0 0 5.6 5.6l1-1",
  text: "M4 8V4h4 M16 4h4v4 M20 16v4h-4 M8 20H4v-4 M8 9h8 M12 9v7",
  read: "M4 9h4l5-4v14l-5-4H4z M16 9a4 4 0 0 1 0 6 M18.5 6.5a8 8 0 0 1 0 11",
  ai: "M12 3l1.8 4.7L18.5 9.5l-4.7 1.8L12 16l-1.8-4.7L5.5 9.5l4.7-1.8z M18 15l.8 2.2L21 18l-2.2.8L18 21l-.8-2.2L15 18l2.2-.8z",
  open: "M14 4h6v6 M20 4l-9 9 M18 14v5a1 1 0 0 1-1 1H5a1 1 0 0 1-1-1V7a1 1 0 0 1 1-1h5",
  plus: "M12 5v14 M5 12h14",
};

/** Built-in ring actions, in their default order of appearance. */
export const BUILT_INS = ["chat", "shred", "tidy", "zip", "copypath", "text", "read"];
export const DEFAULT_RING = ["chat", "shred", "tidy", "zip", "text"];
/** Ask anything: always in the ring (it can be renamed and moved, never removed). */
export const ALWAYS = "chat";
export const MAX_RING = 6;

/** The icon for `id` (a built-in) or for an own action of `kind`. */
export const icon = (id, kind) => `<svg class="ic" viewBox="0 0 24 24" aria-hidden="true"><path d="${P[id] ?? P[kind] ?? P.ai}"/></svg>`;
