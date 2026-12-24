// SQL over the model's tables (story 28): an SQLite database in memory, filled from the tables of the
// table export (crates/archimate-core/src/tables.rs). It runs in a worker (sql-worker.ts); no DOM and no
// imports of Beam's code at run time, so that it is tested in Node (unit/sql.test.mjs).
//
// The query comes from outside. SQLite asks the authorizer about everything a statement would do: only
// reading passes, so nothing is changed, no file is attached and no setting is touched. What a query
// may use is bounded by `LIMITS`, except time: for that the worker is stopped.

import type { Sqlite3Static } from "@sqlite.org/sqlite-wasm";
import type { GraphQueryErrorCode } from "../generated/GraphQueryErrorCode";
import type { IdCell } from "../query-text";

/** A table of the core's catalogue (`tables::TABLES`), its columns with their SQL names. */
export interface SqlTable {
  name: string;
  columns: string[];
}

export type SqlCell = { kind: "null" } | { kind: "number"; value: number } | { kind: "text"; value: string } | IdCell;

export interface SqlResult {
  columns: string[];
  rows: SqlCell[][];
  /** There are more rows than these. */
  truncated: boolean;
}

export interface SqlError {
  /** "other": SQLite's message says it all. */
  code: GraphQueryErrorCode | "other";
  message: string;
  /** In UTF-16 units; -1: SQLite does not say where. */
  offset: number;
  length: number;
  suggestion: string | null;
}

/** What `SqlEngine.query` throws when the query is wrong or asks for too much. */
export class SqlProblem extends Error {
  readonly detail: SqlError;
  constructor(detail: SqlError) {
    super(detail.message);
    this.detail = detail;
  }
}

export const LIMITS = {
  rows: 10_000,
  cells: 1_000_000,
  /** All texts of a result together, in characters. */
  text: 20_000_000,
  /** One value inside a query, in bytes. */
  value: 10_000_000,
  columns: 200,
  query: 256 * 1024,
  /** Memory for sorting, grouping and the tables themselves, in bytes. */
  memory: 768 * 1024 * 1024,
};

/** The columns that are numbers in the export, too. */
const NUMBERS = new Set(["views", "x", "y", "width", "height"]);

/** What joins between the tables go by. */
const INDEXES: [table: string, column: string][] = [
  ["elements", "id"],
  ["relations", "id"],
  ["relations", "source"],
  ["relations", "target"],
  ["properties", "id"],
  ["views", "id"],
  ["view_objects", "id"],
  ["view_objects", "view"],
  ["view_objects", "element"],
  ["view_connections", "view"],
  ["view_connections", "relationship"],
  ["folders", "id"],
];

/** The concept or view with an id. The model itself is the first row of `elements`, as in Archi's CSV. */
const OBJECT = `SELECT type, name FROM elements WHERE id = ?1 AND type <> 'ArchimateModel'
  UNION ALL SELECT type, name FROM relations WHERE id = ?1
  UNION ALL SELECT 'View', name FROM views WHERE id = ?1 AND type = 'ArchimateDiagramModel' LIMIT 1`;

const READ_ONLY = "Queries only read the tables: a statement starts with SELECT, WITH or VALUES.";

/** Names as they are written without quotes, with the table in front. */
const WORD = /^[\p{L}\p{N}_.]+/u;

const encoder = new TextEncoder();
// A text can start with U+FEFF, which is no mark of an encoding here.
const decoder = new TextDecoder("utf-8", { ignoreBOM: true });

export class SqlEngine {
  private readonly sqlite;
  private readonly db;
  private readonly tables: SqlTable[] = [];
  /** SQLite's functions without the conversions of the wrapper, for what runs for every cell. */
  private readonly exports;
  /** The concept or view whose id is in a column of the current row. */
  private find: ((statement: number, column: number) => { type: string; name: string } | null) | null = null;
  private sealed = false;

  constructor(sqlite: Sqlite3Static) {
    this.sqlite = sqlite;
    this.db = new sqlite.oo1.DB(":memory:");
    this.exports = sqlite.wasm.exports as Record<string, (...args: number[]) => number>;
  }

