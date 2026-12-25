// Merges two versions of a model (story 177) beside the page: a merge of large models takes seconds, and
// every decision is a new merge. The worker keeps the earlier state and both versions until it is ended
// (merge-review.ts), and the last result, whose changes the page puts into its own model.

import init, { ArchiModel, type MergedVersions } from "./pkg/archimate";

export type MergeRequest =
  | { type: "open"; wasm: ArrayBuffer; base: Uint8Array; theirs: Uint8Array }
  /** `ours`: the open model, when it is another one than before. `decisions`: `MergeDecisions` as JSON text. */
  | { type: "plan"; ours: Uint8Array | null; decisions: string }
  | { type: "changes" };
/** `text`: a `MergePlan` or a `Patch` as JSON text. `file`: the one that cannot be read. */
export type MergeAnswer = { text: string } | { error: string; file: "base" | "theirs" | null };

let base: ArchiModel;
let ours: ArchiModel | null = null;
let theirs: ArchiModel;
let merged: MergedVersions | null = null;

const seed = () => crypto.getRandomValues(new BigUint64Array(1))[0];

async function handle(request: MergeRequest): Promise<MergeAnswer> {
  let file: "base" | "theirs" | null = null;
  try {
    if (request.type === "open") {
      await init({ module_or_path: request.wasm });
      file = "theirs";
      theirs = ArchiModel.fromBytes(request.theirs, seed());
      file = "base";
      base = ArchiModel.fromBytes(request.base, seed());
      return { text: "" };
    }
    if (request.type === "changes") return { text: merged!.changes(ours!) };
    merged?.free();
    merged = null;
    if (request.ours) {
      ours?.free();
      ours = null;
      ours = ArchiModel.fromBytes(request.ours, seed());
    }
    merged = ArchiModel.mergeVersions(base, ours!, theirs, request.decisions);
    return { text: merged.plan(ours!) };
  } catch (e) {
    return { error: e instanceof Error ? e.message : String(e), file };
  }
}

// The page sends the next request when it has the answer to the one before.
self.onmessage = async (event: MessageEvent<MergeRequest>) => {
  const answer: MergeAnswer = await handle(event.data);
  (self as unknown as Worker).postMessage(answer);
};
