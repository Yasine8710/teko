// Writes mascot mood SVGs for the site from data/brand, the same splice the app does
// (teko-pebble mascot.rs mood_svg): master with its eyes group replaced, then extra.<mood>.
import { readFileSync, writeFileSync, mkdirSync, copyFileSync } from "node:fs";
const root = new URL("../../", import.meta.url).pathname.replace(/^\/(\w:)/, "$1");
const out = `${root}site/public/mascots/`;
mkdirSync(out, { recursive: true });
const MOODS = ["idle", "listening", "thinking", "happy", "oops", "sleeping"];
for (const m of ["kumo", "mochi", "nova", "sprout"]) {
  const master = readFileSync(`${root}data/brand/mascots/${m}.svg`, "utf8");
  const parts = Object.fromEntries(readFileSync(`${root}data/brand/mascots/${m}.parts`, "utf8")
    .split(/\r?\n/).filter(Boolean).map((l) => [l.slice(0, l.indexOf("\t")), l.slice(l.indexOf("\t") + 1)]));
  const start = master.indexOf('  <g id="eyes"');
  const end = master.indexOf("</g>", master.indexOf('<g id="eyes"')) + "</g>\n".length;
  if (start < 0 || end < start) throw new Error(`${m}: no eyes group`);
  const splice = (inner, extra) =>
    master.slice(0, start) + `  <g id="eyes" fill="${parts.fill}">\n    ${inner}\n  </g>\n` + (extra ? `  ${extra}\n` : "") + master.slice(end);
  for (const mood of MOODS) {
    const inner = parts[`eyes.${mood}`];
    if (!inner) throw new Error(`${m}: no eyes.${mood}`);
    writeFileSync(`${out}${m}-${mood}.svg`, splice(inner, parts[`extra.${mood}`]));
  }
  writeFileSync(`${out}${m}-blink.svg`, splice(parts["blink.idle"] ?? parts["face.shut"]));
}
for (const mood of MOODS) copyFileSync(`${root}knowledge/brand/pebble-${mood}.svg`, `${out}pebble-${mood}.svg`);
mkdirSync(`${root}site/public/brand`, { recursive: true });
for (const f of ["wordmark.svg", "wordmark-night.svg"]) copyFileSync(`${root}knowledge/brand/${f}`, `${root}site/public/brand/${f}`);
console.log("ok", MOODS.length * 5 + 4, "mascot files");
