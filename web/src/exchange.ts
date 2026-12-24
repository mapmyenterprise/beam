// Import and export: CSV import (Archi's format; CSV and Excel export: table-export.ts),
// Open Exchange Format, merging another model ("Import Model…"), and new models. The formats
// themselves live in the Rust core and are checked against real Archi; this module only adds the
// dialogs and file handling. What goes into the open model is reviewed first (import-review.ts).

import { isOpenExchange, readBytes } from "./change-texts";
import { t } from "./i18n";
import type { ImportFile } from "./import-review";
import { ArchiModel } from "./pkg/archimate";

export interface FileCommand {
  label: string;
  run: () => void | Promise<void>;
  /** Needs an open model (exports, merge). */
  needsModel?: boolean;
}

export interface ExchangeHost {
  model(): ArchiModel | null;
  /** Make `model` the open model (a new one replaces the current, after asking about unsaved changes). */
  open(model: ArchiModel, fileName: string): void;
  /** Change the open model through the session (imports, merges), so every view of it refreshes. */
  change<T>(f: (model: ArchiModel) => T): T;
  download(name: string, content: BlobPart, type: string): void;
  /** An error from the core in words. */
  explain(error: unknown): string;
  fileName(): string;
  /** Show what an import into the open model would change, and let the user decide. */
  review(file: ImportFile): Promise<void>;
}

/** Pick files with a temporary file input. Resolves to [] on cancel. */
export function pickFiles(accept: string, multiple = false): Promise<File[]> {
  return new Promise((resolve) => {
    const input = document.createElement("input");
    input.type = "file";
    input.accept = accept;
    input.multiple = multiple;
    input.style.display = "none";
    input.addEventListener("change", () => {
      resolve([...(input.files ?? [])]);
      input.remove();
    });
    input.addEventListener("cancel", () => {
      resolve([]);
      input.remove();
    });
    document.body.appendChild(input);
    input.click();
  });
}

/** A modal dialog; resolves to the value of the button pressed ("" for Esc). */
export function dialog(
  title: string,
  body: (HTMLElement | string)[],
  buttons: { label: string; value: string; primary?: boolean }[],
  className = "",
): Promise<string> {
  return new Promise((resolve) => {
    const dlg = document.createElement("dialog");
    dlg.className = `app-dialog ${className}`.trim();
    const h = document.createElement("h3");
    h.textContent = title;
    const form = document.createElement("form");
    form.method = "dialog";
    form.append(...body);
    const row = document.createElement("div");
    row.className = "buttons";
    for (const b of buttons) {
      const btn = document.createElement("button");
      btn.value = b.value;
      btn.textContent = b.label;
      if (b.primary) btn.className = "primary";
      else if (buttons.some((other) => other.primary)) {
        // Enter in a text field presses the form's first submit button: only the primary one is that.
        btn.type = "button";
        btn.addEventListener("click", () => dlg.close(b.value));
      }
      row.appendChild(btn);
    }
    form.appendChild(row);
    dlg.append(h, form);
    dlg.addEventListener("close", () => {
      dlg.remove();
      resolve(dlg.returnValue);
    });
    document.body.appendChild(dlg);
    dlg.showModal();
    row.querySelector<HTMLButtonElement>(".primary")?.focus();
  });
}

export function para(text: string, className = ""): HTMLParagraphElement {
  const p = document.createElement("p");
  p.textContent = text;
  if (className) p.className = className;
  return p;
}

export function check(label: string, name: string, checked = false): HTMLLabelElement {
  const l = document.createElement("label");
  l.className = "opt";
  const i = document.createElement("input");
  i.type = "checkbox";
  i.name = name;
  i.checked = checked;
  l.append(i, ` ${label}`);
  return l;
}

export function field(label: string, control: HTMLElement): HTMLLabelElement {
  const l = document.createElement("label");
  l.className = "opt row";
  const s = document.createElement("span");
  s.textContent = label;
  l.append(s, control);
  return l;
}

export async function showError(title: string, e: unknown) {
  const msg = e instanceof Error ? e.message : String(e);
  await dialog(title, [para(msg, "error")], [{ label: t("OK"), value: "ok", primary: true }], "error-dialog");
}

