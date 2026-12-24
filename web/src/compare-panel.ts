// Compare tab (story 59): the open model against a file or an earlier state of itself. The changes as a
// tree by folder and view, a filter, the fields of the selected object with the value before and
// after (change-list.ts), and the views side by side (compare-views.ts, a tab of the editor area). The
// core compares (crates/archimate-core/src/compare.rs); what needs no page is in compare-rows.ts.
//
// The other model is a WASM model of its own: it is freed when the comparison is closed or replaced
// and when another model is opened. The open model is only read. A result is never made again by
// itself: after a change to the model it is marked as out of date.

import { ChangeList, viewOf } from "./change-list";
import { button, CHANGE, count, describe, fieldName, h, isOpenExchange, OBJECT, OBJECTS, painted, readBytes, typeName } from "./change-texts";
import { CHANGES, SIGNS, tableRows, type CompareTexts, type Row } from "./compare-rows";
import { CompareViews, type ViewSide } from "./compare-views";
import type { Comparison } from "./generated/Comparison";
import type { ObjectChange } from "./generated/ObjectChange";
import { t } from "./i18n";
import { ArchiModel } from "./pkg/archimate";
import { imageUrls } from "./session";

export interface CompareHost {
  /** Run `f` on the open model, which it does not change; throws without one. */
  read<T>(f: (model: ArchiModel) => T): T;
  model(): ArchiModel | null;
  fileName(): string;
  /** The open model follows one on a server. */
  shared(): boolean;
  imageUrl: (path: string) => string | undefined;
  /** Inspect an object and select it on the open view and in the tree; false: it is not in the open model. */
  open(change: ObjectChange): boolean;
  openView(id: string): boolean;
  viewpointName(id: string): string;
  pickFile(accept: string): Promise<File | undefined>;
  /** Show the Compare tab, and the editor tab with the views. */
  showTab(): void;
  showViews(): void;
  closeViews(): void;
  viewsShown(): boolean;
  csv(headers: string[], rows: string[][]): Uint8Array;
  download(suffix: string, content: Uint8Array, type: string): void;
}

/** What the open model is compared with. */
type Source = { file: File } | { version: number } | { release: string; bytes: Uint8Array };

interface Other {
  model: ArchiModel;
  label: string;
  /** Made when a view of it is drawn first. */
  images: Map<string, string> | null;
}

const seed = () => crypto.getRandomValues(new BigUint64Array(1))[0];

/** A `.archimate` file (XML or ZIP) or an Open Exchange file as a model. */
async function readModel(file: File): Promise<ArchiModel> {
  const bytes = await readBytes(file);
  return isOpenExchange(bytes) ? ArchiModel.fromOef(new TextDecoder().decode(bytes), seed()) : ArchiModel.fromBytes(bytes, seed());
}

export interface ComparePanel {
  /** Ask for a file and compare the open model with it. */
  compareWithFile(): Promise<void>;
  /** Compare the open model with its state after version `n`. */
  compareWithVersion(n: number): Promise<void>;
  /** Compare the open model with a release of it, given as its `.archimate` file (story 56). */
  compareWithRelease(title: string, bytes: Uint8Array): Promise<void>;
  /** The model changed: the result may be out of date. */
  modelChanged(): void;
  /** Another model was opened: nothing of the old comparison is left. */
  reset(): void;
  /** The tab was shown: rows were not drawn while it was hidden. */
  shown(): void;
  views: CompareViews;
}

