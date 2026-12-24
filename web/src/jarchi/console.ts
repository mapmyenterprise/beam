// Script console (bottom panel, "Scripts" tab): open .ajs files or a script folder, run against
// the open model in a worker, show console output. A run works on the model as it was when it
// started; what it changed goes into the model as it is when it ends (story 144), one undo step
// "Script", as in jArchi; `model.save(path)` offers the saved model as a download, and the files
// written with `$.fs.writeFile` are offered after the run (one as itself, several as a ZIP).

import { t } from "../i18n";
import { ArchiModel } from "../pkg/archimate";
import { isWorkerMessage, type RunRequest } from "./messages";

export interface ScriptHost {
  /** The open model as XML and its id, or null if none is open. */
  model(): { xml: string; id: string } | null;
  /**
   * Make what a script changed in its copy of the model `id`, as one undo step. How many objects
   * were left out because they (or what they need) are gone; throws, with the model unchanged, when
   * the changes cannot be made.
   */
  applyChanges(changes: string, id: string): number;
  /** An error of `applyChanges` in words. */
  explain(error: unknown): string;
  /** Ids selected in the view / tree, for `selection`. */
  selection(): string[];
  /** Offer a model saved by the script (`model.save(path)`) as a download. */
  saveAs(name: string, xml: string): void;
  /** Offer a file the script wrote (`$.fs.writeFile`) as a download. */
  download(name: string, bytes: Uint8Array, type: string): void;
}

/** A size as people read it: 812 B, 3.4 kB, 1.2 MB. */
const size = (n: number) => (n < 1000 ? `${n} B` : n < 1e6 ? `${(n / 1000).toFixed(1)} kB` : `${(n / 1e6).toFixed(1)} MB`);

/**
 * The names of the written files inside the ZIP: relative to the script's folder when they are in it,
 * else the path without drive and leading slashes (`C:\\temp\\a.csv` → `temp/a.csv`). No `..` stays, so
 * unpacking writes nowhere else, and no name comes twice.
 */
function entryNames(paths: string[], scriptDir: string): string[] {
  const taken = new Set<string>();
  return paths.map((path) => {
    const p = path.replace(/\\/g, "/");
    const inside = p.startsWith(scriptDir) ? p.slice(scriptDir.length) : p.replace(/^[A-Za-z]:/, "");
    const plain =
      inside
        .split("/")
        .filter((part) => part && part !== "." && part !== "..")
        .join("/") || "file";
    let name = plain;
    for (let n = 2; taken.has(name.toLowerCase()); n++) name = plain.replace(/(\.[^./]*)?$/, ` (${n})$1`);
    taken.add(name.toLowerCase());
    return name;
  });
}

const $ = <T extends HTMLElement>(sel: string, root: ParentNode = document) => root.querySelector(sel) as T;

