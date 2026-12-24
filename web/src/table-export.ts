// Table export: the model as CSV files (Archi's format) or an Excel workbook. What an export
// looks like (tables, columns, header texts, CSV options) is an export profile, edited in
// Settings ▸ Export and kept in this browser. The tables themselves are built in the Rust core
// (tables.rs); the built-in "Archi CSV" profile writes exactly Archi's three files.

import { t } from "./i18n";
import { ArchiModel } from "./pkg/archimate";
import { check, dialog, field, para, showError, pickFiles, type ExchangeHost } from "./exchange";

export interface TableChoice {
  table: string;
  /** Chosen columns, in output order. */
  columns: string[];
  /** Column → header text (default: the column name). */
  headers: Record<string, string>;
}

export interface ExportProfile {
  id: string;
  name: string;
  format: "csv" | "xlsx";
  /** Exported tables, in output order. */
  tables: TableChoice[];
  csv: { delimiter: string; encoding: "UTF-8" | "UTF-8 BOM" | "Windows-1252"; prefix: string; stripNewlines: boolean; excelCompatible: boolean };
}

interface TableInfo {
  name: string;
  columns: string[];
  archi: number;
}

/** What an export covers: folder, concept and view ids (none: the whole model). */
export interface ScopeChoice {
  label: string;
  items: string[];
}

export interface TableExportHost extends ExchangeHost {
  /** Scopes besides the whole model, e.g. the current view or the selection on it. */
  scopes(): ScopeChoice[];
  /** Open Settings at the export profiles. */
  openSettings(section: string): Promise<void>;
  status(text: string): void;
}

let catalogue: TableInfo[] | null = null;
export function tableCatalogue(): TableInfo[] {
  return (catalogue ??= ArchiModel.tableCatalogue() as TableInfo[]);
}

/** Readable table names; the file and sheet names stay the table names. */
export function tableLabel(table: string): string {
  const labels: Record<string, string> = {
    elements: t("Elements"),
    relations: t("Relations"),
    properties: t("Properties"),
    views: t("Views"),
    view_objects: t("View objects"),
    view_connections: t("View connections"),
    folders: t("Folders"),
  };
  return labels[table] ?? table;
}

const CSV_DEFAULTS: ExportProfile["csv"] = { delimiter: ",", encoding: "UTF-8", prefix: "", stripNewlines: false, excelCompatible: false };

function allTables(archiOnly: boolean): TableChoice[] {
  return tableCatalogue()
    .filter((i) => !archiOnly || i.archi > 0)
    .map((i) => ({ table: i.name, columns: archiOnly ? i.columns.slice(0, i.archi) : [...i.columns], headers: {} }));
}

/** The built-in profiles: they can be changed and reset, not deleted. */
export function builtinProfiles(): ExportProfile[] {
  return [
    { id: "archi-csv", name: t("Archi CSV"), format: "csv", tables: allTables(true), csv: { ...CSV_DEFAULTS } },
    { id: "all-csv", name: t("All tables (CSV)"), format: "csv", tables: allTables(false), csv: { ...CSV_DEFAULTS } },
    { id: "excel", name: t("Excel workbook"), format: "xlsx", tables: allTables(false), csv: { ...CSV_DEFAULTS } },
  ];
}

export const isBuiltin = (id: string) => builtinProfiles().some((p) => p.id === id);

const PROFILES_KEY = "beam.exportProfiles";
const LAST_KEY = "beam.exportLast";

function read<T>(key: string, fallback: T): T {
  try {
    const v = localStorage.getItem(key);
    return v ? (JSON.parse(v) as T) : fallback;
  } catch {
    return fallback;
  }
}

function write(key: string, value: unknown) {
  try {
    localStorage.setItem(key, JSON.stringify(value));
  } catch {
    // private window or blocked storage: settings last for this page only
  }
}

