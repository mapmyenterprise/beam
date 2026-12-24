// SQL over the model's tables (story 28) with the real core and the real SQLite, without a page: the
// tables are the same as in the CSV export, the examples of docs/sql.md and of the help, the errors
// with their places, reading only, the limits, and the ids in a result.

import assert from "node:assert/strict";
import { readdirSync, readFileSync } from "node:fs";
import { test } from "node:test";
import { fileURLToPath } from "node:url";
import sqlite3InitModule from "@sqlite.org/sqlite-wasm";
import { ArchiModel, initSync } from "../src/pkg/archimate.js";
import { cellText, conceptIds, errorPlace, SQL_EXAMPLES, sqlName, withSuggestion } from "../src/query-text.ts";
import { LIMITS, SqlEngine, SqlProblem } from "../src/sql/engine.ts";

const at = (path) => fileURLToPath(new URL(path, import.meta.url));
initSync({ module: readFileSync(at("../src/pkg/archimate_bg.wasm")) });
const sqlite = await sqlite3InitModule();
const catalogue = ArchiModel.tableCatalogue();

const open = (path) => ArchiModel.fromBytes(readFileSync(at(`../../tests/fixtures/${path}`)), 1n);
function database(model) {
  const engine = new SqlEngine(sqlite);
  for (const { name, columns } of catalogue) engine.fill({ name, columns: columns.map(sqlName) }, model.packedTable(name));
  return engine;
}
const basic = open("basic.archimate");
const db = database(basic);

const names = { label: (kind) => kind, name: () => null };
const texts = (result) => result.rows.map((row) => row.map((cell) => cellText(cell, names)));
const ask = (query, engine = db) => texts(engine.query(query));
function error(query, engine = db) {
  try {
    engine.query(query);
  } catch (e) {
    if (!(e instanceof SqlProblem)) throw e;
    return e.detail;
  }
  assert.fail(`accepted: ${query}`);
}
/** The error's text in the query. */
const marked = (query) => {
  const e = error(query);
  return e.offset < 0 ? null : errorPlace(query, e.offset, e.length).marked;
};

/** A model that Archi would not make: hostile texts, umlauts, a repeated id, an id as a name. */
function odd() {
  const esc = (s) => s.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/"/g, "&quot;").replace(/\n/g, "&#10;").replace(/\t/g, "&#9;");
  const elements = ["Ä 'quoted' \"double\"", "a, b;\tc\nd", "'); DROP TABLE elements; --", "=1+1", " 0123 ", "日本 😀", "e1", "NULL", ""].map(
    (name, i) =>
      `<element xsi:type="archimate:Goal" name="${esc(name)}" id="e${i}"><property key="${esc(name)}" value="${esc(name)}"/><property key="none"/></element>`,
  );
  return ArchiModel.fromXml(
    `<?xml version="1.0" encoding="UTF-8"?>
<archimate:model xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance" xmlns:archimate="http://www.archimatetool.com/archimate" name="Odd" id="m" version="5.0.0">
<folder name="Motivation" id="fm" type="motivation">${elements.join("")}${elements[0]}</folder>
<folder name="Relations" id="fr" type="relations"/><folder name="Views" id="fv" type="diagrams"/></archimate:model>`,
    1n,
  );
}

/** Rows of a CSV file with every field in quotes. */
function parseCsv(text) {
  const rows = [[]];
  for (const m of text.matchAll(/"((?:[^"]|"")*)"(,|\r\n|$)/g)) {
    rows.at(-1).push(m[1].replace(/""/g, '"'));
    if (m[2] === "\r\n") rows.push([]);
  }
  return rows;
}

test("every table is the one of the CSV export, row by row", () => {
  const fixtures = readdirSync(at("../../tests/fixtures")).filter((f) => f.endsWith(".archimate"));
  assert.ok(fixtures.length > 10);
  for (const [file, model] of [...fixtures.map((f) => [f, open(f)]), ["odd", odd()]]) {
    const engine = database(model);
    const files = model.exportTables({ tables: catalogue.map((t) => ({ table: t.name })), scope: {}, format: "csv", csv: {} });
    catalogue.forEach(({ name }, i) => {
      const [header, ...rows] = parseCsv(new TextDecoder().decode(files[i].data));
      const result = engine.query(`SELECT * FROM ${name}`);
      assert.deepEqual(result.columns, header.map(sqlName), `${file} ${name}`);
      // The CSV writer makes a space of a tab.
      const found = texts(result).map((row) => row.map((cell) => cell.replace(/\t/g, " ")));
      assert.deepEqual(found, rows, `${file} ${name}`);
      // Empty is NULL, and numbers are numbers.
      result.rows.flat().forEach((cell) => assert.notEqual(cell.kind === "text" && cell.value, ""));
    });
  }
  assert.deepEqual(ask("SELECT typeof(x), typeof(name), typeof(parent) FROM view_objects LIMIT 1"), [["integer", "text", "null"]]);
});

