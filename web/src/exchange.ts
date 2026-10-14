// Import and export: CSV (Archi's format), merging another model ("Import Model…"), and new
// models. The formats themselves live in the Rust core and are checked against real Archi;
// this module only adds the dialogs and file handling.

import { t } from "./i18n";
import { ArchiModel } from "./pkg/archimate";

export interface FileCommand {
  label: string;
  run: () => void;
  /** Needs an open model (exports, merge). */
  needsModel?: boolean;
}

export interface ExchangeHost {
  model(): ArchiModel | null;
  /** Make `model` the open model (a new one replaces the current, after asking about unsaved changes). */
  open(model: ArchiModel, fileName: string): void;
  /** Re-read the open model after an import. */
  refresh(): void;
  download(name: string, content: BlobPart, type: string): void;
  fileName(): string;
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
export function dialog(title: string, body: (HTMLElement | string)[], buttons: { label: string; value: string; primary?: boolean }[], className = ""): Promise<string> {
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

function para(text: string, className = ""): HTMLParagraphElement {
  const p = document.createElement("p");
  p.textContent = text;
  if (className) p.className = className;
  return p;
}

function check(label: string, name: string, checked = false): HTMLLabelElement {
  const l = document.createElement("label");
  l.className = "opt";
  const i = document.createElement("input");
  i.type = "checkbox";
  i.name = name;
  i.checked = checked;
  l.append(i, ` ${label}`);
  return l;
}

function field(label: string, control: HTMLElement): HTMLLabelElement {
  const l = document.createElement("label");
  l.className = "opt row";
  const s = document.createElement("span");
  s.textContent = label;
  l.append(s, control);
  return l;
}

/** Status messages of an import (Archi's model importer status dialog). */
async function showStatus(title: string, messages: string[]) {
  const list = document.createElement("ul");
  list.className = "status-list";
  for (const m of messages.length ? messages : [t("Nothing updated.")]) {
    const li = document.createElement("li");
    li.textContent = m;
    if (m.startsWith("[Warn]")) li.className = "warn";
    list.appendChild(li);
  }
  await dialog(title, [list], [{ label: t("OK"), value: "ok", primary: true }], "status-dialog");
}

async function showError(title: string, e: unknown) {
  const msg = e instanceof Error ? e.message : String(e);
  await dialog(title, [para(msg, "error")], [{ label: t("OK"), value: "ok", primary: true }], "error-dialog");
}

/** Which file of a CSV set: Archi requires the name (without .csv) to end with the kind. */
function csvKind(name: string): "elements" | "relations" | "properties" | null {
  const base = name.replace(/\.csv$/i, "");
  for (const k of ["elements", "relations", "properties"] as const) if (base.endsWith(k)) return k;
  return null;
}

async function readCsvSet(): Promise<{ elements?: string; relations?: string; properties?: string } | null> {
  const files = await pickFiles(".csv,text/csv", true);
  if (!files.length) return null;
  const set: { elements?: string; relations?: string; properties?: string } = {};
  for (const f of files) {
    const kind = csvKind(f.name);
    if (!kind) throw new Error("File should contain element, relations, or properties information");
    set[kind] = await f.text();
  }
  return set;
}

function seed(): bigint {
  return crypto.getRandomValues(new BigUint64Array(1))[0];
}

export function registerExchange(host: ExchangeHost, imports: FileCommand[], exports: FileCommand[]) {
  // ── CSV export ──
  exports.push({
    label: t("Model to CSV…"),
    needsModel: true,
    run: async () => {
      const model = host.model();
      if (!model) return;
      const delimiter = document.createElement("select");
      delimiter.name = "delimiter";
      for (const [v, text] of [[",", t("Comma (,)")], [";", t("Semicolon (;)")], ["\t", t("Tab")]]) delimiter.add(new Option(text, v));
      const encoding = document.createElement("select");
      encoding.name = "encoding";
      for (const v of ["UTF-8", "UTF-8 BOM"]) encoding.add(new Option(v, v));
      const prefix = document.createElement("input");
      prefix.name = "prefix";
      prefix.placeholder = "(none)";
      const strip = check(t("Strip newlines"), "strip");
      const excel = check(t("Excel compatible"), "excel");
      const ok = await dialog(
        t("Export Model to CSV"),
        [
          para(t("Writes elements.csv, relations.csv and properties.csv in Archi's CSV format.")),
          field(t("Delimiter"), delimiter),
          field(t("Encoding"), encoding),
          field(t("File prefix"), prefix),
          strip,
          excel,
        ],
        [
          { label: t("Cancel"), value: "" },
          { label: t("Export"), value: "ok", primary: true },
        ],
        "csv-export-dialog",
      );
      if (ok !== "ok") return;
      const files = model.exportCsv({
        delimiter: delimiter.value,
        prefix: prefix.value.trim(),
        bom: encoding.value === "UTF-8 BOM",
        strip_newlines: strip.querySelector("input")!.checked,
        excel_compatible: excel.querySelector("input")!.checked,
      }) as { name: string; content: string }[];
      for (const f of files) host.download(f.name, f.content, "text/csv;charset=utf-8");
    },
  });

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
        await showError("Import Open Exchange File", e);
      }
    },
  });

  // ── CSV import ──
  imports.push({
    label: t("CSV into this Model…"),
    needsModel: true,
    run: async () => {
      const model = host.model();
      if (!model) return;
      try {
        const set = await readCsvSet();
        if (!set) return;
        const status = model.importCsv(set.elements, set.relations, set.properties);
        host.refresh();
        await showStatus("Import CSV", status);
      } catch (e) {
        await showError("Import CSV", e);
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
        await showError("Import CSV", e);
      }
    },
  });

  // ── merge another model ──
  imports.push({
    label: t("Model into this Model (merge)…"),
    needsModel: true,
    run: async () => {
      const model = host.model();
      if (!model) return;
      const [file] = await pickFiles(".archimate,.xml");
      if (!file) return;
      const update = check(t("Update existing objects and folders"), "update");
      const updateAll = check(t("Update model information and top-level folders"), "updateAll");
      const updateBox = update.querySelector("input")!;
      const allBox = updateAll.querySelector("input")!;
      allBox.disabled = true;
      updateBox.addEventListener("change", () => {
        allBox.disabled = !updateBox.checked;
        if (!updateBox.checked) allBox.checked = false;
      });
      const ok = await dialog(
        "Import Model",
        [para(t("Import '{file}' into this model. Objects are matched by id; nothing is deleted.", { file: file.name })), update, updateAll],
        [
          { label: t("Cancel"), value: "" },
          { label: t("Import"), value: "ok", primary: true },
        ],
        "merge-dialog",
      );
      if (ok !== "ok") return;
      try {
        const status = model.importModel(await file.text(), updateBox.checked, allBox.checked);
        host.refresh();
        await showStatus("Import Model", status);
      } catch (e) {
        await showError("Import Model", e);
      }
    },
  });
}
