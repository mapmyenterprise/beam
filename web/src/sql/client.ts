// The page's side of SQL queries (story 28): starts the worker with the first query, hands it the
// model's tables, and throws both away when the model changes or a query is stopped. Ending the
// worker is the only way to interrupt SQLite, which hears no message while it works, and to give its
// memory back.

import type { SqlError, SqlResult, SqlTable } from "./engine";
import type { SqlAnswer, SqlRequest } from "./sql-worker";

/** The query is wrong or asks for too much. */
export class SqlQueryError extends Error {
  constructor(readonly detail: SqlError) {
    super(detail.message);
  }
}

/** Stopped by the user, or because another model was opened. */
export class SqlStopped extends Error {}

/** The worker or SQLite itself did not come from the server. */
export class SqlNotLoaded extends Error {}

export interface SqlSource {
  tables(): SqlTable[];
  /** A table of the model as it is now, as the core packs it. */
  packed(table: string): Uint8Array;
}

export type SqlAnswered = SqlResult & { ms: number };

/** Tries to read the tables while others keep changing the model. */
const TRIES = 3;

export class SqlClient {
  private worker: Worker | null = null;
  /** The worker has the tables of the model as it is now. */
  private current = false;
  /** Counts the changes, to notice one between two tables. */
  private changes = 0;
  /** The query that runs. */
  private pending: { resolve(answer: SqlAnswered): void; reject(error: Error): void; running(): void } | null = null;

  constructor(
    private readonly source: SqlSource,
    /** Resolves when the page has drawn itself. */
    private readonly painted: () => Promise<void>,
  ) {}

  /** One at a time. `running`: the tables are there, the query itself starts. */
  run(query: string, running: () => void): Promise<SqlAnswered> {
    return new Promise((resolve, reject) => {
      const pending = { resolve, reject, running };
      this.pending = pending;
      const start = async () => {
        if (!this.current && !(await this.fill(() => this.pending !== pending))) return;
        this.worker!.postMessage({ type: "query", query } satisfies SqlRequest);
      };
      start().catch((e: unknown) => this.fail(e instanceof Error ? e : new Error(String(e))));
    });
  }

  stop() {
    if (this.pending) this.fail(new SqlStopped());
  }

  /** The tables are read again for the next query; one that runs goes on with those it has. */
  modelChanged() {
    this.changes++;
    this.current = false;
    if (!this.pending) this.end();
  }

  /** Another model was opened. */
  reset() {
    this.stop();
    this.modelChanged();
  }

  private end() {
    this.worker?.terminate();
    this.worker = null;
    this.current = false;
  }

  /** The next query starts with a new worker. */
  private fail(error: Error) {
    const { pending } = this;
    this.pending = null;
    this.end();
    pending?.reject(error);
  }

  private answered(answer: SqlAnswer) {
    const { pending } = this;
    if (!pending) return;
    if (answer.type === "running") return pending.running();
    if (answer.type === "not-loaded") return this.fail(new SqlNotLoaded(answer.message));
    if (answer.type === "broken") return this.fail(new Error(answer.message));
    if (answer.type === "error" && answer.error.code === "limit") return this.fail(new SqlQueryError(answer.error));
    this.pending = null;
    if (!this.current) this.end();
    if (answer.type === "error") pending.reject(new SqlQueryError(answer.error));
    else pending.resolve({ ...answer.result, ms: answer.ms });
  }

  private start(): Worker {
    this.end();
    const worker = new Worker(new URL("./sql-worker.ts", import.meta.url), { type: "module" });
    worker.onmessage = (event: MessageEvent<SqlAnswer>) => {
      if (worker === this.worker) this.answered(event.data);
    };
    // Also when its file cannot be loaded; then the event has no message.
    worker.onerror = (event) => {
      event.preventDefault();
      if (worker === this.worker) this.fail(event.message ? new Error(event.message) : new SqlNotLoaded());
    };
    this.worker = worker;
    return worker;
  }

  /** Give a new worker all tables; false: `given up` meanwhile. */
  private async fill(givenUp: () => boolean): Promise<boolean> {
    for (let tries = 1; ; tries++) {
      const worker = this.start();
      const before = this.changes;
      for (const table of this.source.tables()) {
        // The page goes on between the tables; not on the last try, so that it comes to an end.
        if (tries < TRIES) await this.painted();
        if (givenUp()) return false;
        if (before !== this.changes) break;
        const packed = this.source.packed(table.name);
        worker.postMessage({ type: "table", table, packed } satisfies SqlRequest, [packed.buffer]);
      }
      if (before === this.changes) break;
    }
    this.current = true;
    return true;
  }
}