export function initScriptConsole(panel: HTMLElement, host: ScriptHost) {
  panel.innerHTML = `
    <div class="script-bar">
      <label class="button">Open script…<input type="file" accept=".ajs,.js" multiple hidden data-open-files /></label>
      <label class="button">Open folder…<input type="file" webkitdirectory hidden data-open-folder /></label>
      <select data-script-list title="${t("Scripts in the opened folder")}"></select>
      <button class="primary" data-run title="${t("Run (Ctrl+Enter)")}">▶ ${t("Run")}</button>
      <button data-stop disabled>■ Stop</button>
      <button data-clear>Clear console</button>
      <span class="muted small" data-script-status></span>
    </div>
    <div class="script-body">
      <textarea data-code spellcheck="false" placeholder="// jArchi script, e.g.\n$(&quot;business-actor&quot;).each(function (a) { console.log(a.name); });"></textarea>
      <pre data-output aria-live="polite"></pre>
    </div>`;
  const code = $<HTMLTextAreaElement>("[data-code]", panel);
  const output = $<HTMLPreElement>("[data-output]", panel);
  const list = $<HTMLSelectElement>("[data-script-list]", panel);
  const runBtn = $<HTMLButtonElement>("[data-run]", panel);
  const stopBtn = $<HTMLButtonElement>("[data-stop]", panel);
  const status = $<HTMLSpanElement>("[data-script-status]", panel);

  /** Virtual files for load(): "/scripts/<relative path>". */
  let files: Record<string, string> = {};
  let current = "/scripts/script.ajs";
  let worker: Worker | null = null;
  list.hidden = true;

  const print = (text: string, kind: "log" | "error" | "info" = "log") => {
    const line = document.createElement("div");
    line.className = `line ${kind}`;
    line.textContent = text;
    output.appendChild(line);
    output.scrollTop = output.scrollHeight;
  };

  const showScript = (path: string) => {
    current = path;
    code.value = files[path] ?? "";
    status.textContent = path.replace(/^\/scripts\//, "");
  };

  async function addFiles(picked: File[], useRelative: boolean) {
    for (const f of picked) {
      const rel = useRelative ? (f as File & { webkitRelativePath: string }).webkitRelativePath || f.name : f.name;
      files[`/scripts/${rel}`] = await f.text();
    }
    const scripts = Object.keys(files)
      .filter((p) => p.endsWith(".ajs"))
      .sort();
    list.replaceChildren(...scripts.map((p) => new Option(p.replace(/^\/scripts\//, ""), p)));
    list.hidden = scripts.length < 2;
    const first = picked
      .map((f) => `/scripts/${useRelative ? (f as File & { webkitRelativePath: string }).webkitRelativePath || f.name : f.name}`)
      .find((p) => p.endsWith(".ajs"));
    if (first) {
      list.value = first;
      showScript(first);
    }
  }

  $<HTMLInputElement>("[data-open-files]", panel).addEventListener("change", async (e) => {
    const input = e.target as HTMLInputElement;
    await addFiles([...(input.files ?? [])], false);
    input.value = "";
  });
  $<HTMLInputElement>("[data-open-folder]", panel).addEventListener("change", async (e) => {
    const input = e.target as HTMLInputElement;
    files = {};
    await addFiles([...(input.files ?? [])], true);
    input.value = "";
  });
  list.addEventListener("change", () => {
    files[current] = code.value;
    showScript(list.value);
  });
  $<HTMLButtonElement>("[data-clear]", panel).addEventListener("click", () => output.replaceChildren());

  const finish = () => {
    worker?.terminate();
    worker = null;
    runBtn.disabled = false;
    stopBtn.disabled = true;
  };

  /** The files the run wrote: named on the console, then one download (several as a ZIP). */
  function offerFiles(written: { path: string; bytes: Uint8Array }[]) {
    if (written.length === 0) return;
    const dir = current.slice(0, current.lastIndexOf("/") + 1);
    for (const f of written) print(t("Wrote {path} ({size})", { path: f.path, size: size(f.bytes.length) }), "info");
    let name: string;
    if (written.length === 1) {
      name = written[0].path.split(/[\\/]/).pop() || "file";
      host.download(name, written[0].bytes, "application/octet-stream");
    } else {
      const all = new Uint8Array(written.reduce((n, f) => n + f.bytes.length, 0));
      let at = 0;
      for (const f of written) {
        all.set(f.bytes, at);
        at += f.bytes.length;
      }
      const names = entryNames(
        written.map((f) => f.path),
        dir,
      );
      const zip = ArchiModel.zipFiles(
        names,
        Uint32Array.from(written, (f) => f.bytes.length),
        all,
      );
      name = `${(current.split("/").pop() || "script").replace(/\.[^.]*$/, "")}-files.zip`;
      host.download(name, zip, "application/zip");
    }
    print(t("The browser cannot write to disk: offered as the download {name}", { name }), "info");
  }

  function applyChanges(changes: string, id: string) {
    try {
      const left = host.applyChanges(changes, id);
      if (left === 1) print(t("1 object was left out: it, or what it needs, was deleted while the script ran."), "info");
      else if (left > 1) print(t("{n} objects were left out: they, or what they need, were deleted while the script ran.", { n: left }), "info");
    } catch (e) {
      print(t("The script's changes were not taken over: {reason}", { reason: host.explain(e) }), "error");
    }
  }

  function run() {
    const model = host.model();
    if (!model) {
      print("Open a model first.", "error");
      return;
    }
    if (worker) return;
    files[current] = code.value;
    runBtn.disabled = true;
    stopBtn.disabled = false;
    print(t("Running {script}…", { script: current.replace(/^\/scripts\//, "") }), "info");
    const started = performance.now();
    const own = new Worker(new URL("./worker.ts", import.meta.url), { type: "module" });
    worker = own;
    own.onmessage = (ev: MessageEvent<unknown>) => {
      const msg = ev.data;
      // Stopped, or finished already.
      if (worker !== own || !isWorkerMessage(msg)) return;
      if (msg.type === "console") {
        print(msg.text, msg.kind);
        return;
      }
      finish();
      if (msg.changes !== null) applyChanges(msg.changes, model.id);
      for (const s of msg.saves) host.saveAs(s.path.split(/[\\/]/).pop() || "model.archimate", s.xml);
      offerFiles(msg.files);
      const secs = ((performance.now() - started) / 1000).toFixed(2);
      print(
        msg.ok
          ? msg.changes !== null
            ? t("Script finished ({s} s).", { s: secs })
            : t("Script finished ({s} s), model unchanged.", { s: secs })
          : t("Script stopped with an error ({s} s).", { s: secs }),
        msg.ok ? "info" : "error",
      );
    };
    own.onerror = (e) => {
      if (worker !== own) return;
      finish();
      print(t("Script worker failed: {error}", { error: e.message }), "error");
    };
    const req: RunRequest = { xml: model.xml, code: code.value, file: current, files: { ...files }, selection: host.selection() };
    own.postMessage(req);
  }

  runBtn.addEventListener("click", run);
  stopBtn.addEventListener("click", () => {
    finish();
    print("Script stopped; the model is unchanged.", "error");
  });
  code.addEventListener("keydown", (e) => {
    if (e.key === "Enter" && (e.ctrlKey || e.metaKey)) {
      e.preventDefault();
      run();
    } else if (e.key === "Tab") {
      e.preventDefault();
      code.setRangeText("  ", code.selectionStart, code.selectionEnd, "end");
    }
  });

  return {
    /** Put a script into the editor (e.g. from the context menu). */
    open(text: string, path = "/scripts/script.ajs") {
      files[path] = text;
      showScript(path);
    },
    run,
  };
}
