// Icons for the choice menu and for custom actions (#260): 24x24 strokes, drawn with
// `fill: none; stroke: currentColor`. The custom-action set matches `teko_core::actions::ICONS`.

const SVG = "http://www.w3.org/2000/svg";

export const ICON = {
  fix: "M5 13l4 4L19 7",
  rewrite: "M4 20l4-1 11-11-3-3L5 16zM14 6l3 3",
  translate: "M4 5h9M8 3v2M6 9c1 3 3 5 6 6M12 5c-1 4-3 7-6 9M13 20l4-9 4 9M14.5 17h5",
  explain: "M9 18h6M10 21h4M12 3a6 6 0 00-4 10c1 1 1 2 1 3h6c0-1 0-2 1-3a6 6 0 00-4-10z",
  summarize: "M4 6h16M4 12h11M4 18h7",
  simplify: "M6 9h12M6 15h8",
  examples: "M7 7h4v4H8c0 2 1 3 3 3M15 7h4v4h-3c0 2 1 3 3 3",
  synonyms: "M4 7h4l8 10h4M4 17h4l3-4M16 7h4M18 5l2 2-2 2M18 15l2 2-2 2",
  ask: "M4 5h16v11H9l-5 4z",
  screen: "M4 8V5h3M17 5h3v3M20 16v3h-3M7 19H4v-3M9 12h6",
  download: "M12 4v11M7 11l5 5 5-5M5 19h14",
  screentext: "M4 8V5h3M17 5h3v3M20 16v3h-3M7 19H4v-3M8 10h8M8 14h5",
  screenshot: "M4 8h3l2-3h6l2 3h3v11H4zM12 11a3.5 3.5 0 100 7 3.5 3.5 0 000-7z",
  command: "M12 3a3 3 0 013 3v5a3 3 0 01-6 0V6a3 3 0 013-3zM6 11a6 6 0 0012 0M12 17v4",
  finder: "M10 4a6 6 0 100 12 6 6 0 000-12zM15 15l5 5",
  custom: "M12 3l1.8 5.2L19 10l-5.2 1.8L12 17l-1.8-5.2L5 10l5.2-1.8z",
  globe: "M12 3a9 9 0 100 18 9 9 0 000-18zM3 12h18M12 3c2.5 2.5 3.5 5.5 3.5 9s-1 6.5-3.5 9M12 3c-2.5 2.5-3.5 5.5-3.5 9s1 6.5 3.5 9",
  search: "M10 4a6 6 0 100 12 6 6 0 000-12zM15 15l5 5M8 10h4",
  app: "M4 5h16v14H4zM4 9h16M7 7h.01M10 7h.01",
  keyboard: "M3 7h18v10H3zM7 11h.01M11 11h.01M15 11h.01M8 14h8",
  folder: "M3 6h6l2 2h10v11H3z",
  mail: "M3 6h18v12H3zM3 7l9 6 9-6",
  code: "M9 8l-4 4 4 4M15 8l4 4-4 4M13 6l-2 12",
  music: "M9 18V6l10-2v12M9 18a2.5 2.5 0 11-5 0 2.5 2.5 0 015 0zM19 16a2.5 2.5 0 11-5 0 2.5 2.5 0 015 0z",
  star: "M12 3l2.7 5.6 6.1.9-4.4 4.3 1 6.1L12 17l-5.4 2.9 1-6.1-4.4-4.3 6.1-.9z",
  heart: "M12 20s-7-4.4-7-10a4 4 0 017-2.6A4 4 0 0119 10c0 5.6-7 10-7 10z",
  bolt: "M13 3L5 13h6l-1 8 8-10h-6z",
  link: "M10 14a4 4 0 005.7 0l3-3a4 4 0 00-5.7-5.7l-1 1M14 10a4 4 0 00-5.7 0l-3 3a4 4 0 005.7 5.7l1-1",
  calendar: "M4 6h16v14H4zM4 10h16M8 3v4M16 3v4",
  book: "M5 4h11a3 3 0 013 3v13H8a3 3 0 01-3-3zM5 17a3 3 0 013-3h11",
  chat: "M4 5h16v11H9l-5 4zM8 10h8M8 13h5",
  camera: "M4 8h3l2-3h6l2 3h3v11H4zM12 11a3.5 3.5 0 100 7 3.5 3.5 0 000-7z",
};

/** The icons a custom action can wear, in picker order (same list as the Rust side). */
export const CUSTOM_ICONS = [
  "custom", "ask", "explain", "summarize", "rewrite", "translate", "finder", "download",
  "globe", "search", "app", "keyboard", "folder", "mail", "code", "music", "star", "heart",
  "bolt", "link", "calendar", "book", "chat", "camera",
];

/** The default icon for what a custom action does. */
export const DOES_ICON = { ai: "custom", website: "globe", program: "app", keys: "keyboard" };

export function actionIcon(id) {
  const svg = document.createElementNS(SVG, "svg");
  svg.setAttribute("viewBox", "0 0 24 24");
  svg.setAttribute("aria-hidden", "true");
  const path = document.createElementNS(SVG, "path");
  path.setAttribute("d", ICON[id] ?? ICON.custom);
  svg.append(path);
  return svg;
}
