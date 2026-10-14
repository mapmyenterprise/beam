// Lists the UI texts (t("...") keys and the static texts of index.html) and the ones a language
// file lacks. Contributors run it after adding texts or a language:
//   node tools/i18n-check.mjs [lang]          missing translations (default: de)
//   node tools/i18n-check.mjs --unwrapped     capitalised string literals not passed through t()
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const web = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const src = path.join(web, "src");

function files(dir) {
  return fs.readdirSync(dir, { withFileTypes: true }).flatMap((e) => {
    const p = path.join(dir, e.name);
    if (e.isDirectory()) return e.name === "pkg" ? [] : files(p);
    return e.name.endsWith(".ts") ? [p] : [];
  });
}

/** Keys from t("...") calls (double-quoted literals, escapes kept as in JSON). */
export function codeKeys() {
  const keys = new Set();
  for (const f of files(src)) {
    for (const m of fs.readFileSync(f, "utf8").matchAll(/\bt\(\s*"((?:[^"\\]|\\.)*)"/g)) keys.add(JSON.parse(`"${m[1]}"`));
  }
  return keys;
}

/** Texts of index.html that translateStatic() looks up: element text and title/placeholder/aria-label. */
export function staticKeys() {
  const html = fs.readFileSync(path.join(web, "index.html"), "utf8").replace(/<script[\s\S]*?<\/script>|<style[\s\S]*?<\/style>/g, "");
  const keys = new Set();
  for (const m of html.matchAll(/>([^<>]+)</g)) {
    const s = m[1].trim().replace(/&amp;/g, "&").replace(/&lt;/g, "<").replace(/&gt;/g, ">").replace(/&quot;/g, "\"");
    if (/[A-Za-z]/.test(s)) keys.add(s);
  }
  for (const m of html.matchAll(/\s(?:title|placeholder|aria-label)="([^"]+)"/g)) keys.add(m[1]);
  return keys;
}

if (process.argv[1] && fileURLToPath(import.meta.url) === path.resolve(process.argv[1])) {
  if (process.argv.includes("--unwrapped")) {
    for (const f of files(src)) {
      fs.readFileSync(f, "utf8")
        .split("\n")
        .forEach((line, i) => {
          if (/^\s*(\/\/|\*)/.test(line)) return;
          for (const m of line.matchAll(/(?<!t\(\s*)"([A-Z][^"]{2,})"/g)) console.log(`${path.relative(web, f)}:${i + 1}: ${m[1]}`);
        });
    }
  } else {
    const lang = process.argv[2] ?? "de";
    const table = JSON.parse(fs.readFileSync(path.join(src, "i18n", `${lang}.json`), "utf8"));
    const missing = [...new Set([...codeKeys(), ...staticKeys()])].filter((k) => !(k in table)).sort();
    for (const k of missing) console.log(JSON.stringify(k));
    console.error(`${missing.length} missing in ${lang}.json`);
  }
}