  /** Make a table and fill it from what the core wrote (`tables::packed`). */
  fill(table: SqlTable, packed: Uint8Array) {
    const { capi, wasm } = this.sqlite;
    const { db } = this;
    const columns = table.columns.map((c) => `"${c}" ${NUMBERS.has(c) ? "INTEGER" : "TEXT"}`);
    db.exec(`BEGIN; CREATE TABLE "${table.name}" (${columns.join(", ")})`);
    const insert = db.prepare(`INSERT INTO "${table.name}" VALUES (${columns.map(() => "?").join(", ")})`);
    const row = insert.pointer as number;
    // SQLite reads the texts where they lie: making a string of each cell takes about ten times as long.
    const start = wasm.alloc(packed.length || 1);
    try {
      wasm.heap8u().set(packed, start);
      const lengths = new DataView(packed.buffer, packed.byteOffset, packed.byteLength);
      const { sqlite3_bind_text: text, sqlite3_bind_null: none, sqlite3_step: step, sqlite3_reset: reset } = this.exports;
      for (let at = 0; at < packed.length;) {
        for (let i = 1; i <= columns.length; i++) {
          const length = lengths.getUint32(at, true);
          at += 4;
          // An empty text and a missing one are the same in Archi's files.
          if (length) text(row, i, start + at, length, 0);
          else none(row, i);
          at += length;
        }
        if (step(row) !== capi.SQLITE_DONE) throw new Error(capi.sqlite3_errmsg(db.pointer!));
        reset(row);
      }
    } finally {
      insert.finalize();
      wasm.dealloc(start);
    }
    db.exec("COMMIT");
    this.tables.push(table);
  }

  /** After the last table: from here on the database can only be read. */
  private seal() {
    const { capi } = this.sqlite;
    const { db } = this;
    db.exec(INDEXES.map(([table, column]) => `CREATE INDEX "${table}_by_${column}" ON "${table}" ("${column}");`).join("\n"));
    const object = db.prepare(OBJECT);
    const { sqlite3_bind_text: bind, sqlite3_column_text: text, sqlite3_column_bytes: bytes, sqlite3_step: step, sqlite3_reset: reset } = this.exports;
    this.find = (statement, column) => {
      const p = object.pointer as number;
      bind(p, 1, text(statement, column), bytes(statement, column), 0);
      const found = step(p) === capi.SQLITE_ROW;
      const answer = found ? { type: capi.sqlite3_column_text(p, 0) ?? "", name: capi.sqlite3_column_text(p, 1) ?? "" } : null;
      reset(p);
      return answer;
    };
    db.exec(`PRAGMA hard_heap_limit = ${LIMITS.memory}`);
    const p = db.pointer!;
    capi.sqlite3_limit(p, capi.SQLITE_LIMIT_LENGTH, LIMITS.value);
    capi.sqlite3_limit(p, capi.SQLITE_LIMIT_COLUMN, LIMITS.columns);
    const reading = new Set<number>([capi.SQLITE_SELECT, capi.SQLITE_READ, capi.SQLITE_FUNCTION, capi.SQLITE_RECURSIVE]);
    capi.sqlite3_set_authorizer(p, (_: unknown, action: number) => (reading.has(action) ? capi.SQLITE_OK : capi.SQLITE_DENY), 0);
    this.sealed = true;
  }