export function initComparePanel(root: HTMLElement, viewsRoot: HTMLElement, host: CompareHost): ComparePanel {
  let other: Other | null = null;
  /** The other model is the state before, the open one is now; false after a swap. */
  let otherFirst = true;
  let result: Comparison | null = null;
  /** List the changes also of two different models. */
  let anyway = false;
  let outdated = false;
  let running = false;
  /** Counts the models opened, so that a file read for one is not compared with the next. */
  let opened = 0;
  let ms = 0;
  /** Whether the open model has the object picked last; `null`: not asked. */
  let there: boolean | null = null;

  // ── the page ──

  const fileBtn = button(t("Compare with File…"), "compare-file", () => void compareWithFile(), t("Another .archimate file or an Open Exchange file"));
  const openedBtn = button(
    t("Since Opened"),
    "compare-opened",
    () => void since("opened"),
    t("What changed since the model was opened, or since the oldest state the history still has"),
  );
  const savedBtn = button(t("Since Last Save"), "compare-saved", () => void since("saved"), t("What changed since the model was last saved as a file"));
  const status = h("span", { className: "q-status" });
  status.setAttribute("role", "status");
  const exportBtn = button(t("Export CSV…"), "export", exportCsv, t("The changes shown as a table, one row per field"));
  const closeBtn = button(t("Close Comparison"), "close", () => close());
  const error = h("div", { className: "q-error", hidden: true });
  error.setAttribute("role", "alert");
  const sides = h("div", { className: "cmp-sides" });
  const notes = h("div", { className: "q-notes" });
  const summary = h("div", { className: "cmp-summary" });
  const intro = h(
    "p",
    { className: "cmp-intro" },
    t(
      "Compare the open model with a file or with an earlier state of itself. Nothing in the model changes. The History tab compares with the state after any change.",
    ),
  );

  const views = new CompareViews(viewsRoot, {
    result: () => result,
    side: viewSide,
    label: (before) => (before === otherFirst ? (other?.label ?? "") : `${host.fileName()} ${t("(open model)")}`),
    outdated: () => outdated,
    describe,
    pick: (key) => list.select(key, true),
  });
  const list = new ChangeList({
    prefix: "cmp",
    after: t("Now"),
    viewpointName: (id) => host.viewpointName(id),
    picked,
    activate: sideBySide,
    extras,
  });
  root.replaceChildren(
    h("div", { className: "cmp-head" }, fileBtn, openedBtn, savedBtn, status, h("span", { className: "q-actions" }, exportBtn, closeBtn)),
    error,
    h("div", { className: "cmp-info" }, sides, summary),
    notes,
    list.bar,
    list.body,
    intro,
  );

  // The keys belong to the list and the fields here: Delete must not reach the figures selected on the view.
  root.addEventListener("keydown", (ev) => {
    const mod = ev.ctrlKey || ev.metaKey;
    if ((!mod && !/^F\d/.test(ev.key) && ev.key !== " ") || (mod && ev.key.toLowerCase() === "c" && !getSelection()?.isCollapsed)) ev.stopPropagation();
  });

  /** One of the two models as the views need it. */
  function viewSide(before: boolean): ViewSide | null {
    if (before !== otherFirst) {
      const model = host.model();
      return model && { model, imageUrl: host.imageUrl };
    }
    if (!other) return null;
    const o = other;
    return { model: o.model, imageUrl: (path) => (o.images ??= imageUrls(o.model)).get(path) };
  }

  // ── comparing ──

  /** Give the other model's memory back. */
  function drop(o: Other | null) {
    if (!o) return;
    for (const url of o.images?.values() ?? []) URL.revokeObjectURL(url);
    try {
      o.model.free();
    } catch {
      // After a failure inside the core nothing can be given back.
    }
  }

  function showError(text: string) {
    error.hidden = !text;
    error.textContent = text;
  }

  async function compareWithFile() {
    if (!host.model()) return;
    const file = await host.pickFile(".archimate,.xml");
    if (file) await start({ file });
  }

  function since(what: "opened" | "saved") {
    const model = host.model();
    if (!model) {
      status.textContent = t("Open a model first");
      return;
    }
    const version = what === "opened" ? model.firstVersion() : model.savedVersion();
    if (version === undefined) return showError(t("The state last saved is not known any more: the history of this model does not reach back to it."));
    return start({ version });
  }

  /** Get the other model, compare, and only then let the comparison before go. */
  async function start(source: Source) {
    if (running || !host.model()) return;
    host.showTab();
    const model = opened;
    let next: Other | null = null;
    const name = "file" in source ? source.file.name : "release" in source ? source.release : t("version {n}", { n: source.version });
    await busy(async () => {
      try {
        const read =
          "file" in source
            ? await readModel(source.file)
            : "release" in source
              ? ArchiModel.fromBytes(source.bytes, seed())
              : host.read((m) => m.modelAt(source.version));
        if (model !== opened) return read?.free();
        if (!read)
          return showError(
            t("The state after version {n} is not available any more: the history of this model does not reach back to it.", {
              n: (source as { version: number }).version,
            }),
          );
        next = { model: read, label: "version" in source ? versionLabel(source.version) : name, images: null };
        const [before, wasFirst, wasAnyway] = [other, otherFirst, anyway];
        [other, otherFirst, anyway] = [next, true, false];
        try {
          run();
        } catch (e) {
          [other, otherFirst, anyway] = [before, wasFirst, wasAnyway];
          throw e;
        }
        drop(before);
        next = null;
        list.reset();
        draw();
      } catch (e) {
        drop(next);
        const reason =
          e instanceof WebAssembly.RuntimeError || e instanceof RangeError ? t("it is too large or damaged") : e instanceof Error ? e.message : String(e);
        showError(t("“{name}” could not be compared: {reason}", { name, reason }));
      }
    });
  }

  function versionLabel(n: number): string {
    const model = host.model();
    if (n === 0 && !host.shared()) return t("the model as it was opened");
    if (model && n === model.savedVersion() && !host.shared()) return t("the model as last saved (version {n})", { n });
    if (model && n === model.firstVersion()) return t("the oldest state kept (version {n})", { n });
    return t("the model after version {n}", { n });
  }

  /** Compare the two models as they are now. */
  function run() {
    const at = performance.now();
    const o = other!.model;
    const text = host.read((now) => (otherFirst ? ArchiModel.compare(o, now, anyway) : ArchiModel.compare(now, o, anyway)));
    result = JSON.parse(text) as Comparison;
    ms = performance.now() - at;
    outdated = false;
  }

  /** The same two models again, with what `change` sets; the selection stays. */
  async function again(change: () => void = () => {}) {
    if (running || !other) return;
    const model = opened;
    await busy(() => {
      if (model !== opened) return;
      const was = [otherFirst, anyway];
      try {
        change();
        run();
        draw();
      } catch (e) {
        [otherFirst, anyway] = was;
        showError(e instanceof Error ? e.message : String(e));
      }
    });
  }

  async function busy(work: () => Promise<void> | void) {
    running = true;
    showError("");
    root.setAttribute("aria-busy", "true");
    status.classList.add("busy");
    status.textContent = t("Comparing…");
    try {
      await painted();
      await work();
    } finally {
      running = false;
      root.removeAttribute("aria-busy");
      status.classList.remove("busy");
      drawHead();
    }
  }

  function close() {
    drop(other);
    other = null;
    result = null;
    outdated = false;
    list.reset();
    showError("");
    host.closeViews();
    draw();
  }

  // ── drawing ──

  function draw() {
    drawHead();
    drawNotes();
    drawSummary();
    list.show(result);
    views.refresh();
  }

  function drawHead() {
    const on = !!result;
    savedBtn.hidden = host.shared();
    for (const b of [fileBtn, openedBtn, savedBtn]) b.disabled = running || !host.model();
    exportBtn.hidden = !result?.changes.length;
    closeBtn.hidden = intro.hidden = !on;
    intro.hidden = on;
    sides.hidden = !on;
    if (!result) {
      status.textContent = "";
      return;
    }
    const n = result.changes.length;
    const time = ms < 1000 ? `${Math.max(1, Math.round(ms))} ms` : `${(ms / 1000).toFixed(1)} s`;
    status.textContent = n === 1 ? t("1 difference, {time}", { time }) : n ? t("{n} differences, {time}", { n: count(n), time }) : "";
    const side = (before: boolean) => {
      const open = before !== otherFirst;
      const text = open ? host.fileName() : other!.label;
      return h(
        "span",
        { className: "cmp-side" },
        h("strong", {}, before ? t("Before:") : t("Now:")),
        ` ${text}`,
        ...(open ? [h("span", { className: "muted" }, ` ${t("(open model)")}`)] : []),
      );
    };
    const swap = button(`⇄ ${t("Swap")}`, "swap", () => void again(() => (otherFirst = !otherFirst)), t("Take the other one as the state before"));
    swap.disabled = running;
    sides.replaceChildren(side(true), h("span", { className: "muted" }, "→"), side(false), swap);
  }

  function drawNotes() {
    notes.replaceChildren();
    if (!result) return;
    if (outdated) {
      const b = button(t("Compare Again"), "again", () => void again());
      notes.append(h("div", { className: "q-note outdated" }, t("The model has changed since; this comparison may be out of date.") + " ", b));
    }
    const size = (m: Comparison["before"]) => m.elements + m.relationships + m.views;
    if (!result.related) {
      const text = t("These are two different models: {n} of their elements, relationships and views are in both ({before} before, {after} now).", {
        n: count(result.shared),
        before: count(size(result.before)),
        after: count(size(result.after)),
      });
      const note = h("div", { className: "q-note unrelated" }, text + " ");
      if (!anyway) note.append(button(t("List Everything Anyway"), "anyway", () => void again(() => (anyway = true))));
      notes.append(note);
    } else if (!result.changes.length) notes.append(h("div", { className: "cmp-equal" }, `✓ ${t("No differences.")}`));
  }

  /** Per sort of object what came, went and changed, with signs; in words for screen readers. */
  function drawSummary() {
    summary.replaceChildren();
    summary.hidden = !result?.counts.length;
    for (const n of result?.counts ?? []) {
      const parts = CHANGES.filter((c) => n[c]).map((c) => {
        const e = h("span", { className: `cmp-count ${c}`, title: CHANGE[c] }, `${SIGNS[c]}${count(n[c])}`);
        e.setAttribute("aria-label", `${CHANGE[c]}: ${n[c]}`);
        e.setAttribute("role", "img");
        return e;
      });
      const item = h("span", { className: "cmp-kind" }, OBJECTS[n.object], ...parts);
      item.dataset.object = n.object;
      if (n.looksOnly) item.append(h("span", { className: "muted" }, t("({n} layout only)", { n: count(n.looksOnly) })));
      summary.append(item);
    }
  }

  // ── the selected change ──

  /** `follow`: the user picked it, so it is selected in the open model, and its view is shown side by side. */
  function picked(row: Row | null, follow: boolean) {
    there = follow && row?.change ? host.open(row.change) : null;
    const at = row && viewOf(row);
    if (at && host.viewsShown()) views.show(at.view, at.focus);
  }

  function sideBySide(row: Row) {
    const at = viewOf(row);
    if (!at) return;
    host.showViews();
    views.show(at.view, at.focus);
  }

  function extras(row: Row) {
    const actions: HTMLElement[] = [];
    const view = viewOf(row)?.view;
    if (view) {
      actions.push(button(t("Views Side by Side"), "side-by-side", () => sideBySide(row), t("The view before and now, with the differences marked")));
      const v = result?.views.find((x) => x.id === view);
      // The open model is one of the two sides.
      if (v && (otherFirst ? v.inAfter : v.inBefore))
        actions.push(button(t("Open View"), "open-view", () => void host.openView(view), t("In the open model, to edit it")));
    }
    return { actions, lines: there === false ? [h("p", { className: "muted cmp-gone" }, t("Not in the open model."))] : [] };
  }

  // ── export ──

  function exportCsv() {
    if (!result) return;
    const texts: CompareTexts = { object: (k) => OBJECT[k], change: (k) => CHANGE[k], type: typeName, field: fieldName, value: list.valueText };
    const headers = [t("Change"), t("Object"), t("Type"), t("Name"), t("Id"), t("Folder"), t("View"), t("Field"), t("Before"), t("Now")];
    host.download("comparison.csv", host.csv(headers, tableRows(result, list.shown, texts)), "text/csv;charset=utf-8");
  }

  draw();

  return {
    compareWithFile,
    compareWithVersion: (version) => start({ version }),
    compareWithRelease: (title, bytes) => start({ release: t("release {name}", { name: title }), bytes }),
    modelChanged() {
      if (!result) return;
      if (!outdated) {
        outdated = true;
        drawNotes();
        views.refresh();
      }
    },
    reset() {
      opened++;
      close();
    },
    shown() {
      drawHead();
      list.fill();
    },
    views,
  };
}