/** Keep only tables and columns the core knows (a stored profile may predate a change). */
function clean(p: ExportProfile): ExportProfile {
  const info = new Map(tableCatalogue().map((i) => [i.name, i]));
  return {
    ...p,
    csv: { ...CSV_DEFAULTS, ...p.csv },
    tables: (p.tables ?? [])
      .filter((c) => info.has(c.table))
      .map((c) => ({ table: c.table, columns: (c.columns ?? []).filter((col) => info.get(c.table)!.columns.includes(col)), headers: c.headers ?? {} })),
  };
}

let memory: ExportProfile[] | null = null;

/** Stored profiles, built-ins first (their stored version if changed). */
export function loadProfiles(): ExportProfile[] {
  const stored = memory ?? read<ExportProfile[]>(PROFILES_KEY, []);
  // Built-ins keep their (translated) name.
  const builtins = builtinProfiles().map((b) => {
    const s = stored.find((s) => s.id === b.id);
    return s ? { ...s, name: b.name } : b;
  });
  return [...builtins, ...stored.filter((s) => !isBuiltin(s.id))].map(clean);
}

export function saveProfiles(profiles: ExportProfile[]) {
  memory = profiles;
  write(PROFILES_KEY, profiles);
}

/** Shared profile files (docs/DECISIONS.md "Format versions"). */
const PROFILE_FORMAT = 1;
const PROFILE_KIND = "beam-export-profiles";
interface ProfileFile {
  beamFormat: number;
  kind: string;
  profiles: ExportProfile[];
}

export function readProfileFile(text: string): ExportProfile[] {
  let data: Partial<ProfileFile>;
  try {
    data = JSON.parse(text) as Partial<ProfileFile>;
  } catch {
    data = {};
  }
  if (data.kind !== PROFILE_KIND || typeof data.beamFormat !== "number" || !Array.isArray(data.profiles)) throw new Error(t("Not a Beam export profile file."));
  if (data.beamFormat > PROFILE_FORMAT)
    throw new Error(
      t("This file was written by a newer Beam (format {format}); this version reads format {supported}.", {
        format: data.beamFormat,
        supported: PROFILE_FORMAT,
      }),
    );
  return data.profiles;
}

interface LastChoice {
  csv?: string;
  xlsx?: string;
  delivery?: "zip" | "folder" | "files";
  related?: boolean;
}

/** Delimiter, encoding and line breaks of the CSV profile used last, for other tables (the Query tab). */
export function lastCsvOptions(): { delimiter: string; encoding: string; strip_newlines: boolean } {
  const id = read<LastChoice>(LAST_KEY, {}).csv ?? "archi-csv";
  const { csv } = loadProfiles().find((p) => p.id === id) ?? builtinProfiles()[0];
  return { delimiter: csv.delimiter, encoding: csv.encoding, strip_newlines: csv.stripNewlines };
}

const folderSupported = () => "showDirectoryPicker" in window;

function baseName(fileName: string): string {
  return fileName.replace(/\.[^.]*$/, "") || "model";
}

function summary(p: ExportProfile): string {
  const tables = p.tables
    .filter((c) => c.columns.length)
    .map((c) => `${c.table} (${c.columns.length})`)
    .join(", ");
  if (p.format === "xlsx") return t("Excel workbook: {tables}", { tables: tables || t("no tables") });
  const delimiter = p.csv.delimiter === "\t" ? t("Tab") : p.csv.delimiter === ";" ? t("Semicolon (;)") : t("Comma (,)");
  return t("CSV · {delimiter} · {encoding}: {tables}", { delimiter, encoding: p.csv.encoding, tables: tables || t("no tables") });
}