  /** The rows of one statement; throws a `SqlProblem`. */
  query(text: string): SqlResult {
    if (!this.sealed) this.seal();
    const { capi, wasm } = this.sqlite;
    const db = this.db.pointer!;
    const bytes = encoder.encode(text);
    if (bytes.length > LIMITS.query) throw problem("limit", `The query is longer than ${LIMITS.query / 1024} KB.`);
    const nul = text.indexOf("\0");
    if (nul >= 0) throw problem("syntax", "A query cannot contain the character NUL.", nul, 1);

    const scope = wasm.scopedAllocPush();
    let statement = 0;
    try {
      const sql = wasm.scopedAlloc(bytes.length + 1);
      wasm.heap8u().set(bytes, sql);
      wasm.heap8u()[sql + bytes.length] = 0;
      const out = wasm.scopedAlloc(8);
      /** The statement that starts at `from` (0: only comments and space) and where the next one does. */
      const prepare = (from: number): [statement: number, next: number] => {
        wasm.pokePtr(out, 0);
        wasm.pokePtr(out + 4, 0);
        const code = capi.sqlite3_prepare_v3(db, sql + from, bytes.length - from, 0, out, out + 4);
        if (code) throw this.explain(code, text, bytes, from);
        return [wasm.peekPtr(out), (wasm.peekPtr(out + 4) as number) - sql];
      };
      let next: number;
      [statement, next] = prepare(0);
      if (!statement) throw problem("syntax", "There is no statement.", text.trimEnd().length);
      const second = next < bytes.length ? prepare(next)[0] : 0;
      if (second) {
        capi.sqlite3_finalize(second);
        const rest = text.slice(chars(bytes, next));
        throw problem("unsupported", "Only one statement at a time.", text.length - rest.trimStart().length, rest.trim().length);
      }
      return this.rows(statement);
    } finally {
      if (statement) capi.sqlite3_finalize(statement);
      wasm.scopedAllocPop(scope);
    }
  }

  private rows(statement: number): SqlResult {
    const { capi } = this.sqlite;
    const count = capi.sqlite3_column_count(statement);
    // What gives no rows is no query: SQLite lets REINDEX pass, which only reads and writes indexes.
    if (!count) throw problem("read-only", READ_ONLY);
    const columns = Array.from({ length: count }, (_, i) => capi.sqlite3_column_name(statement, i));
    const rows: SqlCell[][] = [];
    const objects = new Map<string, IdCell | null>();
    let characters = 0;
    for (;;) {
      const code = capi.sqlite3_step(statement);
      if (code === capi.SQLITE_DONE) return { columns, rows, truncated: false };
      if (code !== capi.SQLITE_ROW) throw this.explain(code);
      const full = rows.length === LIMITS.rows || (rows.length + 1) * count > LIMITS.cells || characters > LIMITS.text;
      if (full) return { columns, rows, truncated: true };
      const row = columns.map((_, i) => this.cell(statement, i, objects));
      for (const cell of row) if (cell.kind === "text") characters += cell.value.length;
      rows.push(row);
    }
  }

  private cell(statement: number, i: number, objects: Map<string, IdCell | null>): SqlCell {
    const { capi, wasm } = this.sqlite;
    switch (this.exports.sqlite3_column_type(statement, i)) {
      case capi.SQLITE_NULL:
        return { kind: "null" };
      case capi.SQLITE_INTEGER: {
        // Beyond 2^53 a JavaScript number would be another number.
        const value = capi.sqlite3_column_int64(statement, i);
        const near = Number(value);
        return Number.isSafeInteger(near) ? { kind: "number", value: near } : { kind: "text", value: String(value) };
      }
      case capi.SQLITE_FLOAT: {
        const value = capi.sqlite3_column_double(statement, i);
        return Number.isFinite(value) ? { kind: "number", value } : { kind: "text", value: String(value) };
      }
      case capi.SQLITE_BLOB: {
        // The model has none; `x'00ff'` as SQL writes them, the first bytes.
        const start = capi.sqlite3_column_blob(statement, i);
        const bytes = wasm.heap8u().slice(start, start + Math.min(100, capi.sqlite3_column_bytes(statement, i)));
        return { kind: "text", value: `x'${Array.from(bytes, (b) => b.toString(16).padStart(2, "0")).join("")}'` };
      }
      default: {
        const { sqlite3_column_text: text, sqlite3_column_bytes: bytes } = this.exports;
        const start = text(statement, i);
        const value = decoder.decode(wasm.heap8u().subarray(start, start + bytes(statement, i)));
        return this.known(statement, i, value, objects) ?? { kind: "text", value };
      }
    }
  }

  /** The concept or view if `value`, the text of the cell, is its id. */
  private known(statement: number, i: number, value: string, objects: Map<string, IdCell | null>): IdCell | null {
    if (!value || value.length > 200) return null;
    let cell = objects.get(value);
    if (cell === undefined) {
      const found = this.find!(statement, i);
      cell = found && { kind: "id", id: value, ...found };
      objects.set(value, cell);
    }
    return cell;
  }