/** A result as docs/sql.md writes it. */
function table({ columns, rows }) {
  const lines = [columns, ...rows.map((row) => row.map((c) => (c.kind === "null" ? "null" : cellText(c, names))))];
  const widths = columns.map((_, i) => Math.max(...lines.map((l) => l[i].length)));
  return lines
    .map((l) =>
      l
        .map((text, i) => text.padEnd(widths[i]))
        .join(" | ")
        .trimEnd(),
    )
    .join("\n");
}

test("the examples of docs/sql.md give what it says, and it names every column", () => {
  const text = readFileSync(at("../../docs/sql.md"), "utf8").replace(/\r\n/g, "\n");
  const examples = [...text.matchAll(/```sql\n([\s\S]*?)```\n\n```text\n([\s\S]*?)\n```/g)];
  assert.equal(examples.length, text.split("```sql\n").length - 1, "an example without a result");
  assert.ok(examples.length >= 10);
  for (const [, query, expected] of examples) assert.equal(table(db.query(query)), expected, query);
  for (const { name, columns } of catalogue) {
    const line = text.split("\n").find((l) => l.startsWith(`| \`${name}\` |`));
    assert.deepEqual(
      [...line.split("|")[3].matchAll(/`(\w+)`/g)].map((m) => m[1]),
      columns.map(sqlName),
      name,
    );
  }
});

test("every example of the help runs, and most find something in the sample", () => {
  const empty = Object.entries(SQL_EXAMPLES).filter(([, query]) => !db.query(query).rows.length);
  assert.deepEqual(
    empty.map(([name]) => name),
    ["doubles"],
  );
  assert.deepEqual(ask(SQL_EXAMPLES.doubles, database(odd())).at(0).slice(0, 3), ["Goal", "Ä 'quoted' \"double\"".toLowerCase().replace("ä", "Ä"), "2"]);
});

test("errors: kind, place and the name probably meant", () => {
  for (const [query, code, place, suggestion] of [
    ["SELECT nam FROM elements", "unknown-name", "nam", "name"],
    ["SELECT 'äöü😀', e.nam FROM elements e", "unknown-name", "nam", "name"],
    ["SELECT name FROM elemnts", "unknown-name", "elemnts", "elements"],
    ["SELECT name FROM relationships", "unknown-name", "relationships", null],
    ['SELECT "Source Name" FROM relations', "unknown-name", '"Source Name"', "source_name"],
    ['SELECT * FROM elements WHERE type = "Goal"', "unknown-name", '"Goal"', null],
    ["SELECT foo(1)", "unknown-name", "foo", null],
    ["SELECT 1 FROM nowhere a, nowhere b", "unknown-name", null, null],
    ["SELECT name,, id FROM elements", "syntax", ",", null],
    ["SELECT 'abc", "syntax", "'abc", null],
    ["SELECT name FROM elements WHERE (type = ", "syntax", "", null],
    ["", "syntax", "", null],
    ["-- nothing", "syntax", "", null],
    ["SELECT substr() FROM elements", "other", "substr", null],
    ["SELECT name FROM elements, views", "other", "name", null],
    ["SELECT abs(-9223372036854775808)", "other", null, null],
    ["SELECT 1;\n SELECT 2 ; ", "unsupported", "SELECT 2 ;", null],
    ["SELECT 1; SELEC", "syntax", "SELEC", null],
    ["SELECT 1 \0", "syntax", "\0", null],
  ]) {
    const e = error(query);
    assert.deepEqual([e.code, marked(query), e.suggestion], [code, place, suggestion], `${query}: ${e.message}`);
  }
  assert.equal(withSuggestion("SELECT e.nam FROM elements e", error("SELECT e.nam FROM elements e")), "SELECT e.name FROM elements e");
  // A comment or a semicolon after the statement is fine.
  assert.deepEqual(ask("/* one */ SELECT 1; -- that is all\n ;"), [["1"]]);
});

