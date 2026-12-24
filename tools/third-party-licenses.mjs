// Writes the licences of everything that is built into the program `beam` (story 160): they ask for
// their text to travel with a program that contains their code.
//
//   node tools/third-party-licenses.mjs <target triple> <output file>
//
// The packages come from `cargo metadata`, the texts from the packages themselves. A package without
// a text is an error, so a new dependency cannot slip through.
import { execFileSync } from "node:child_process";
import { readdirSync, readFileSync, writeFileSync } from "node:fs";
import path from "node:path";

const [target, out] = process.argv.slice(2);
if (!target || !out) throw new Error("usage: node tools/third-party-licenses.mjs <target triple> <output file>");

const metadata = JSON.parse(
  execFileSync("cargo", ["metadata", "--locked", "--format-version", "1", "--filter-platform", target], {
    encoding: "utf8",
    maxBuffer: 1 << 28,
  }),
);
const packages = new Map(metadata.packages.map((p) => [p.id, p]));
const nodes = new Map(metadata.resolve.nodes.map((n) => [n.id, n]));

// What `beam` is built from, without what only its tests or build scripts need.
const used = new Set();
const todo = metadata.packages.filter((p) => p.name === "beam-cli").map((p) => p.id);
while (todo.length > 0) {
  const id = todo.pop();
  if (used.has(id)) continue;
  used.add(id);
  todo.push(
    ...nodes
      .get(id)
      .deps.filter((d) => d.dep_kinds.some((k) => k.kind === null))
      .map((d) => d.pkg),
  );
}

/** Text → the packages that have it: many share one. */
const texts = new Map();
const others = [...used].map((id) => packages.get(id)).filter((p) => p.source !== null);
others.sort((a, b) => a.name.localeCompare(b.name, "en"));
for (const p of others) {
  const folder = path.dirname(p.manifest_path);
  const files = readdirSync(folder, { withFileTypes: true }).filter(
    (f) => f.isFile() && /^(licen[cs]e|copying|notice|unlicense|copyright)/i.test(f.name),
  );
  if (files.length === 0) throw new Error(`${p.name} ${p.version} (${p.license}) has no licence text`);
  for (const f of files) {
    const text = readFileSync(path.join(folder, f.name), "utf8").replaceAll("\r\n", "\n").trim();
    texts.set(text, [...(texts.get(text) ?? []), `${p.name} ${p.version}`]);
  }
}

const line = "=".repeat(80);
writeFileSync(
  out,
  [
    "The program `beam` contains code of these packages (https://crates.io), with these licences:",
    "",
    ...others.map((p) => `  ${p.name} ${p.version}: ${p.license}`),
    "",
    "The Rust standard library is described in RUST-LIBRARY-COPYRIGHT.html.",
    ...[...texts].flatMap(([text, names]) => ["", line, names.join(", "), line, "", text]),
    "",
  ].join("\n"),
);
console.log(`${out}: ${others.length} packages, ${texts.size} texts`);
