// Where a script runs (story 75): a worker inside a frame of its own, public/script-sandbox.html. The
// frame has no origin (`sandbox`) and a Content Security Policy without any network, and the worker
// inherits both. So a script may evaluate code, which the page may not, and reaches the copy of the
// model it was given and nothing else: no server, no session, none of the browser's stored models.

import { t } from "../i18n";
import wasmUrl from "../pkg/archimate_bg.wasm?url";
import type { RunRequest, WorkerRequest } from "./messages";
import workerUrl from "./worker.ts?worker&url";

async function load(url: string): Promise<Response> {
  const response = await fetch(url);
  if (!response.ok) throw new Error(`${response.status} ${url}`);
  return response;
}

export class Sandbox {
  /** Whatever the script's worker posts: a script can post anything itself. */
  onmessage: (data: unknown) => void = () => {};
  onerror: (message: string) => void = () => {};
  /** Stops the worker, also in the middle of an endless loop. */
  end: () => void = () => {};

  constructor(request: RunRequest) {
    this.#start(request).catch((e: unknown) => this.onerror(e instanceof Error ? e.message : String(e)));
  }

  async #start(run: RunRequest) {
    let ended = false;
    this.end = () => (ended = true);
    const wasm = await (await load(wasmUrl)).arrayBuffer();
    const request: WorkerRequest = { ...run, wasm };
    if (import.meta.env.DEV) {
      // Vite's development server has no bundled worker, only modules a frame without origin cannot load.
      if (ended) return;
      const worker = new Worker(workerUrl, { type: "module" });
      this.end = () => worker.terminate();
      worker.onmessage = (e) => this.onmessage(e.data);
      worker.onerror = (e) => this.onerror(e.message);
      worker.postMessage(request, [wasm]);
      return;
    }
    const program = await (await load(workerUrl)).text();
    if (ended) return;
    const frame = document.createElement("iframe");
    frame.setAttribute("sandbox", "allow-scripts");
    frame.hidden = true;
    frame.src = new URL("script-sandbox.html", document.baseURI).href;
    let greeted = false;
    const listen = (event: MessageEvent<{ ready?: true; error?: string; message?: unknown }>) => {
      if (event.source !== frame.contentWindow) return;
      const { ready, error } = event.data;
      greeted = true;
      window.clearTimeout(late);
      // No target origin: the frame has none.
      if (ready) frame.contentWindow!.postMessage({ program, request }, "*", [wasm]);
      else if (error !== undefined) this.onerror(error);
      else this.onmessage(event.data.message);
    };
    let late = 0;
    frame.addEventListener("load", () => {
      if (greeted) return;
      // A web server that forbids frames, or an old copy of the app without this file.
      late = window.setTimeout(() => this.onerror(t("{file} did not start. Does the web server forbid frames?", { file: "script-sandbox.html" })), 5000);
    });
    this.end = () => {
      window.clearTimeout(late);
      window.removeEventListener("message", listen);
      frame.remove();
    };
    window.addEventListener("message", listen);
    document.body.append(frame);
  }
}