test("nothing but reading: the tables stay, no file, no setting", () => {
  for (const query of [
    "DELETE FROM elements",
    "UPDATE elements SET name = 'x'",
    "INSERT INTO elements (id) VALUES ('x') RETURNING id",
    "WITH a AS (SELECT 1) DELETE FROM elements",
    "DROP TABLE elements",
    "ALTER TABLE elements RENAME TO e",
    "CREATE TABLE t (a)",
    "CREATE TEMP TABLE t AS SELECT 1",
    "CREATE VIEW w AS SELECT 1",
    "CREATE VIRTUAL TABLE t USING fts5(a)",
    "ATTACH 'file:x?vfs=opfs' AS x",
    "DETACH main",
    "VACUUM",
    "VACUUM INTO 'copy.db'",
    "REINDEX",
    "ANALYZE",
    "BEGIN",
    "SAVEPOINT a",
    "PRAGMA hard_heap_limit = 0",
    "PRAGMA writable_schema = 1",
    "SELECT * FROM pragma_table_info('elements')",
    "EXPLAIN DELETE FROM elements",
  ])
    assert.equal(error(query).code, "read-only", query);
  assert.equal(error("SELECT load_extension('x')").code, "unknown-name");
  assert.deepEqual(ask("SELECT count(*) FROM elements"), [["14"]]);
  // Texts of the model are values, never SQL.
  assert.deepEqual(ask("SELECT id FROM elements WHERE name = '''); DROP TABLE elements; --'", database(odd())), [["e2"]]);
});

const series = (n) => `WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n LIMIT ${n})`;

test("limits: a long result is cut and marked, too much memory is an error", () => {
  const cut = db.query(`${series(LIMITS.rows + 1)} SELECT i FROM n`);
  assert.deepEqual([cut.rows.length, cut.truncated], [LIMITS.rows, true]);
  const whole = db.query(`${series(LIMITS.rows)} SELECT i FROM n`);
  assert.deepEqual([whole.rows.length, whole.truncated], [LIMITS.rows, false]);
  const wide = db.query(`${series(LIMITS.rows)} SELECT ${Array.from({ length: LIMITS.columns }, (_, i) => `i + ${i}`).join(", ")} FROM n`);
  assert.deepEqual([wide.rows.length, wide.truncated], [LIMITS.cells / LIMITS.columns, true]);
  const long = db.query(`${series(100)} SELECT printf('%.*c', 5000000, 'x') FROM n`);
  assert.ok(long.truncated && long.rows.length <= 5);

  for (const query of [
    `SELECT ${"1, ".repeat(LIMITS.columns)}1`,
    "SELECT zeroblob(2000000000)",
    "SELECT printf('%.*c', 20000000, 'x')",
    `SELECT ${"(".repeat(5000)}1${")".repeat(5000)}`,
    `SELECT 1${" + 1".repeat(5000)}`,
    `SELECT '${"x".repeat(LIMITS.query)}'`,
    `${series(1000)} SELECT group_concat(printf('%.*c', 100000, 'x')) FROM n`,
    `${series(1000)} SELECT DISTINCT i || printf('%.*c', 5000000, 'x') FROM n ORDER BY 1`,
  ])
    assert.equal(error(query, database(basic)).code, "limit", query.slice(0, 100));
});

test("values: ids of concepts and views are links, numbers beyond JavaScript's stay exact", () => {
  const { rows } = db.query("SELECT id, name FROM elements WHERE name = 'Shop App' UNION ALL SELECT id, name FROM views WHERE name = 'Main View'");
  assert.deepEqual(rows[0][0], { kind: "id", id: "id-88c9cc95755d454098410afb3d7f6ff4", type: "ApplicationComponent", name: "Shop App" });
  assert.deepEqual(rows[1][0], { kind: "id", id: "id-6d5cd2f2424a4f7c931760487575e115", type: "View", name: "Main View" });
  assert.deepEqual(rows[1][1], { kind: "text", value: "Main View" });
  assert.deepEqual(conceptIds(rows), ["id-88c9cc95755d454098410afb3d7f6ff4"]);
  // Neither the model nor a folder.
  assert.deepEqual(conceptIds(db.query("SELECT id FROM elements WHERE type = 'ArchimateModel' UNION SELECT id FROM folders").rows), []);
  assert.deepEqual(
    db.query("SELECT 9007199254740993, 9007199254740991, 1.5, 9e999, -9e999, NULL, x'00ff', 0.0, true").rows[0].map((c) => c.value ?? null),
    ["9007199254740993", 9007199254740991, 1.5, "Infinity", "-Infinity", null, "x'00ff'", 0, 1],
  );
});

test("a result as an Excel workbook and as CSV", () => {
  const rows = JSON.stringify([
    ["=1+1", 2, 1.5],
    ["<b>", 9007199254740991, ""],
  ]);
  const book = ArchiModel.rowsToXlsx("query", ["a", "b", "c"], rows);
  assert.equal(String.fromCharCode(...book.slice(0, 2)), "PK");
  const csv = new TextDecoder().decode(ArchiModel.rowsToCsv(["a", "b", "c"], rows, { excel_compatible: true }));
  assert.equal(csv.split("\r\n")[1], '" =1+1","2","1.5"');
});