/** The export itself: build the files in the core and hand them out. */
async function runExport(host: TableExportHost, model: ArchiModel, p: ExportProfile, scope: ScopeChoice, related: boolean, delivery: LastChoice["delivery"]) {
  const tables = p.tables.filter((c) => c.columns.length);
  if (!tables.length) throw new Error(t("The profile '{name}' exports no tables.", { name: p.name }));
  const format = p.format === "xlsx" ? "xlsx" : delivery === "zip" ? "csv-zip" : "csv";
  const files = model.exportTables({
    tables,
    scope: { items: scope.items, related },
    format,
    csv: {
      delimiter: p.csv.delimiter,
      prefix: p.csv.prefix.trim(),
      encoding: p.csv.encoding,
      strip_newlines: p.csv.stripNewlines,
      excel_compatible: p.csv.excelCompatible,
    },
  }) as { name: string; data: Uint8Array }[];
  const base = baseName(host.fileName());
  if (format === "xlsx") return host.download(`${base}.xlsx`, files[0].data, "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet");
  if (format === "csv-zip") return host.download(`${base}-csv.zip`, files[0].data, "application/zip");
  const type = p.csv.encoding === "Windows-1252" ? "text/csv;charset=windows-1252" : "text/csv;charset=utf-8";
  if (delivery === "folder") {
    const dir = await (window as unknown as { showDirectoryPicker(o: object): Promise<FileSystemDirectoryHandle> }).showDirectoryPicker({
      id: "beam-csv",
      mode: "readwrite",
    });
    for (const f of files) {
      const w = await (await dir.getFileHandle(f.name, { create: true })).createWritable();
      await w.write(f.data);
      await w.close();
    }
    host.status(t("Wrote {count} files to folder '{folder}'.", { count: files.length, folder: dir.name }));
    return;
  }
  for (const f of files) host.download(f.name, f.data, type);
}

/** The export dialog: profile, scope, and for CSV how the files arrive. */
export async function exportTablesDialog(host: TableExportHost, format: "csv" | "xlsx", initialScope?: ScopeChoice) {
  const model = host.model();
  if (!model) return;
  const last = read<LastChoice>(LAST_KEY, {});

  const profile = document.createElement("select");
  profile.name = "profile";
  const fill = () => {
    const keep = profile.value || last[format] || (format === "xlsx" ? "excel" : "archi-csv");
    profile.replaceChildren();
    const profiles = loadProfiles();
    for (const f of ["csv", "xlsx"] as const) {
      const group = document.createElement("optgroup");
      group.label = f === "csv" ? "CSV" : "Excel";
      for (const p of profiles.filter((p) => p.format === f)) group.append(new Option(p.name, p.id));
      if (group.childElementCount) profile.append(group);
    }
    profile.value = profiles.some((p) => p.id === keep) ? keep : (profiles.find((p) => p.format === format)?.id ?? profiles[0].id);
  };
  fill();
  const edit = document.createElement("button");
  edit.type = "button";
  edit.textContent = t("Edit Profiles…");
  edit.className = "link";
  const profileRow = field(t("Profile"), profile);
  profileRow.append(edit);
  const about = para("", "summary");

  const scopes: ScopeChoice[] = [{ label: t("Whole model"), items: [] }, ...(initialScope ? [initialScope] : []), ...host.scopes()];
  const scopeBox = document.createElement("fieldset");
  scopeBox.className = "scope";
  scopeBox.append(Object.assign(document.createElement("legend"), { textContent: t("Export") }));
  scopes.forEach((s, i) => {
    const l = document.createElement("label");
    l.className = "opt";
    const r = Object.assign(document.createElement("input"), { type: "radio", name: "scope", value: String(i), checked: initialScope ? i === 1 : i === 0 });
    l.append(r, ` ${s.label}`);
    scopeBox.append(l);
  });
  const related = check(t("Add relationships between exported elements"), "related", last.related ?? true);
  scopeBox.append(related);

  const delivery = document.createElement("select");
  delivery.name = "delivery";
  delivery.add(new Option(t("One ZIP file"), "zip"));
  if (folderSupported()) delivery.add(new Option(t("Into a folder…"), "folder"));
  delivery.add(new Option(t("Separate downloads"), "files"));
  delivery.value = [...delivery.options].some((o) => o.value === last.delivery) ? last.delivery! : "zip";
  const deliveryRow = field(t("Files"), delivery);

  const current = () => loadProfiles().find((p) => p.id === profile.value)!;
  const update = () => {
    const p = current();
    about.textContent = summary(p);
    deliveryRow.hidden = p.format !== "csv";
    const whole = scopeBox.querySelector<HTMLInputElement>("input[name=scope]:checked")?.value === "0";
    related.querySelector("input")!.disabled = whole;
  };
  profile.addEventListener("change", update);
  scopeBox.addEventListener("change", update);
  edit.addEventListener("click", async () => {
    await host.openSettings("export");
    fill();
    update();
  });
  update();

  const ok = await dialog(
    format === "xlsx" ? t("Export Model to Excel") : t("Export Model to CSV"),
    [profileRow, about, scopeBox, deliveryRow],
    [
      { label: t("Cancel"), value: "" },
      { label: t("Export"), value: "ok", primary: true },
    ],
    "table-export-dialog",
  );
  if (ok !== "ok") return;
  const p = current();
  const scope = scopes[Number(scopeBox.querySelector<HTMLInputElement>("input[name=scope]:checked")?.value ?? 0)];
  const choice: LastChoice = { ...last, [p.format]: p.id, related: related.querySelector("input")!.checked };
  if (p.format === "csv") choice.delivery = delivery.value as LastChoice["delivery"];
  write(LAST_KEY, choice);
  try {
    await runExport(host, model, p, scope, scope.items.length > 0 && !!choice.related, choice.delivery);
  } catch (e) {
    if (e instanceof DOMException && e.name === "AbortError") return; // folder picker cancelled
    await showError(t("Export"), e);
  }
}

