// What the page and the worker of a script run (worker.ts) say to each other.

export interface RunRequest {
  xml: string;
  code: string;
  file: string;
  files: Record<string, string>;
  selection: string[];
}

/** What the worker gets: the core comes along, because a script's sandbox can load nothing. */
export type WorkerRequest = RunRequest & { wasm: ArrayBuffer };

export type WorkerMessage =
  | { type: "console"; kind: "log" | "error"; text: string }
  | {
      type: "done";
      ok: boolean;
      error?: string;
      /** The `Patch` from the model it started with to its result, as JSON; `null`: nothing changed. */
      changes: string | null;
      saves: { path: string; xml: string }[];
      saved: boolean;
      /** Files written with `$.fs.writeFile` (backlog 121). */
      files: { path: string; bytes: Uint8Array }[];
    };

const isText = (v: unknown) => typeof v === "string";
const isList = (v: unknown, ok: (entry: Record<string, unknown>) => boolean) =>
  Array.isArray(v) && v.every((entry: unknown) => typeof entry === "object" && entry !== null && ok(entry as Record<string, unknown>));

/** Is `data` a message of this worker? A script can post anything itself. */
export function isWorkerMessage(data: unknown): data is WorkerMessage {
  if (typeof data !== "object" || data === null) return false;
  const m = data as Record<string, unknown>;
  if (m.type === "console") return isText(m.text) && (m.kind === "log" || m.kind === "error");
  return (
    m.type === "done" &&
    typeof m.ok === "boolean" &&
    (m.changes === null || isText(m.changes)) &&
    isList(m.saves, (s) => isText(s.path) && isText(s.xml)) &&
    isList(m.files, (f) => isText(f.path) && f.bytes instanceof Uint8Array)
  );
}
