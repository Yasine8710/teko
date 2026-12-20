// Every UI string goes through t(key). Strings live in i18n/<lang>.json; English is the fallback.
const LANGS = ["en", "fr", "ar", "es", "de", "fa", "tr", "zh"];
let strings = {};
let fallback = {};

async function load(lang) {
  try {
    const r = await fetch(new URL(`./i18n/${lang}.json`, import.meta.url));
    return r.ok ? await r.json() : {};
  } catch {
    return {};
  }
}

/** Loads `lang` (a region suffix like fr-FR is fine) and sets lang/dir on <html>. */
export async function init(lang = "en") {
  const base = String(lang).split(/[-_]/)[0].toLowerCase();
  const code = LANGS.includes(base) ? base : "en";
  fallback = await load("en");
  strings = code === "en" ? fallback : await load(code);
  document.documentElement.lang = code;
  document.documentElement.dir = code === "ar" || code === "fa" ? "rtl" : "ltr";
}

/** The string for `key` with {name} placeholders filled. A missing key shows the key itself. */
export function t(key, vars = {}) {
  const s = strings[key] ?? fallback[key] ?? key;
  return s.replace(/\{(\w+)\}/g, (m, k) => (k in vars ? String(vars[k]) : m));
}

/** Fills [data-i18n] text and [data-i18n-placeholder] / [data-i18n-title] attributes. */
export function apply(root = document) {
  for (const el of root.querySelectorAll("[data-i18n]")) el.textContent = t(el.dataset.i18n);
  for (const el of root.querySelectorAll("[data-i18n-placeholder]"))
    el.placeholder = t(el.dataset.i18nPlaceholder);
  for (const el of root.querySelectorAll("[data-i18n-title]")) el.title = t(el.dataset.i18nTitle);
}
