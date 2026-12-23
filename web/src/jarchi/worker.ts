// Runs one jArchi script on a copy of the model, in its own WASM instance. The main thread
// sends { xml, code, file, files, selection }; this posts console lines while the script runs and
// finally the resulting model XML and the files the script wrote. One worker per run: scripts put
// globals on `globalThis`.

import init, { ArchiModel } from "../pkg/archimate";
import { runScript, setTypeInfo, setViewpointInfo } from "./runtime";

export interface RunRequest {
  xml: string;
  code: string;
  file: string;
  files: Record<string, string>;
  selection: string[];
}

export type WorkerMessage =
  | { type: "console"; kind: "log" | "error"; text: string }
  | {
      type: "done";
      ok: boolean;
      error?: string;
      xml: string | null;
      saves: { path: string; xml: string }[];
      saved: boolean;
      /** Files written with `$.fs.writeFile` (backlog 121). */
      files: { path: string; bytes: Uint8Array }[];
    };

self.onmessage = async (ev: MessageEvent<RunRequest>) => {
  const req = ev.data;
  const post = (msg: WorkerMessage) => (self as unknown as Worker).postMessage(msg);
  try {
    await init();
    const elements = (ArchiModel.elementTypes() as { kind: string }[]).map((t) => t.kind);
    setTypeInfo(elements, ArchiModel.relationshipTypes(), (s, t, r) => ArchiModel.isAllowed(s, t, r));
    setViewpointInfo(ArchiModel.viewpoints() as { id: string; name: string }[], (vp, kind) => ArchiModel.isAllowedInViewpoint(vp, kind));
    const model = ArchiModel.fromXml(req.xml, crypto.getRandomValues(new BigUint64Array(1))[0]);
    const result = runScript(model, req.code, {
      file: req.file,
      files: req.files,
      selection: req.selection,
      onConsole: (kind, text) => post({ type: "console", kind, text }),
    });
    // Edits made before an error stay, as in jArchi (no rollback).
    const changed = (model.history() as { undo: string | null }).undo !== null;
    post({
      type: "done",
      ok: result.ok,
      error: result.error,
      xml: changed ? model.toXml() : null,
      saves: result.saves,
      saved: result.saved,
      files: result.files,
    });
  } catch (e) {
    post({ type: "done", ok: false, error: String(e), xml: null, saves: [], saved: false, files: [] });
  }
};