// ── Settings ▸ Export: the profile editor ──

const button = (text: string, title = "") => Object.assign(document.createElement("button"), { type: "button", textContent: text, title });

/** The profile editor, for the Settings dialog. Changes are saved at once. */
export function renderProfileEditor(root: HTMLElement) {
  let profiles = loadProfiles();
  let selected = profiles[0].id;
  const save = () => saveProfiles(profiles);

  const draw = () => {
    const p = profiles.find((x) => x.id === selected) ?? profiles[0];
    selected = p.id;
    root.replaceChildren();
    root.append(
      para(t("An export profile sets what a CSV or Excel export contains: tables, columns, header texts and CSV options. Profiles are kept in this browser.")),
    );

    // Profile list and actions.
    const pick = document.createElement("select");
    pick.name = "profile";
    for (const x of profiles) pick.add(new Option(`${x.name} (${x.format === "xlsx" ? "Excel" : "CSV"})`, x.id));
    pick.value = p.id;
    pick.addEventListener("change", () => {
      selected = pick.value;
      draw();
    });
    const add = button(t("New"));
    add.addEventListener("click", () => {
      const n = { ...structuredClone(builtinProfiles()[1]), id: `p-${Date.now().toString(36)}`, name: t("New profile") };
      profiles.push(n);
      selected = n.id;
      save();
      draw();
    });
    const copy = button(t("Duplicate"));
    copy.addEventListener("click", () => {
      const n = { ...structuredClone(p), id: `p-${Date.now().toString(36)}`, name: t("{name} (copy)", { name: p.name }) };
      profiles.push(n);
      selected = n.id;
      save();
      draw();
    });
    const del = button(isBuiltin(p.id) ? t("Reset") : t("Delete"), isBuiltin(p.id) ? t("Back to the built-in settings") : "");
    del.addEventListener("click", () => {
      if (isBuiltin(p.id)) profiles = profiles.map((x) => (x.id === p.id ? builtinProfiles().find((b) => b.id === p.id)! : x));
      else {
        profiles = profiles.filter((x) => x.id !== p.id);
        selected = profiles[0].id;
      }
      save();
      draw();
    });
    const exportBtn = button(t("Save to File…"), t("Share profiles with others: a JSON file"));
    exportBtn.addEventListener("click", () => {
      // Unchanged built-ins are left out.
      const changed = profiles.filter((x) => !isBuiltin(x.id) || JSON.stringify(x) !== JSON.stringify(clean(builtinProfiles().find((b) => b.id === x.id)!)));
      const file: ProfileFile = { beamFormat: PROFILE_FORMAT, kind: PROFILE_KIND, profiles: changed };
      const blob = new Blob([JSON.stringify(file, null, 2)], { type: "application/json" });
      const a = Object.assign(document.createElement("a"), { href: URL.createObjectURL(blob), download: "beam-export-profiles.json" });
      a.click();
      setTimeout(() => URL.revokeObjectURL(a.href), 1000);
    });
    const importBtn = button(t("Load from File…"));
    importBtn.addEventListener("click", async () => {
      const [file] = await pickFiles(".json,application/json");
      if (!file) return;
      try {
        for (const x of readProfileFile(await file.text()).map(clean)) {
          const at = profiles.findIndex((y) => y.id === x.id);
          if (at >= 0) profiles[at] = x;
          else profiles.push(x);
          selected = x.id;
        }
        save();
        draw();
      } catch (e) {
        await showError(t("Load from File…"), e);
      }
    });
    const bar = document.createElement("div");
    bar.className = "profile-bar";
    bar.append(pick, add, copy, del, exportBtn, importBtn);
    root.append(bar);

    // Name and format.
    const name = Object.assign(document.createElement("input"), { name: "profile-name", value: p.name, disabled: isBuiltin(p.id) });
    name.addEventListener("change", () => {
      p.name = name.value.trim() || p.name;
      save();
      draw();
    });
    root.append(field(t("Name"), name));
    const format = document.createElement("select");
    format.name = "format";
    format.add(new Option("CSV", "csv"));
    format.add(new Option(t("Excel workbook (.xlsx)"), "xlsx"));
    format.value = p.format;
    format.addEventListener("change", () => {
      p.format = format.value as ExportProfile["format"];
      save();
      draw();
    });
    root.append(field(t("Format"), format));

    // CSV options (Archi's export options, plus Windows-1252).
    if (p.format === "csv") {
      const box = document.createElement("fieldset");
      box.className = "csv-options";
      box.append(Object.assign(document.createElement("legend"), { textContent: t("CSV options") }));
      const delimiter = document.createElement("select");
      delimiter.name = "delimiter";
      for (const [v, text] of [
        [",", t("Comma (,)")],
        [";", t("Semicolon (;)")],
        ["\t", t("Tab")],
      ])
        delimiter.add(new Option(text, v));
      delimiter.value = p.csv.delimiter;
      const encoding = document.createElement("select");
      encoding.name = "encoding";
      for (const [v, text] of [
        ["UTF-8", "UTF-8"],
        ["UTF-8 BOM", "UTF-8 BOM"],
        ["Windows-1252", t("ANSI (Windows-1252)")],
      ])
        encoding.add(new Option(text, v));
      encoding.value = p.csv.encoding;
      const prefix = Object.assign(document.createElement("input"), { name: "prefix", value: p.csv.prefix, placeholder: t("(none)") });
      const strip = check(t("Strip newlines"), "strip", p.csv.stripNewlines);
      const excel = check(t("Excel compatible"), "excel", p.csv.excelCompatible);
      const apply = () => {
        p.csv = {
          delimiter: delimiter.value,
          encoding: encoding.value as ExportProfile["csv"]["encoding"],
          prefix: prefix.value,
          stripNewlines: strip.querySelector("input")!.checked,
          excelCompatible: excel.querySelector("input")!.checked,
        };
        save();
      };
      for (const c of [delimiter, encoding, prefix, strip, excel]) c.addEventListener("change", apply);
      box.append(field(t("Delimiter"), delimiter), field(t("Encoding"), encoding), field(t("File prefix"), prefix), strip, excel);
      root.append(box);
    }

    // Tables and their columns.
    const tables = document.createElement("div");
    tables.className = "table-choices";
    const info = tableCatalogue();
    const order = [...p.tables.map((c) => c.table), ...info.map((i) => i.name).filter((n) => !p.tables.some((c) => c.table === n))];
    for (const name of order) {
      const i = info.find((x) => x.name === name)!;
      const choice = p.tables.find((c) => c.table === name);
      const box = document.createElement("details");
      box.className = "table-choice";
      box.dataset.table = name;
      const head = document.createElement("summary");
      const on = Object.assign(document.createElement("input"), { type: "checkbox", name: `table-${name}`, checked: !!choice });
      on.addEventListener("click", (ev) => ev.stopPropagation());
      on.addEventListener("change", () => {
        if (on.checked) p.tables.push({ table: name, columns: i.archi ? i.columns.slice(0, i.archi) : [...i.columns], headers: {} });
        else p.tables = p.tables.filter((c) => c.table !== name);
        save();
        draw();
      });
      const count = choice ? t("{n} of {total} columns", { n: choice.columns.length, total: i.columns.length }) : t("not exported");
      head.append(
        on,
        ` ${tableLabel(name)} `,
        Object.assign(document.createElement("code"), { textContent: `${name}` }),
        Object.assign(document.createElement("span"), { className: "muted", textContent: ` · ${count}` }),
      );
      if (choice) {
        const tidx = p.tables.indexOf(choice);
        const move = (d: number) => {
          const j = tidx + d;
          if (j < 0 || j >= p.tables.length) return;
          [p.tables[tidx], p.tables[j]] = [p.tables[j], p.tables[tidx]];
          save();
          draw();
        };
        const up = button("↑", t("Move table up"));
        const down = button("↓", t("Move table down"));
        up.addEventListener("click", (ev) => (ev.preventDefault(), move(-1)));
        down.addEventListener("click", (ev) => (ev.preventDefault(), move(1)));
        up.disabled = tidx === 0;
        down.disabled = tidx === p.tables.length - 1;
        head.append(up, down);
      }
      box.append(head);
      if (choice) box.append(columnEditor(i, choice, () => (save(), draw()), save));
      box.open = openTables.has(name);
      box.addEventListener("toggle", () => (box.open ? openTables.add(name) : openTables.delete(name)));
      tables.append(box);
    }
    root.append(Object.assign(document.createElement("h4"), { textContent: t("Tables") }), tables);
  };
  const openTables = new Set<string>();
  draw();
}

