// Runs one jArchi script on a copy of the model, in its own WASM instance. The main thread
// sends { wasm, xml, code, file, files, selection } (through sandbox.ts); this posts console lines while the script runs and
// finally what the script changed (a patch, story 50) and the files it wrote. One worker per run:
// scripts put globals on `globalThis`.

import init, { ArchiModel } from "../pkg/archimate";
import type { WorkerMessage, WorkerRequest } from "./messages";
import { runScript, setTypeInfo, setViewpointInfo } from "./runtime";

self.onmessage = async (ev: MessageEvent<WorkerRequest>) => {
  const req = ev.data;
  const post = (msg: WorkerMessage) => (self as unknown as Worker).postMessage(msg);
  try {
    await init({ module_or_path: req.wasm });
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
    post({
      type: "done",
      ok: result.ok,
      error: result.error,
      // Edits made before an error stay, as in jArchi (no rollback).
      changes: model.changes() ?? null,
      saves: result.saves,
      saved: result.saved,
      files: result.files,
    });
  } catch (e) {
    post({ type: "done", ok: false, error: String(e), changes: null, saves: [], saved: false, files: [] });
  }
};
