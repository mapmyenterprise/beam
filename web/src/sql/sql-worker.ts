// The worker of SQL queries (story 28): loads SQLite, takes the tables, then answers queries. It
// lives as long as its tables are those of the model; stopping a query ends it (client.ts).

import sqlite3InitModule from "@sqlite.org/sqlite-wasm";
import { SqlEngine, SqlProblem, type SqlError, type SqlResult, type SqlTable } from "./engine";

export type SqlRequest = { type: "table"; table: SqlTable; packed: Uint8Array } | { type: "query"; query: string };
export type SqlAnswer =
  /** The tables are filled, the query starts. */
  | { type: "running" }
  | { type: "result"; result: SqlResult; ms: number }
  | { type: "error"; error: SqlError }
  | { type: "not-loaded"; message: string }
  /** An error that is not the query's. */
  | { type: "broken"; message: string };

const answer = (message: SqlAnswer) => (self as unknown as Worker).postMessage(message);

// The database is in memory only: leave out what would keep one in the browser's storage.
(globalThis as { sqlite3ApiConfig?: object }).sqlite3ApiConfig = {
  disable: { vfs: { kvvfs: true, opfs: true, "opfs-vfs": true, "opfs-sahpool": true, "opfs-wl": true } },
};

const loading = sqlite3InitModule().then((sqlite) => new SqlEngine(sqlite));
loading.catch((e: unknown) => answer({ type: "not-loaded", message: String(e) }));

self.onmessage = async (event: MessageEvent<SqlRequest>) => {
  const request = event.data;
  try {
    // All messages wait for the same promise, so they stay in order.
    const engine = await loading;
    if (request.type === "table") {
      engine.fill(request.table, request.packed);
      return;
    }
    answer({ type: "running" });
    const start = performance.now();
    const result = engine.query(request.query);
    answer({ type: "result", result, ms: performance.now() - start });
  } catch (e) {
    if (e instanceof SqlProblem) answer({ type: "error", error: e.detail });
    else answer({ type: "broken", message: e instanceof Error ? e.message : String(e) });
  }
};