  /** SQLite's error in Beam's terms; `from`: where the statement starts in `bytes`. */
  private explain(code: number, text = "", bytes = new Uint8Array(), from = 0): SqlProblem {
    const { capi } = this.sqlite;
    const message = capi.sqlite3_errmsg(this.db.pointer!);
    if (code === capi.SQLITE_AUTH) return problem("read-only", READ_ONLY);
    if (code === capi.SQLITE_NOMEM) return problem("limit", "The query needs too much memory.");
    if (code === capi.SQLITE_TOOBIG) return problem("limit", `A value is larger than ${LIMITS.value / 1e6} MB.`);
    if (/^(too many |parser stack|Recursion limit|Expression tree is too large)/i.test(message)) return problem("limit", message);
    if (message === "incomplete input") return problem("syntax", "The query ends too early.", text.trimEnd().length);

    const told = capi.sqlite3_error_offset(this.db.pointer!);
    let offset = told < 0 ? -1 : chars(bytes, from + told);
    const token = /^near "([\s\S]*)": syntax error$/.exec(message) ?? /^unrecognized token: "([\s\S]*)"$/.exec(message);
    if (token) return problem("syntax", message, offset, offset < 0 ? 0 : token[1].length);

    const unknown = /^no such (column|table|function): ([\s\S]*?)(?: - should this be a string literal in single-quotes\?)?$/.exec(message);
    if (!unknown) return problem("other", message, offset, offset < 0 ? 0 : (WORD.exec(text.slice(offset))?.[0].length ?? 0));
    const [, kind, name] = unknown;
    // SQLite does not say where a table is named: it is clear if the name is there once.
    if (offset < 0) offset = onlyPlace(text, name);
    if (offset < 0) return problem("unknown-name", message);
    // Of `e.nam` only the last part is wrong.
    const written = text.startsWith(name, offset) ? name : (WORD.exec(text.slice(offset))?.[0] ?? "");
    const last = kind === "column" && !written.startsWith('"') ? written.lastIndexOf(".") + 1 : 0;
    const part = written.slice(last);
    const error = problem("unknown-name", message, offset + last, part.length);
    if (part && kind !== "function") error.detail.suggestion = this.nearest(kind, part.replace(/^"|"$/g, ""));
    return error;
  }

  /** The table or column probably meant; the column names of the CSV files count, too. */
  private nearest(kind: string, name: string): string | null {
    const wanted = name.toLowerCase().replace(/ /g, "_");
    if (wanted.length > 64) return null;
    let best: string | null = null;
    let least = Math.min(3, Math.floor(wanted.length / 3) + 1);
    for (const candidate of new Set(this.tables.flatMap((t) => (kind === "table" ? [t.name] : t.columns)))) {
      const d = distance(wanted, candidate);
      if (d < least) [best, least] = [candidate, d];
    }
    return best;
  }
}

function problem(code: SqlError["code"], message: string, offset = -1, length = 0): SqlProblem {
  return new SqlProblem({ code, message, offset, length, suggestion: null });
}

/** A place in the UTF-8 text as a place in the string. */
const chars = (bytes: Uint8Array, at: number) => decoder.decode(bytes.subarray(0, at)).length;

function onlyPlace(text: string, name: string): number {
  const word = (c: string | undefined) => c !== undefined && /[\p{L}\p{N}_]/u.test(c);
  let found = -1;
  for (let i = text.indexOf(name); name && i >= 0; i = text.indexOf(name, i + 1)) {
    if (word(text[i - 1]) || word(text[i + name.length])) continue;
    if (found >= 0) return -1;
    found = i;
  }
  return found;
}

/** Letters to insert, remove or replace. */
function distance(a: string, b: string): number {
  let row = Array.from({ length: b.length + 1 }, (_, i) => i);
  for (let i = 1; i <= a.length; i++) {
    const next = [i];
    for (let j = 1; j <= b.length; j++) next.push(Math.min(row[j] + 1, next[j - 1] + 1, row[j - 1] + Number(a[i - 1] !== b[j - 1])));
    row = next;
  }
  return row[b.length];
}
