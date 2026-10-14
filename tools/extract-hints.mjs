// Extract Archi's element hints (com.archimatetool.help, MIT licence) into web/src/hints/hints.json.
// Usage: node tools/extract-hints.mjs   (needs the sources clone, tools/clone-sources.ps1)
// Output: { "<ClassName>": { title, summary, html } } and the licence next to it.

import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const help = path.join(root, "sources/archi/com.archimatetool.help");
const out = path.join(root, "web/src/hints");

const plugin = fs.readFileSync(path.join(help, "plugin.xml"), "utf8");
const props = Object.fromEntries(
  fs
    .readFileSync(path.join(help, "plugin.properties"), "utf8")
    .split(/\r?\n/)
    .filter((l) => l.includes("=") && !l.startsWith("#"))
    .map((l) => [l.slice(0, l.indexOf("=")).trim(), l.slice(l.indexOf("=") + 1).trim()]),
);

/** Keep simple formatting only: p, b, i, em, strong, h2, ul, ol, li, br; drop everything else but its text. */
function sanitize(html) {
  return html
    .replace(/<(script|style)[\s\S]*?<\/\1>/gi, "")
    .replace(/<(\/?)(\w+)[^>]*>/g, (_m, close, tag) => (/^(p|b|i|em|strong|h2|ul|ol|li|br)$/i.test(tag) ? `<${close}${tag.toLowerCase()}>` : ""))
    .replace(/\s+/g, " ")
    .replace(/> </g, "><")
    .trim();
}

const text = (html) => html.replace(/<[^>]+>/g, "").replace(/&amp;/g, "&").replace(/&lt;/g, "<").replace(/&gt;/g, ">").replace(/&quot;/g, '"').replace(/\s+/g, " ").trim();

const hints = {};
for (const m of plugin.matchAll(/<hint\s+className="([^"]+)"\s+file="([^"]+)"\s+title="([^"]+)"/g)) {
  const [, className, file, titleKey] = m;
  const title = titleKey.startsWith("%") ? props[titleKey.slice(1)] ?? titleKey : titleKey;
  const page = fs.readFileSync(path.join(help, file), "utf8");
  const body = page.match(/<body[^>]*>([\s\S]*?)<\/body>/i)?.[1] ?? "";
  const html = sanitize(body);
  const first = html.match(/<p>([\s\S]*?)<\/p>/)?.[1] ?? "";
  hints[className] = { title, summary: text(first), html };
}

fs.mkdirSync(out, { recursive: true });
fs.writeFileSync(path.join(out, "hints.json"), JSON.stringify(hints, null, 1) + "\n");
fs.copyFileSync(path.join(help, "LICENSE.txt"), path.join(out, "LICENSE-archi-hints.txt"));
console.log(`${Object.keys(hints).length} hints -> web/src/hints/hints.json`);
console.log(Object.keys(hints).join(" "));