/** Which file of a CSV set: Archi requires the name (without .csv) to end with the kind. */
function csvKind(name: string): "elements" | "relations" | "properties" | null {
  const base = name.replace(/\.csv$/i, "");
  for (const k of ["elements", "relations", "properties"] as const) if (base.endsWith(k)) return k;
  return null;
}

/** Archi's CSV files by what is in them, and their names. */
interface CsvSet {
  name: string;
  elements?: string;
  relations?: string;
  properties?: string;
}

async function readCsvSet(): Promise<CsvSet | null> {
  const files = await pickFiles(".csv,text/csv", true);
  if (!files.length) return null;
  const set: CsvSet = { name: files.map((f) => f.name).join(", ") };
  for (const f of files) {
    const kind = csvKind(f.name);
    if (!kind) throw new Error("File should contain element, relations, or properties information");
    set[kind] = new TextDecoder().decode(await readBytes(f));
  }
  return set;
}

function seed(): bigint {
  return crypto.getRandomValues(new BigUint64Array(1))[0];
}

export function registerExchange(host: ExchangeHost, imports: FileCommand[], exports: FileCommand[]) {
  // ── Open Exchange Format ──
  exports.push({
    label: t("Model to Open Exchange File…"),
    needsModel: true,
    run: async () => {
      const model = host.model();
      if (!model) return;
      const folders = check(t("Include folders (organizations)"), "folders");
      const lang = document.createElement("input");
      lang.name = "lang";
      lang.placeholder = "(none)";
      lang.size = 6;
      const ok = await dialog(
        t("Export Model to Open Exchange File"),
        [para(t("ArchiMate 3.1 Open Exchange Format (.xml), as Archi writes it.")), folders, field(t("Language (xml:lang)"), lang)],
        [
          { label: t("Cancel"), value: "" },
          { label: t("Export"), value: "ok", primary: true },
        ],
        "oef-export-dialog",
      );
      if (ok !== "ok") return;
      const xml = model.exportOef(folders.querySelector("input")!.checked, lang.value.trim() || undefined);
      host.download(host.fileName().replace(/\.archimate$/i, "") + ".xml", xml, "application/xml");
    },
  });
  imports.push({
    label: t("Open Exchange File…"),
    run: async () => {
      const [file] = await pickFiles(".xml,application/xml,text/xml");
      if (!file) return;
      try {
        const model = ArchiModel.fromOef(await file.text(), seed());
        host.open(model, file.name.replace(/\.xml$/i, "") + ".archimate");
      } catch (e) {
        await showError(t("Import Open Exchange File"), e);
      }
    },
  });

  // ── CSV import ──
  imports.push({
    label: t("CSV into this Model…"),
    needsModel: true,
    run: async () => {
      if (!host.model()) return;
      try {
        const set = await readCsvSet();
        if (set) await host.review({ kind: "csv", ...set });
      } catch (e) {
        await showError(t("Import CSV"), e);
      }
    },
  });
  imports.push({
    label: t("CSV as New Model…"),
    run: async () => {
      try {
        const set = await readCsvSet();
        if (!set) return;
        const model = ArchiModel.newModel("", seed());
        try {
          model.importCsv(set.elements, set.relations, set.properties);
        } catch (e) {
          model.free();
          throw e;
        }
        model.markSaved();
        host.open(model, "imported.archimate");
      } catch (e) {
        await showError(t("Import CSV"), e);
      }
    },
  });

  // ── merge another model ──
  const intoThis = (accept: string) => async () => {
    if (!host.model()) return;
    const [file] = await pickFiles(accept);
    if (!file) return;
    const { name } = file;
    let oef = !accept.includes(".archimate");
    try {
      const bytes = await readBytes(file);
      // An Open Exchange file is one whichever entry it was picked with.
      oef ||= isOpenExchange(bytes);
      await host.review(oef ? { kind: "oef", name, xml: new TextDecoder().decode(bytes) } : { kind: "model", name, bytes });
    } catch (e) {
      await showError(oef ? t("Import Open Exchange File") : t("Import Model"), e);
    }
  };
  imports.push(
    { label: t("Model into this Model (merge)…"), needsModel: true, run: intoThis(".archimate,.xml") },
    { label: t("Open Exchange File into this Model…"), needsModel: true, run: intoThis(".xml,application/xml,text/xml") },
  );
}
