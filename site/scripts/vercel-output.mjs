// Writes .vercel/output (Build Output API v3) from dist/ and the headers in vercel.json.
// Needed because `vercel build` cannot install its builders on Windows without symlink rights,
// and a remote build cannot see ../data and ../src/ui. Deploy: vercel deploy --prebuilt --prod
import { cpSync, mkdirSync, readFileSync, rmSync, writeFileSync, existsSync } from "node:fs";

if (!existsSync("dist/index.html")) throw new Error("run npm run build first");
const cfg = JSON.parse(readFileSync("vercel.json", "utf8"));
const out = ".vercel/output";
rmSync(out, { recursive: true, force: true });
mkdirSync(`${out}/static`, { recursive: true });
cpSync("dist", `${out}/static`, { recursive: true });
// vercel.json sources use path-to-regexp groups like "/(.*)", which are valid regex here too.
const routes = cfg.headers.map((h) => ({
  src: h.source.replace(/^\//, "^/") + "$",
  headers: Object.fromEntries(h.headers.map((x) => [x.key, x.value])),
  continue: true,
}));
routes.push({ handle: "filesystem" });
writeFileSync(`${out}/config.json`, JSON.stringify({ version: 3, routes }, null, 2));
console.log("ok", routes.length - 1, "header rules");