/** Columns of one table: on/off, order, header text. Archi's columns are marked. */
function columnEditor(info: TableInfo, choice: TableChoice, changed: () => void, saved: () => void): HTMLElement {
  const list = document.createElement("div");
  list.className = "columns";
  const order = [...choice.columns, ...info.columns.filter((c) => !choice.columns.includes(c))];
  for (const col of order) {
    const row = document.createElement("div");
    row.className = "column";
    row.dataset.column = col;
    const on = Object.assign(document.createElement("input"), { type: "checkbox", checked: choice.columns.includes(col), title: t("Export this column") });
    on.addEventListener("change", () => {
      if (on.checked) choice.columns.push(col);
      else choice.columns = choice.columns.filter((c) => c !== col);
      changed();
    });
    const label = Object.assign(document.createElement("span"), { className: "col-name", textContent: col });
    if (info.columns.indexOf(col) < info.archi) label.append(Object.assign(document.createElement("small"), { textContent: " Archi" }));
    const header = Object.assign(document.createElement("input"), { value: choice.headers[col] ?? "", placeholder: col, title: t("Header text") });
    header.addEventListener("change", () => {
      if (header.value.trim() && header.value !== col) choice.headers[col] = header.value;
      else delete choice.headers[col];
      saved();
    });
    const i = choice.columns.indexOf(col);
    const move = (d: number) => {
      const j = i + d;
      [choice.columns[i], choice.columns[j]] = [choice.columns[j], choice.columns[i]];
      changed();
    };
    const up = button("↑", t("Move column up"));
    const down = button("↓", t("Move column down"));
    up.disabled = i <= 0;
    down.disabled = i < 0 || i === choice.columns.length - 1;
    up.addEventListener("click", () => move(-1));
    down.addEventListener("click", () => move(1));
    header.disabled = i < 0;
    row.append(on, label, header, up, down);
    list.append(row);
  }
  if (info.archi) list.append(para(t("Archi can import the CSV again only with Archi's columns in Archi's order and header texts."), "note"));
  return list;
}
