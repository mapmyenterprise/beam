import init, { ArchiModel } from "./pkg/archimate";
import sampleXml from "../../tests/fixtures/basic.archimate?raw";
import { renderSvg, type RenderConnection, type RenderNode, type RenderView } from "./render";
import { renderAnalysis } from "./analysis";
import { renderHistory } from "./history";
import { actionLabel, lang, LANGUAGES, setLanguage, t, translateStatic } from "./i18n";
import { initComparePanel, type ComparePanel } from "./compare-panel";
import { initQueryPanel, type QueryPanel } from "./query-panel";
import { sqlName } from "./query-text";
import { renderValidator, resetValidator, type ValidationIssue } from "./validator";
import { renderInspector, setViewpoints, type Appearance, type Inspection, type Ref, type Viewpoint } from "./inspector";
import { defaultSizeCommands, legendIds } from "./inspector-legend";
import { chooseImage } from "./image-chooser";
import { imageDataUrl as dataUrlOf } from "./image-type";
import { sameKind, sameTypeConcepts } from "./inspector-relations";
import { defaultFill, figureFor } from "./notation";
import { RULE_TEXT } from "./rule-texts";
import { initImportReviews } from "./import-review";
import { initMergeReviews } from "./merge-review";
import { canSaveInPlace, pickToOpen, readFile, type KeptFile } from "./model-file";
import { initSave } from "./save-model";
import { Releases } from "./releases";
import { idbReleaseStore } from "./releases-browser";
import { initReleasesPanel, type ReleasesPanel } from "./releases-panel";
import { dialog, para, pickFiles, registerExchange, type FileCommand } from "./exchange";
import type { RepairedId } from "./generated/RepairedId";
import { tellRepairs } from "./repaired-ids";
import { exportView, thumbnailPng, type ImageFormat } from "./export-image";
import { initScriptConsole } from "./jarchi/console";
import { hintFor, renderHint } from "./hints/hints";
import { changeTypeEntry, type ChangeTypeHost } from "./change-type";
import { afterPress } from "./inline-edit";
import { canEditOnCanvas, clickToEdit, editInTree, editOnCanvas, initNameEdit, onText } from "./name-edit";
import { addSettingsSection, openSettings } from "./settings";
import { exportTablesDialog, lastCsvOptions, renderProfileEditor, tableCatalogue, type ScopeChoice, type TableExportHost } from "./table-export";
import {
  initVisualiser,
  renderVisualiserSettings,
  renderVisualiser,
  resetVisualiser,
  visualiseConcept,
  visualiserFollow,
  visualiserKey,
  visualiserView,
  visualiseSet,
} from "./visualiser";
import { closeMenu, inMenu, menuOpen, showMenu, showMenuBelow, type MenuEntry } from "./menu";
import * as tabs from "./editor-tabs";
import { VIEW_MIME } from "./editor-tabs";
import { buildPalette, elementIcon, filterPalette, fitIcons, label, markPalette, PALETTE_MIME } from "./palette";
import { lineStyle } from "./line-path";
import { connectionEntries, newElementEntries } from "./magic-connector";
import { formatHint, primed, setPrimed } from "./format-painter";
import type { FormatSource } from "./generated/FormatSource";
import type { MagicGroup } from "./generated/MagicGroup";
import type { MagicRelation } from "./generated/MagicRelation";
import type { Violation } from "./generated/Violation";
import type { Command, Created, Outcome } from "./commands";
import type { Clip } from "./generated/Clip";
import type { Property } from "./generated/Property";
import { ModelSession, type Change, type Refusal } from "./session";
import type { HistoryEntry } from "./history";
import { Autosave, unsaved, type AutosaveError, type CopyMeta } from "./autosave";
import { idbStore, webLocks } from "./autosave-browser";
import { initCollab } from "./collab";
import { TreeSelection } from "./tree-select";
import { ModelTree } from "./model-tree";
import { SearchResults, type Hit } from "./search-results";
import { copyAsImage, copyAsImageEntry, fullScreenEntries, initViewActions, sameTypeEntry, screenEntries, viewActionKey } from "./view-actions";
import { confirmTreeDelete } from "./tree-delete";
import { Collation } from "./tree-model";
import type { TreeRow } from "./generated/TreeRow";
import { openFindReplace } from "./find-replace";
import { openSpecializationsManager, specializationRow } from "./specializations";
import type { FindMatch } from "./generated/FindMatch";
import type { SpecializationInfo } from "./generated/SpecializationInfo";
import { cutPasteEntries, draggedFor, dragStart, folderDropTarget, initTreeActions, isDragging, markCut, treeKey } from "./tree-actions";
import { dropTreeItems, wantsConnections, type TreeDropHost } from "./tree-drop";
import { chooseRelationship } from "./reuse-relationship";

interface Summary {
  id: string;
  name: string;
  version: string | null;
  elements: number;
  relationships: number;
  views: number;
}

interface Issue {
  relationship_id: string;
  relationship_kind: string;
  source_name: string;
  target_name: string;
  reason: Violation["reason"];
}

interface History {
  undo: string | null;
  redo: string | null;
  dirty: boolean;
}

/**
 * The active canvas tool. `sticky`: a creation tool that stays active after it created something
 * (Shift+click or double-click on its button, Archi's `PROPERTY_UNLOAD_WHEN_FINISHED = false`);
 * otherwise the Select tool comes back, as in Archi (story 82).
 */
type Tool =
  | { mode: "select" }
  | { mode: "create"; kind: string; sticky?: boolean }
  | { mode: "connect"; source: string | null; sticky?: boolean }
  /** Archi's Format Painter (story 90b): stays active, like Archi's. */
  | { mode: "format" };

interface NestOption {
  element: string;
  kinds: string[];
}

/**
 * A pointer drag on the canvas. `x0`/`y0` = start (model units), `dx`/`dy` = the delta applied
 * (snapped for move and resize). `started` once the pointer passed GEF's drag threshold (3 px).
 */
type Drag = { x0: number; y0: number; dx: number; dy: number; started?: boolean } &
  /** `primary`: the figure grabbed (GEF snaps it first); `moving`: the dragged objects and everything nested in them (never a drop target). */
  (
    | { type: "move"; ids: string[]; primary: string; moving: Set<string> }
    /** `dir`: the dragged edges (draw2d PositionConstants); `rect`: the bounds change so far (snapped). */
    | { type: "resize"; id: string; dir: number; rect?: RectDelta }
    /** One end of `conn` dragged to another object (reconnect). */
    | { type: "end"; conn: string; source: boolean }
    /** Bendpoint `index` of `conn` moved, or (`insert`) a new one dragged out of segment `index`. */
    | { type: "bend"; conn: string; index: number; insert: boolean }
    /** Marquee on the empty canvas: selects the figures fully inside. */
    | { type: "marquee"; mode: "replace" | "append" | "toggle" }
  );

/** The marquee rectangle (model units) of a marquee drag. */
function marqueeRect(d: { x0: number; y0: number; dx: number; dy: number }) {
  return { x: Math.min(d.x0, d.x0 + d.dx), y: Math.min(d.y0, d.y0 + d.dy), width: Math.abs(d.dx), height: Math.abs(d.dy) };
}

/** GEF BEHAVIOR_NODES_CONTAINED: every figure (nested ones too) lying fully inside; no connections. */
function marqueeSelect(d: Extract<Drag, { type: "marquee" }>) {
  const r = marqueeRect(d);
  const inside = (view?.nodes ?? [])
    .filter((n) => n.x >= r.x && n.y >= r.y && n.x + n.width <= r.x + r.width && n.y + n.height <= r.y + r.height)
    .map((n) => n.id);
  if (d.mode === "replace") return select(inside);
  if (d.mode === "append") return select([...[...selection].filter((id) => !inside.includes(id)), ...inside]);
  select([...[...selection].filter((id) => !inside.includes(id)), ...inside.filter((id) => !selection.has(id))]);
}

const $ = <T extends HTMLElement>(id: string) => document.getElementById(id) as T;
const status = $("status");
const hint = $("hint");
/** A hint that is about what comes next: the user's next action leaves it. */
let lastingHint = "";
const treeEl = $("tree");
const resultsEl = $("results");
const canvas = $("canvas");
const inspectorEl = $("inspector");
const paletteEl = $("palette");
const searchEl = $<HTMLInputElement>("search");
const saveBtn = $<HTMLButtonElement>("save");
const undoBtn = $<HTMLButtonElement>("undo");
const redoBtn = $<HTMLButtonElement>("redo");
const zoomLevelBtn = $<HTMLButtonElement>("zoom-level");
const deleteViewBtn = $<HTMLButtonElement>("delete-view");
const deleteModelBtn = $<HTMLButtonElement>("delete-model");

const randomId = () => Array.from(crypto.getRandomValues(new Uint8Array(16)), (b) => b.toString(16).padStart(2, "0")).join("");

/** The open model and the one funnel for every change to it (backlog 48). */
const session = new ModelSession();
/** The open model kept in the browser as a working copy (backlog 52). */
const autosave = new Autosave(session, {
  store: idbStore(),
  locks: webLocks(),
  restore: (base, baseVersion, log, saved, seed) => ArchiModel.restore(base, baseVersion, log, saved ?? undefined, seed),
  seed: () => randomSeed(),
  newId: randomId,
  now: () => Date.now(),
  tabs: () => (model ? tabs.tabsState() : null),
  failed: (e) => void autosaveFailed(e),
  written: (meta) => autosaveWritten(meta),
  keep: () => !collab.openingShared,
});
/** Shared models from a Beam server and the people on them (backlog 19.3, 19.5). */
const collab = initCollab({
  session,
  canvas,
  tree: treeEl,
  results: resultsEl,
  view: () => view,
  selection: () => [...selection],
  inspected: () => inspected,
  dragging: () => (drag?.type === "move" && drag.started ? { ids: drag.ids, dx: drag.dx, dy: drag.dy } : null),
  zoom: () => zoom,
  openView: (id) => openView(id),
  viewName: (id) => viewNames.get(id) ?? null,
  seed: () => randomSeed(),
  download: (name, content, type) => download(name, content, type),
  explain: (error) => describeRefusal(error),
  updateButtons: () => updateButtons(),
  updateHistory: () => showHistory(),
  saveButton: saveBtn,
});
/** `session.model`, for reading; changes go through `session`. */
let model: ArchiModel | null = null;
let modelId: string | null = null;
let viewId: string | null = null;
let view: RenderView | null = null;
/** The model changed since `view` was read from the core. */
let viewStale = false;
let issues: Issue[] = [];
let invalid = new Set<string>();
let selection = new Set<string>();
/** Object shown in the inspector (concept, view, model, folder or diagram object id). */
let inspected: string | null = null;
let tool: Tool = { mode: "select" };
let drag: Drag | null = null;

const isElementKind = (kind: string) => kind !== "folder" && kind !== "view" && !kind.endsWith("Relationship");

// ───────────────────────── rendering ─────────────────────────

function nodeById(id: string | null): RenderNode | undefined {
  return id === null ? undefined : view?.nodes.find((n) => n.id === id);
}

/** The canvas's figures by their data (`RenderOptions.figures`). */
const figures = new WeakMap<RenderNode, SVGElement>();

/** The live canvas's next drawing (it replaces the last one). */
function svgFor(v: RenderView) {
  return renderSvg(v, {
    figures,
    imageUrl: (path) => session.imageUrl(path),
    invalid,
    selected: selection,
    connectSource: tool.mode === "connect" ? tool.source : null,
    noBendpoints: !!model && model.isManhattan(v.id),
    minWidth: canvas.clientWidth / zoom,
    minHeight: canvas.clientHeight / zoom,
    scale: zoom,
    grid: canvasSettings.gridVisible ? canvasSettings.gridSize : null,
    guides: dragGuides,
    gaps: dragGaps,
  });
}

/** Draw the open view; read from the core only when the model changed or another view is open. */
function draw() {
  if (!model || !viewId) return;
  if (viewStale || view?.id !== viewId) {
    view = model.renderView(viewId) as RenderView;
    viewStale = false;
    markActiveView();
    applyViewpoint(view.viewpoint);
  }
  // Drop selected ids that no longer exist (after undo/delete).
  const ids = new Set([...view.nodes.map((n) => n.id), ...view.connections.map((c) => c.id)]);
  selection = new Set([...selection].filter((id) => ids.has(id)));
  canvas.replaceChildren(svgFor(view));
  updateButtons();
}

/** The rows of the model tree that are in the page (not those of the search results). */
const treeRows = () => treeEl.querySelectorAll<HTMLElement>(".item[data-id]");

function markActiveView(rows: Iterable<HTMLElement> = treeRows()) {
  for (const e of rows) if (e.classList.contains("view")) e.classList.toggle("active", e.dataset.id === viewId);
}

/** The open view's viewpoint; `""` without one. */
let viewpointShown = "";

/**
 * What the open view's viewpoint changes outside the canvas, as in Archi: the palette offers only
 * allowed types, and the model tree greys disallowed concepts (`TreeViewpointFilterProvider`).
 */
function applyViewpoint(viewpoint: string) {
  viewpointShown = viewpoint;
  const allowed = (kind: string) => ["Note", "Group", "Legend"].includes(kind) || ArchiModel.isAllowedInViewpoint(viewpoint, kind);
  filterPalette(paletteEl, allowed);
  if (tool.mode === "create" && !allowed(tool.kind)) setTool({ mode: "select" });
  markGreyed([...treeRows(), ...resultsEl.querySelectorAll<HTMLElement>(".item[data-id]")]);
}

/** Grey the concepts among `rows` that the open view's viewpoint does not allow. */
function markGreyed(rows: HTMLElement[]) {
  const greyed = new Set(model && viewpointShown ? model.greyedAmong(viewpointShown, [...new Set(rows.map((e) => e.dataset.id!))]) : []);
  for (const e of rows) e.classList.toggle("vp-greyed", greyed.has(e.dataset.id!));
}

/** Mark relationships that break Archi's rules. */
function markInvalid() {
  for (const e of $("sidebar").querySelectorAll<HTMLElement>(".item[data-kind]:not(.view)")) e.classList.toggle("invalid", invalid.has(e.dataset.id!));
}

/** Rows that were just put into the page (the tree or the results draw rows as they are scrolled to). */
function rowsDrawn(rows: HTMLElement[]) {
  if (!rows.length) return;
  const items = rows.filter((r) => r.classList.contains("item") && r.dataset.id);
  fitIcons(...items);
  if (viewpointShown) markGreyed(items);
  if (!rows[0].closest("#results")) {
    markActiveView(items);
    markCut(rows.filter((r) => r.dataset.id));
  }
  treeSel.mark(rows.filter((r) => r.dataset.id));
}

function updateButtons() {
  const h = model ? (model.history() as History) : null;
  undoBtn.disabled = !h?.undo;
  redoBtn.disabled = !h?.redo;
  undoBtn.title = h?.undo ? t("Undo {action} (Ctrl+Z)", { action: actionLabel(h.undo) }) : t("Undo (Ctrl+Z)");
  redoBtn.title = h?.redo ? t("Redo {action} (Ctrl+Y)", { action: actionLabel(h.redo) }) : t("Redo (Ctrl+Y)");
  document.title = collab.title() ?? `${h?.dirty ? "• " : ""}${session.fileName} — Beam EA`;
  deleteViewBtn.disabled = selection.size === 0;
  deleteModelBtn.disabled = selectedConcepts().length === 0;
}

/** More invalid relationships than this are counted, not listed. */
const PROBLEMS_LISTED = 500;

function problemList(): HTMLElement[] {
  if (issues.length === 0) return [];
  const d = document.createElement("details");
  d.className = "problems";
  d.open = true;
  const s = document.createElement("summary");
  s.textContent = t("Problems ({n})", { n: issues.length });
  d.appendChild(s);
  for (const i of issues.slice(0, PROBLEMS_LISTED)) {
    const div = document.createElement("div");
    div.className = "problem";
    div.textContent = `${label(i.relationship_kind)}: ${i.source_name} → ${i.target_name}`;
    div.dataset.id = i.relationship_id;
    div.addEventListener("click", () => inspect(i.relationship_id));
    const why = document.createElement("small");
    why.textContent = RULE_TEXT[i.reason];
    div.appendChild(why);
    d.appendChild(div);
  }
  if (issues.length > PROBLEMS_LISTED) {
    const more = document.createElement("div");
    more.className = "problem";
    more.textContent = t("… and {n} more", { n: issues.length - PROBLEMS_LISTED });
    d.appendChild(more);
  }
  return [d];
}

/**
 * One row in the model tree or the search results: icon + label, click inspects, views open.
 * `name` is the stored name, `text` what the row shows (Archi's tree label, story 103).
 */
function itemRow(id: string, name: string, kind: string, text = name || `(${label(kind)})`, unused = false): HTMLDivElement {
  const div = document.createElement("div");
  div.className = kind === "view" ? "item view" : invalid.has(id) ? "item invalid" : "item";
  // A concept no view shows is italic (Archi's HIGHLIGHT_UNUSED_ELEMENTS_IN_MODEL_TREE).
  if (unused) div.classList.add("unused");
  div.dataset.id = id;
  div.dataset.kind = kind;
  div.dataset.name = name;
  div.title = label(kind);
  if (isElementKind(kind)) div.appendChild(elementIcon(kind));
  const span = document.createElement("span");
  span.className = "name";
  span.textContent = text;
  div.appendChild(span);
  div.addEventListener("click", (ev) => {
    if (treeRowClick(ev, id)) return;
    if (kind === "view") openView(id);
    else selectOnView(id);
    inspect(id);
  });
  div.draggable = true;
  div.addEventListener("dragstart", (e) => {
    // The whole selection, onto a folder (story 102) or onto a view (story 98).
    dragStart(e, id);
    if (kind === "view") e.dataTransfer?.setData(VIEW_MIME, id);
  });
  return div;
}

/** The row of a folder in the model tree: click, drag and drop. */
function folderRow(s: HTMLElement, row: TreeRow) {
  const id = row.id;
  if (row.top) s.dataset.top = "1";
  else {
    s.draggable = true;
    s.addEventListener("dragstart", (e) => dragStart(e, id));
  }
  s.addEventListener("click", (ev) => {
    // Alt+click opens or closes the whole branch (as in many tree views; Archi: Expand / Collapse).
    if (ev.altKey) {
      ev.preventDefault();
      tree.setBranchOpen(id, !tree.isOpen(id));
    }
    if (treeRowClick(ev, id)) return;
    inspect(id);
  });
  folderDropTarget(s, id);
}

/** The model's own row, above the folders. */
function modelRow(s: Summary): HTMLElement {
  const root = document.createElement("div");
  root.className = "item model";
  root.dataset.id = s.id;
  root.textContent = s.name || "(unnamed model)";
  root.title = t("Model");
  root.addEventListener("click", (ev) => {
    if (!treeRowClick(ev, s.id)) inspect(s.id);
  });
  return root;
}

/** How the model tree compares labels (Archi: java.text.Collator), in the UI language. */
const collation = new Collation(lang);

/** The model tree; it asks the core only for what it shows (story 54). */
const tree = new ModelTree(treeEl, {
  collation,
  itemRow: (row) => itemRow(row.id, row.name, row.kind, row.label + (row.ends ?? ""), row.unused),
  folderRow,
  drawn: rowsDrawn,
  dragging: isDragging,
});
const results = new SearchResults(resultsEl, { itemRow: (hit) => itemRow(hit.id, hit.name, hit.kind), drawn: rowsDrawn, dragging: isDragging });
/** View names for the tab labels, from the model tree. */
const viewNames = {
  has: (id: string) => tree.data.views.has(id),
  get: (id: string) => tree.data.views.get(id)?.name,
};

// Names are edited in place, on the canvas and in the tree (story 94).
initNameEdit({
  canvas,
  zoom: () => zoom,
  node: nodeById,
  connection: (id) => view?.connections.find((c) => c.id === id),
  text: (id) => {
    const info = model?.inspect(id) as Inspection | undefined;
    return info?.text ?? info?.name ?? "";
  },
  setName: (id, name) => dispatch({ type: "rename", id, name }),
  setNoteText: (id, text) => dispatch({ type: "setNoteText", id, text }),
  treeRow: (id) => treeSel.element(id),
  focusTree: () => treeEl.focus(),
});

/** The model tree's selection (several rows: story 102); the inspected object is always in it. */
const treeSel = new TreeSelection(
  () => (resultsEl.hidden ? tree : results),
  (ids) => tree.existing(ids),
  $("sidebar"),
);

initTreeActions({
  sel: treeSel,
  tree,
  dispatch: dispatchOk,
  show: (id) => {
    const kind = treeSel.info(id)?.kind;
    if (kind && !["model", "view", "folder"].includes(kind)) selectOnView(id);
    inspect(id);
  },
  openViews: (ids) => ids.forEach(openView),
  showProperties: () => showTab("inspector"),
  rename: editInTree,
  delete: () => void deleteFromTree(),
  duplicate: duplicateInTree,
  hint: (text) => (hint.textContent = lastingHint = text),
});

initViewActions({
  view: () => (pane === "visualiser" ? visualiserView() : view),
  selection: () => (pane === "visualiser" ? null : [...selection]),
  select,
  imageData: imageDataUrl,
  hint: (text) => (hint.textContent = text),
});

/** Does the model tree (or the search result list) have the keyboard focus? */
const treeFocused = () => !!document.activeElement?.closest("#tree, #results");

/**
 * A click on a tree row selects it. With Ctrl or Shift it only changes the selection (several
 * rows, Archi's SWT.MULTI tree) and returns true; a plain click goes on to open or show it.
 */
function treeRowClick(ev: MouseEvent, id: string): boolean {
  treeSel.click(id, ev);
  if (!(ev.ctrlKey || ev.metaKey || ev.shiftKey)) return false;
  ev.preventDefault();
  // A Ctrl+click that took the row out shows the last row still selected.
  inspect(treeSel.has(id) ? id : (treeSel.get().at(-1) ?? id));
  return true;
}

function markInspectedInTree() {
  // A selection made elsewhere (the canvas, a link) becomes the tree's selection, as Archi's
  // TreeSelectionSynchroniser does.
  if (inspected && !treeSel.has(inspected)) treeSel.set([inspected]);
  else treeSel.mark();
}

/** Open the folders above a tree row and scroll it into view (Archi: "Select in Model Tree"). */
function revealInTree(id: string) {
  clearSearch();
  if (!tree.info(id)) return;
  tree.openTo([id]);
  tree.reveal(id);
  inspect(id);
}

/** Select objects in the model tree, open the folders above them and show the first in the inspector. */
function selectInTree(ids: string[]) {
  if (!ids.length) return;
  clearSearch();
  tree.openTo(ids);
  treeSel.set(ids, ids[0]);
  if (!tree.info(ids[0])) return;
  tree.reveal(ids[0]);
  inspect(ids[0]);
}

/** Archi's Find/Replace on the model tree (story 90c). */
function findReplace() {
  if (!model) return;
  openFindReplace({
    find: (query) => model!.find(query) as FindMatch[],
    replace: (query, replacement, ids) => dispatch({ type: "replace", query, replacement, ids }) as string[] | undefined,
    select: selectInTree,
    order: (ids) => tree.data.sorted(ids),
    current: () => treeSel.get()[0] ?? null,
  });
}

/** Archi's Specializations Manager (story 14); `defaultType`: the type of a new specialization. */
function manageSpecializations(defaultType?: string) {
  if (!model) return;
  // Only those the dialog showed are deleted when they are missing on OK, not one added meanwhile.
  let known: string[] = [];
  void openSpecializationsManager(
    {
      list: () => {
        const list = model!.specializations() as SpecializationInfo[];
        known = list.map((s) => s.id);
        return list;
      },
      conceptTypes: () => ArchiModel.specializationTypes(),
      imagePaths: () => model!.imagePaths(),
      imageUrl: (path) => session.imageUrl(path),
      apply: (specializations, images) => dispatchOk({ type: "changeSpecializations", specializations, images, known }),
    },
    (model.summary() as Summary).name,
    defaultType,
  );
}

/** The inspector's Choose… (Archi's ImageChooserSection): an image of the model or a file. */
async function chooseFigureImage(ids: string[]) {
  const chosen = await chooseImage(model!.imagePaths(), (path) => session.imageUrl(path));
  if (chosen) dispatch({ type: "setFigureImage", ids, ...chosen });
}

/** What `refresh` has to look at, from a change; without one everything. */
type Affected = Pick<Change, "rows" | "rules" | "keys" | "texts">;

/**
 * Show the model as it is after a change: status, view and inspector always, and of what costs a
 * look at the whole model (tree, problems, property keys) only what the change can affect.
 */
function refresh(change: Affected = { rows: null, rules: true, keys: true, texts: true }) {
  if (!model) return;
  const s = model.summary() as Summary;
  // The names in the list of problems can change with anything.
  const check = change.rules || issues.length > 0;
  if (check) {
    issues = model.validate() as Issue[];
    invalid = new Set(issues.map((i) => i.relationship_id));
  }
  status.textContent =
    t("{name} — {elements} elements, {relationships} relationships, {views} views", {
      name: s.name,
      elements: s.elements,
      relationships: s.relationships,
      views: s.views,
    }) + (issues.length === 1 ? " — ⚠ " + t("1 invalid relationship") : issues.length ? " — ⚠ " + t("{n} invalid relationships", { n: issues.length }) : "");
  tree.setHead([modelRow(s), ...problemList()]);
  const first = modelId === null;
  modelId = s.id;
  if (first) tree.open(model, s.id);
  else tree.update(model, s.id, change.rows, change.texts);
  if (check) markInvalid();
  viewStale = true;
  // Tabs of deleted views close (Archi closes the editor of a deleted diagram).
  tabs.closeMissingViews((id) => viewNames.has(id));
  tabs.renderStrips();
  showTabs();
  renderVisualiser();
  if (change.keys) updatePropertyKeys();
  treeSel.prune();
  if (searchShown()) runSearch();
  showInspector();
  updateButtons();
}

// ───────────────────────── inspector ─────────────────────────

function inspect(id: string | null) {
  inspected = id;
  showInspector();
}

function showInspector() {
  if (!model) return;
  let info: Inspection | null = null;
  for (const id of [inspected, viewId, modelId]) {
    if (!id) continue;
    try {
      info = model.inspect(id) as Inspection;
      inspected = id;
      break;
    } catch {
      // Gone (deleted or undone): fall back to the view, then the model.
    }
  }
  if (info?.category === "folder" && model) info.label_expression = model.labelExpression(info.id) ?? null;
  const look = info ? appearanceOf(info.id) : null;
  renderInspector(
    inspectorEl,
    info,
    propertyKeys,
    {
      appearance: (key, value) => look && dispatch({ type: "setAppearance", ids: look.ids, key, value }),
      border: (value) => look && dispatch({ type: "setAttributes", ids: sameKind(look, view), key: "borderType", value }),
      legend: (options) => look && dispatch({ type: "setLegendOptions", ids: legendIds(look.ids, view), options }),
      image: (key, value) => look && dispatch({ type: "setAppearance", ids: sameKind(look, view), key, value }),
      chooseImage: () => look && void chooseFigureImage(sameKind(look, view)),
      clearImage: () => look && dispatch({ type: "setFigureImage", ids: sameKind(look, view), path: null, image: null }),
      resetAspectRatio: () => look && dispatch({ type: "resetAspectRatio", ids: look.ids }),
      clearBendpoints: () => look && dispatch({ type: "clearBendpoints", connection: look.ids[0] }),
      labelExpression: (value) =>
        info!.category === "folder"
          ? dispatch({ type: "setFeature", ids: [info!.id], name: "labelExpression", value })
          : look && dispatch({ type: "setFeature", ids: look.ids, name: "labelExpression", value }),
      nameVisible: (visible) => look && dispatch({ type: "setFeature", ids: look.ids, name: "nameVisible", value: visible ? "" : "false" }),
      // A text equal to the current value is no change (Archi's EObjectFeatureCommand.canExecute):
      // a field drawn before a refresh can still hold an older value and commit it on blur.
      rename: (name) => changed(info!.id, "name", name) && dispatch({ type: "rename", id: info!.id, name }),
      documentation: (text) => changed(info!.id, "documentation", text) && dispatch({ type: "setDocumentation", id: info!.id, text }),
      purpose: (text) => changed(info!.id, "purpose", text) && dispatch({ type: "setPurpose", text }),
      noteText: (text) => changed(info!.id, "text", text) && dispatch({ type: "setNoteText", id: info!.id, text }),
      addProperty: (index) => dispatch({ type: "addProperty", id: info!.id, index, key: "", value: "" }),
      // The property edits name the entry the inspector showed: if it changed meanwhile, they are refused.
      removeProperty: (i) => dispatch({ type: "removeProperties", id: info!.id, indices: [i], expected: [info!.properties[i]] }),
      setKey: (i, key) => {
        dispatch({ type: "setPropertyKey", id: info!.id, index: i, key, expected: info!.properties[i] });
        followProperty(info!, i, { ...info!.properties[i], key });
      },
      setValue: (i, value) => {
        dispatch({ type: "setPropertyValue", id: info!.id, index: i, value, expected: info!.properties[i] });
        followProperty(info!, i, { ...info!.properties[i], value });
      },
      moveProperty: (from, to) => dispatch({ type: "moveProperty", id: info!.id, from, to, expected: info!.properties[from] }),
      viewpoint: (id) => dispatch({ type: "setViewpoint", view: info!.id, viewpoint: id }),
      attribute: (key, value) => dispatch({ type: "setAttributes", ids: sameTypeConcepts(info!, view, selection), key, value }),
      specialization: ({ id, kind }) =>
        specializationRow(
          kind,
          model!.specializationOf(id) ?? null,
          model!.specializations() as SpecializationInfo[],
          (specialization) => dispatch({ type: "setSpecialization", ids: sameTypeConcepts(info!, view, selection), specialization }),
          () => manageSpecializations(kind),
        ),
      open: (ref: Ref) => {
        if (ref.kind === "view") openView(ref.id);
        else selectOnView(ref.id);
        inspect(ref.id);
      },
    },
    look,
  );
  markInspectedInTree();
  renderHint($("hints"), hintFor(hintKind(info)));
  showAnalysis();
  showHistory();
  visualiserFollow(info?.id ?? null, info?.category === "element" || info?.category === "relationship");
}

// ───────────────────────── canvas panes: view, visualiser ─────────────────────────

// Several views and the visualiser as tabs, optionally in two panes (editor-tabs.ts). The live,
// editable canvas is one element that moves into the active pane; a view tab shown in the other
// pane is a static picture of the view that becomes the live canvas on the first click.

/** What has the focus in the canvas area. */
let pane: tabs.Tab["kind"] | "none" = "none";
/** The tab the live canvas shows. */
let liveKey: number | null = null;
/** The first model opens with the visualiser tab; later models keep the user's choice. */
let tabsStarted = false;
const visualiserEl = $("visualiser");
const compareViewsEl = $("compare-views");
const editorHolder = $("editor-holder");

const tabsHost: tabs.TabsHost = {
  label: (tab) => (tab.kind === "visualiser" ? t("Visualiser") : tab.kind === "compare" ? t("Compared Views") : viewNames.get(tab.id) || t("(unnamed view)")),
  tooltip: (tab) =>
    tab.kind === "visualiser"
      ? t("The model as a graph around the selection, with any depth and filters")
      : tab.kind === "compare"
        ? t("The views that differ, before and now side by side")
        : t("View: {name}", { name: viewNames.get(tab.id) || t("(unnamed view)") }),
  leave: (tab) => {
    if (tab.kind !== "view" || tab.key !== liveKey) return;
    tab.zoom = zoom;
    tab.left = canvas.scrollLeft;
    tab.top = canvas.scrollTop;
    tab.selection = [...selection];
  },
  show: showTabs,
  entries: (tab) =>
    tab.kind === "view"
      ? [
          { label: t("Select in Model Tree"), action: () => revealInTree(tab.id) },
          { label: t("Export View as Image…"), action: () => void exportViewDialog() },
        ]
      : [],
  viewDragged: (ev) => ev.dataTransfer?.getData(VIEW_MIME) || null,
};

/** Fill the panes: the live canvas, pictures of views in the other pane, the visualiser. */
function showTabs() {
  let live: tabs.ViewTab | null = null;
  let moved = false;
  let visBody: HTMLElement | null = null;
  let compareBody: HTMLElement | null = null;
  for (const s of tabs.shown()) {
    if (!s.tab) {
      const p = document.createElement("p");
      p.className = "hint";
      p.textContent = model ? t("Open a view from the model tree. The ▾ menu opens the Visualiser.") : t("Open an Archi model to start.");
      s.body.replaceChildren(p);
    } else if (s.tab.kind === "visualiser") visBody = s.body;
    else if (s.tab.kind === "compare") compareBody = s.body;
    else if (s.active) {
      live = s.tab;
      if (canvas.parentElement !== s.body) {
        s.body.replaceChildren(canvas);
        moved = true;
      }
    } else drawMirror(s.tab, s.body);
  }
  if (visBody) {
    const shownBefore = !visualiserEl.hidden && visualiserEl.parentElement === visBody;
    if (visualiserEl.parentElement !== visBody) visBody.replaceChildren(visualiserEl);
    visualiserEl.hidden = false;
    // Only when it appears: redrawing on every click in its pane would break its double-click.
    if (!shownBefore) renderVisualiser();
  } else {
    visualiserEl.hidden = true;
    if (visualiserEl.parentElement !== editorHolder) editorHolder.append(visualiserEl);
  }
  if (compareBody) {
    const shownBefore = !compareViewsEl.hidden && compareViewsEl.parentElement === compareBody;
    if (compareViewsEl.parentElement !== compareBody) compareBody.replaceChildren(compareViewsEl);
    compareViewsEl.hidden = false;
    if (!shownBefore) comparePanel?.views.refresh();
  } else {
    compareViewsEl.hidden = true;
    if (compareViewsEl.parentElement !== editorHolder) editorHolder.append(compareViewsEl);
  }
  pane = tabs.activeTab()?.kind ?? "none";
  if (live) {
    if (live.key !== liveKey) {
      liveKey = live.key;
      viewId = live.id;
      zoom = live.zoom;
      selection = new Set(live.selection);
      zoomLevelBtn.textContent = `${Math.round(zoom * 100)}%`;
      if (tool.mode === "connect") tool = { mode: "connect", source: null, sticky: tool.sticky };
      moved = true;
      draw();
      // The properties follow the active editor, as Archi's Properties view does.
      inspectSelection();
    } else draw();
    if (moved) {
      canvas.scrollLeft = live.left;
      canvas.scrollTop = live.top;
    }
  } else {
    if (canvas.parentElement !== editorHolder) editorHolder.append(canvas);
    if (liveKey !== null || viewId !== null) {
      liveKey = null;
      viewId = null;
      view = null;
      selection.clear();
      canvas.replaceChildren();
      applyViewpoint("");
      if (tool.mode !== "select") setTool({ mode: "select" });
      markActiveView();
    }
  }
  // The view toolbar keeps its place (the tabs below must not jump) but only works on a view.
  const toolbar = $("view-toolbar");
  toolbar.inert = !live;
  toolbar.classList.toggle("inactive", !live);
  updateButtons();
}

/** A view tab in the pane without focus: the view as a picture, scrolled as the tab was left. */
function drawMirror(tab: tabs.ViewTab, body: HTMLElement) {
  const box = document.createElement("div");
  box.className = "canvas-mirror";
  box.dataset.id = tab.id;
  box.title = t("Click to edit this view");
  body.replaceChildren(box);
  if (!model) return;
  let v: RenderView;
  try {
    v = model.renderView(tab.id) as RenderView;
  } catch {
    return;
  }
  box.append(
    renderSvg(v, {
      imageUrl: (path) => session.imageUrl(path),
      invalid,
      selected: new Set(tab.selection),
      minWidth: box.clientWidth / tab.zoom,
      minHeight: box.clientHeight / tab.zoom,
      scale: tab.zoom,
      grid: canvasSettings.gridVisible ? canvasSettings.gridSize : null,
    }),
  );
  box.scrollLeft = tab.left;
  box.scrollTop = tab.top;
  box.addEventListener("scroll", () => {
    tab.left = box.scrollLeft;
    tab.top = box.scrollTop;
  });
}

/** Context menu "Show in Visualiser". */
function showInVisualiser(id: string) {
  inspect(id);
  visualiseConcept(id);
  tabs.openVisualiser();
  renderVisualiser();
}

// ───────────────────────── model tree: expand, collapse ─────────────────────────

/** Archi shows "Expand" while something below is closed, "Collapse" while the folder is open; `null`: the whole tree. */
function branchEntries(folder: string | null): MenuEntry[] {
  const all = tree.data.branch(folder);
  const closed = all.some((f) => tree.data.row(f)!.count > 0 && !tree.isOpen(f));
  const collapsible = folder ? tree.isOpen(folder) : all.some(tree.isOpen);
  return [
    { label: t("Expand"), action: () => tree.setBranchOpen(folder, true), disabled: !closed, hint: "Ctrl+Num *" },
    { label: t("Collapse"), action: () => tree.setBranchOpen(folder, false), disabled: !collapsible, hint: "Ctrl+Shift+Num /" },
  ];
}

/** The folder the tree selection stands for: the inspected folder, or the whole tree (model, nothing). */
function selectedBranch(): string | null | undefined {
  if (!inspected || inspected === modelId) return null;
  return tree.data.isFolder(inspected) ? inspected : undefined;
}

// ───────────────────────── bottom tabs, analysis ─────────────────────────

function showTab(tab: string) {
  for (const b of document.querySelectorAll<HTMLElement>("#bottom-tabs [data-tab]")) {
    const on = b.dataset.tab === tab;
    b.classList.toggle("active", on);
    b.setAttribute("aria-selected", String(on));
    $(b.dataset.tab!).hidden = !on;
  }
  if (tab === "analysis") showAnalysis();
  if (tab === "history") showHistory();
  if (tab === "compare") comparePanel?.shown();
  if (tab === "releases") releasesPanel?.shown();
  if (tab === "validator") showValidator();
}

/** The concept the Analysis tab shows; clicks inside the tab inspect without re-rooting it. */
let analysisStart: string | null = null;
let keepAnalysisStart = false;

function showAnalysis() {
  if (!keepAnalysisStart) analysisStart = inspected;
  keepAnalysisStart = false;
  const host = $("analysis");
  if (host.hidden) return;
  renderAnalysis(host, model, analysisStart, {
    open: (id) => {
      keepAnalysisStart = true;
      selectOnView(id);
      inspect(id);
    },
    selectOnView: (ids) => void selectAllOnView(ids),
    editQuery: (query) => {
      showTab("query");
      queryPanel?.setQuery(query);
    },
    elementTypes: ArchiModel.elementTypes() as { kind: string; folder: string }[],
    relationshipTypes: ArchiModel.relationshipTypes(),
  });
}

/** Select what shows these concepts on the open view; how many of them it shows, `null` without a view. */
function selectAllOnView(ids: string[]): number | null {
  if (!view) return null;
  const set = new Set(ids);
  const nodes = view.nodes.filter((n) => n.element_id && set.has(n.element_id));
  const connections = view.connections.filter((c) => c.relationship_id && set.has(c.relationship_id));
  select([...nodes, ...connections].map((o) => o.id));
  return new Set([...nodes.map((n) => n.element_id), ...connections.map((c) => c.relationship_id)]).size;
}

/** The Query tab (story 23.2). */
let queryPanel: QueryPanel | null = null;

function openQueryPanel() {
  queryPanel = initQueryPanel($("query"), {
    model: () => model,
    tables: () => tableCatalogue().map(({ name, columns }) => ({ name, columns: columns.map(sqlName) })),
    open: (id) => {
      if (nameNow(id) === null) return false;
      selectOnView(id);
      inspect(id);
      return true;
    },
    openView: (id) => {
      if (!viewNames.has(id)) return false;
      openView(id);
      return true;
    },
    selectOnView: selectAllOnView,
    showInVisualiser: (ids) => {
      visualiseSet(ids);
      tabs.openVisualiser();
      renderVisualiser();
    },
    name: nameNow,
    // Names can come from others who edit the model: a spreadsheet must not run them as formulas.
    csv: (headers, rows, copy) => {
      const how = copy ? { delimiter: "\t", encoding: "UTF-8" } : lastCsvOptions();
      return ArchiModel.rowsToCsv(headers, JSON.stringify(rows), { ...how, excel_compatible: true });
    },
    xlsx: (headers, rows) => ArchiModel.rowsToXlsx("query", headers, JSON.stringify(rows)),
    download: downloadBeside,
  });
}

let viewpointNames: Map<string, string> | null = null;
function viewpointName(id: string): string {
  viewpointNames ??= new Map((ArchiModel.viewpoints() as Viewpoint[]).map((v) => [v.id, v.name]));
  return viewpointNames.get(id) ?? id;
}

/** The Compare tab (story 59). */
let comparePanel: ComparePanel | null = null;

function openComparePanel() {
  comparePanel = initComparePanel($("compare"), compareViewsEl, {
    read: (f) => session.read(f),
    model: () => model,
    fileName: () => session.fileName,
    shared: () => collab.shared,
    imageUrl: (path) => session.imageUrl(path),
    open: (change) => {
      const { id, object } = change;
      if (object !== "model" && nameNow(id) === null) return false;
      if (object === "figure" || object === "connection") {
        // Only on the view that is open: a click in the list does not change the view.
        if (view && [...view.nodes, ...view.connections].some((o) => o.id === id)) select([id]);
        else inspect(id);
        return true;
      }
      selectOnView(id);
      inspect(object === "model" ? modelId : id);
      return true;
    },
    openView: (id) => {
      if (!viewNames.has(id)) return false;
      openView(id);
      return true;
    },
    viewpointName,
    pickFile: async (accept) => (await pickFiles(accept))[0],
    showTab: () => showTab("compare"),
    showViews: tabs.openCompare,
    closeViews: tabs.closeCompare,
    viewsShown: () => !compareViewsEl.hidden,
    csv: (headers, rows) => ArchiModel.rowsToCsv(headers, JSON.stringify(rows), { ...lastCsvOptions(), excel_compatible: true }),
    download: downloadBeside,
  });
}

const releases = new Releases(idbReleaseStore(), { newId: randomId, now: () => Date.now() });

/** The Releases tab (story 56). */
let releasesPanel: ReleasesPanel | null = null;

function openReleasesPanel() {
  releasesPanel = initReleasesPanel($("releases"), {
    releases,
    model: () => model,
    fileName: () => session.fileName,
    shared: () => collab.shared,
    read: (f) => session.read(f),
    change: (f) => session.change(f),
    explain: describeError,
    compare: async (title, bytes) => comparePanel?.compareWithRelease(title, bytes),
    download,
    showTab: () => showTab("releases"),
  });
}

/** Offer a file named after the model: `<model>-<suffix>`. */
function downloadBeside(suffix: string, content: Uint8Array, type: string) {
  download(`${session.fileName.replace(/\.[^.]*$/, "") || "model"}-${suffix}`, content, type);
}

/** An object of the model as it is now; `null`: it is not there (any more). */
function inspectNow(id: string): Inspection | null {
  try {
    return (model?.inspect(id) as Inspection | undefined) ?? null;
  } catch {
    return null;
  }
}

const nameNow = (id: string) => inspectNow(id)?.name ?? null;

/**
 * After an edit of property `i` from the inspector showing `info`: if the model now holds `edited`, `info`
 * takes it over. Commits run after the blur, so the value of a property can be waiting while its name is
 * committed; without this the inspector's own edit of the name would count as "changed meanwhile".
 */
function followProperty(info: Inspection, i: number, edited: Property) {
  try {
    const now = (model?.inspect(info.id) as Inspection | undefined)?.properties[i];
    if (now && (now.key ?? "") === (edited.key ?? "") && (now.value ?? "") === (edited.value ?? "")) info.properties[i] = now;
  } catch {
    // Gone meanwhile: the next edit is refused by the core.
  }
}

/** Whether `value` differs from the inspected object's current `field` (read now, not when drawn). */
function changed(id: string, field: "name" | "documentation" | "purpose" | "text", value: string): boolean {
  try {
    return ((model?.inspect(id) as Inspection | undefined)?.[field] ?? "") !== value;
  } catch {
    return true;
  }
}

/** The History tab (backlog 24): the changes to the inspected object, from the transaction log. */
function showHistory() {
  const host = $("history");
  if (host.hidden) return;
  renderHistory(host, {
    history: () => {
      if (!model || !inspected) return null;
      const id = inspected;
      let info: Inspection;
      try {
        info = model.inspect(id) as Inspection;
      } catch {
        return null;
      }
      const name = info.name || (info.category === "model" ? t("(unnamed model)") : `(${label(info.kind)})`);
      return { id, name, isView: info.category === "view", entries: model.objectHistory(id) as HistoryEntry[] };
    },
    restore: (command) => dispatch(command),
    undoWhole: collab.shared ? (seq) => sayUndone(session.undoVersion(seq)) : null,
    showView: (seq, object) => void showViewAsItWas(inspected!, seq, object),
    compare: (seq) => void comparePanel?.compareWithVersion(seq),
    open: revealObject,
    authorName: (author) => (collab.shared ? collab.authorName(author) : author),
    saveLog: () => model && download(session.fileName.replace(/\.archimate$/i, "") + ".history.json", model.exportLog(), "application/json"),
  });
}

/** A view as it was after version `seq`, read-only in a dialog, the changed figure selected. */
async function showViewAsItWas(viewId: string, seq: number, object: string | null) {
  if (!model) return;
  const then = model.renderViewAt(viewId, seq) as RenderView | null;
  if (!then) {
    hint.textContent = t("The view did not exist then");
    return;
  }
  const svg = renderSvg(then, { imageUrl: (path) => session.imageUrl(path), selected: new Set(object ? [object] : []), invalid: new Set(), ids: "then-" });
  const holder = document.createElement("div");
  holder.className = "view-then";
  holder.append(svg);
  await dialog(
    t("{name} after version {n}", { name: then.name || t("(unnamed)"), n: seq }),
    [holder],
    [{ label: t("Close"), value: "close", primary: true }],
    "view-then-dialog",
  );
}

function showValidator() {
  const host = $("validator");
  if (host.hidden) return;
  renderValidator(host, {
    validate: () => (model ? (model.validator() as ValidationIssue[]) : null),
    reveal: revealObject,
  });
}

/** Archi's "Reveal Object": a figure on its view (opened), a view, or a concept in the tree. */
function revealObject(id: string) {
  if (!model) return;
  if (viewNames.has(id)) {
    openView(id);
    revealInTree(id);
    return;
  }
  const on = model.viewOfFigure(id);
  if (on) {
    openView(on);
    select([id]);
    const element = nodeById(id)?.element_id;
    if (element) inspect(element);
    return;
  }
  revealInTree(id);
  selectOnView(id);
}

/** Context menu "Validate Model": the Validator tab with a fresh result. */
function validateModel() {
  showTab("validator");
  $("validator").querySelector<HTMLButtonElement>('[data-action="validate"]')?.click();
}
/** The type whose hint fits the inspected object (concept type, figure kind, view, folder, model). */
function hintKind(info: Inspection | null): string | null {
  if (!info) return null;
  if (info.category === "diagram-object") return info.kind === "DiagramModelConnection" ? "" : info.legend ? "Legend" : info.kind;
  return info.kind;
}

/**
 * Appearance section for the canvas selection, when the inspector shows what is selected (the
 * figures, or the concept behind them). All selected figures must be of one kind (objects or
 * connections); the first one's values are shown.
 */
function appearanceOf(shownId: string): Appearance | null {
  if (!view || selection.size === 0) return null;
  const nodes = view.nodes.filter((n) => selection.has(n.id));
  const conns = view.connections.filter((c) => selection.has(c.id));
  const first = nodes[0] ?? conns[0];
  const firstConcept = (nodes[0] && shownFor(nodes[0])) ?? conns[0]?.relationship_id ?? first?.id;
  if (!first || (nodes.length && conns.length) || (shownId !== firstConcept && shownId !== first.id)) return null;
  if (conns.length) {
    const c = conns[0];
    return {
      ids: conns.map((c) => c.id),
      target: "connection",
      objectKind: c.kind,
      elementKind: null,
      fill: null,
      defaultFill: "#ffffff",
      line: c.line_color,
      deriveLine: false,
      borderType: 0,
      legend: null,
      font: c.font_color,
      alpha: 255,
      lineAlpha: 255,
      gradient: -1,
      lineWidth: c.line_width,
      lineStyle: 0,
      iconColor: null,
      borderColor: null,
      fontData: c.font,
      image: null,
      imageFits: false,
      textOffset: c.text_offset,
      lineType: conns.some((c) => c.relationship_id) ? null : c.line_type,
      align: null,
      defaultAlign: 2,
      position: c.text_position,
      figureType: 0,
      hasType1: false,
      bendpoints: c.bendpoints,
      labelExpression: model?.labelExpression(c.id) ?? null,
      labelSupported: true,
      nameVisible: !(model?.featureValue(c.id, "nameVisible") === "false"),
    };
  }
  const n = nodes[0];
  const leftByDefault = n.kind === "Group" || n.kind === "Note" || n.element_kind === "Grouping";
  return {
    ids: nodes.map((n) => n.id),
    target: "node",
    objectKind: n.kind,
    elementKind: n.element_kind,
    fill: n.fill_color,
    defaultFill: defaultFill(n.element_kind, n.kind),
    line: n.line_color,
    deriveLine: n.derive_line_color,
    borderType: n.border_type,
    legend: n.legend?.options ?? null,
    font: n.font_color,
    alpha: n.alpha,
    lineAlpha: n.line_alpha,
    gradient: n.gradient,
    lineWidth: n.line_width,
    lineStyle: n.line_style,
    iconColor: n.icon_color,
    borderColor: n.border_color,
    fontData: n.font,
    // No Junction, no legend (`NoteUIProvider.unsupportedLegendFeatures`).
    image:
      n.element_kind === "Junction" || n.legend
        ? null
        : { path: n.own_image, source: n.image_source, position: n.image_position, iconVisible: n.icon_visible, hasIcon: !!n.element_id || !!n.view_id },
    imageFits: !!n.image_size && (n.kind === "DiagramModelImage" || n.image_position === 9),
    textOffset: 2,
    lineType: null,
    align: n.text_alignment,
    defaultAlign: leftByDefault ? 1 : 2,
    position: n.text_position,
    figureType: n.figure_type,
    labelExpression: model?.labelExpression(n.id) ?? null,
    // TextRenderer.isSupportedObject: no Junctions, no images, no legends.
    labelSupported: n.element_kind !== "Junction" && n.kind !== "DiagramModelImage" && !n.legend,
    nameVisible: true,
    hasType1: !!n.element_kind && figureFor(n.element_kind).body1 !== undefined,
    bendpoints: 0,
  };
}

/** What the inspector shows for a figure: its concept, a view reference's view (`DiagramModelReferenceEditPart.getAdapter`). */
const shownFor = (n: RenderNode): string | null => n.element_id ?? (n.view_kind === "ArchimateDiagramModel" ? n.view_id : null);

/** What a canvas selection shows in the inspector: the concept or view behind a figure, else the figure; nothing = the view. */
function inspectSelection() {
  const first = [...selection][0];
  if (!first || !view) return inspect(viewId);
  const n = view.nodes.find((n) => n.id === first);
  const c = view.connections.find((c) => c.id === first);
  inspect((n && shownFor(n)) ?? c?.relationship_id ?? first);
}

function select(ids: string[]) {
  selection = new Set(ids);
  // First the canvas, which reads its size: after the inspector changed, that would lay out the page twice.
  draw();
  inspectSelection();
}

/** Select the figures of a concept on the current view, if it is shown there. */
function selectOnView(conceptId: string) {
  if (!view) return;
  const ids = [
    ...view.nodes.filter((n) => n.element_id === conceptId).map((n) => n.id),
    ...view.connections.filter((c) => c.relationship_id === conceptId).map((c) => c.id),
  ];
  selection = new Set(ids);
  draw();
  const first = ids.length ? canvas.querySelector(`g.node[data-id="${ids[0]}"]`) : null;
  first?.scrollIntoView({ block: "nearest", inline: "nearest" });
}

/** Open a view as a tab, or go to its open tab. */
function openView(id: string) {
  tabs.openView(id);
}

// ───────────────────────── search & filter ─────────────────────────

let propertyKeys: string[] = [];
const keySelect = $<HTMLSelectElement>("f-key");
const scopeSelect = $<HTMLSelectElement>("f-scope");
const checks = { name: $<HTMLInputElement>("f-name"), doc: $<HTMLInputElement>("f-doc"), prop: $<HTMLInputElement>("f-prop") };

function updatePropertyKeys() {
  if (!model) return;
  propertyKeys = model.propertyKeys() as string[];
  const current = keySelect.value;
  keySelect.replaceChildren(new Option("(any)", ""), ...propertyKeys.map((k) => new Option(k || "(blank)", k)));
  keySelect.value = propertyKeys.includes(current) ? current : "";
}

function filterActive() {
  return searchEl.value.trim() !== "" || keySelect.value !== "" || scopeSelect.value !== "all";
}

/** Results are shown, or will be. */
const searchShown = () => filterActive() || !resultsEl.hidden;

function runSearch() {
  const active = !!model && filterActive();
  resultsEl.hidden = !active;
  treeEl.hidden = active;
  $("filter-toggle").classList.toggle("on", keySelect.value !== "" || scopeSelect.value !== "all");
  if (!active) {
    results.show(null);
    return;
  }
  const query = {
    text: searchEl.value,
    in_name: checks.name.checked,
    in_documentation: checks.doc.checked,
    in_properties: checks.prop.checked,
    property_key: keySelect.value || null,
    scope: scopeSelect.value,
  };
  results.show(JSON.parse(model!.search(query)) as Hit[]);
  markInspectedInTree();
}

function clearSearch() {
  const shown = searchShown();
  searchEl.value = "";
  keySelect.value = "";
  scopeSelect.value = "all";
  if (shown) runSearch();
}

// ───────────────────────── editing helpers ─────────────────────────

const megabytes = (bytes: number) => `${(bytes / 1e6).toLocaleString(lang, { maximumFractionDigits: 1 })} MB`;

/** Why a command did not run, in words for the hint line. */
function describeRefusal(r: Refusal): string {
  switch (r.error) {
    case "not-allowed":
      return t("Archi doesn't allow that: {reason}", { reason: RULE_TEXT[r.violation.reason] });
    case "not-found":
      return t("Not found: {id}", { id: r.id });
    case "missing-folder":
      return t('The model has no "{folder}" folder', { folder: r.folder });
    case "empty":
      return "";
    case "not-renamable":
      return t("Top-level folders keep their names");
    case "invalid-parent":
      return t("That object cannot be connected here");
    case "circle":
      return t("That would make a circle: the relationship would start or end at itself, directly or over others");
    case "changed":
      return t("This was changed meanwhile; your edit was not applied");
    case "invalid-restore":
      return t("This value cannot be restored from the history");
    case "duplicate-id":
      return t("The model is damaged: an id is missing or there twice ({id})", { id: r.id || "–" });
    case "too-large":
      return t("This change is too large for the server ({size}, at most {limit}).", { size: megabytes(r.size), limit: megabytes(r.limit) });
    case "model-too-large":
      return t("The model is too large for the server ({size}, at most {limit}). Delete something first.", {
        size: megabytes(r.size),
        limit: megabytes(r.limit),
      });
    case "invalid-patch":
      return t("Beam cannot take this change: {reason}", { reason: r.reason });
    case "broken":
      return t("Editing has stopped after an internal error");
    case "invalid-command":
      return r.message;
    default:
      return r.error;
  }
}

/** An error from a call into the core other than a command: the core's JSON error, or its text. */
function describeError(e: unknown): string {
  const message = e instanceof Error ? e.message : String(e);
  try {
    return describeRefusal(JSON.parse(message) as Refusal);
  } catch {
    return message;
  }
}

/**
 * Run one command on the open model (backlog 46): the core checks it and commits it as one undo
 * step; the UI refreshes. On error the hint line explains it and the result is `undefined`.
 */
function dispatch(command: Command): Outcome | undefined {
  const result = runCommand(command);
  return result?.ok ? result.value : undefined;
}

/** As `dispatch`, for commands that produce nothing: whether the core took the command. */
function dispatchOk(command: Command): boolean {
  return runCommand(command)?.ok ?? false;
}

function runCommand(command: Command): ReturnType<ModelSession["dispatch"]> | null {
  if (!model) return null;
  const result = session.dispatch(command);
  if (result.ok) {
    hint.textContent = "";
    return result;
  }
  // A refused stale edit: show the current values again.
  if (result.error.error === "changed") refresh();
  hint.textContent = describeRefusal(result.error);
  return result;
}

/** `redraw: false` keeps the canvas as it is (a menu opening from a canvas click needs its target in the page). */
function setTool(next: Tool, redraw = true) {
  cancelConnectFeedback();
  tool = next;
  $("tool-select").classList.toggle("active", next.mode === "select");
  $("tool-connect").classList.toggle("active", next.mode === "connect");
  $("tool-connect").classList.toggle("sticky", next.mode === "connect" && !!next.sticky);
  markPalette(paletteEl, next.mode === "create" ? next.kind : null, next.mode === "create" && !!next.sticky);
  canvas.classList.toggle("tool-create", next.mode === "create");
  canvas.classList.toggle("tool-connect", next.mode === "connect");
  $("tool-format").classList.toggle("active", next.mode === "format");
  canvas.classList.toggle("tool-format", next.mode === "format");
  hint.textContent = toolHint(next);
  closeMenu();
  if (redraw) draw();
}

// A message can be read until the user does something else; then the active tool's hint is back. Before
// the action itself runs, so that the same refusal again is a new message, also for screen readers.
for (const type of ["pointerdown", "keydown"] as const)
  document.addEventListener(
    type,
    (ev) => {
      if (ev instanceof KeyboardEvent && ["Control", "Shift", "Alt", "AltGraph", "Meta"].includes(ev.key)) return;
      const text = hint.textContent;
      if (text && text !== lastingHint && text !== toolHint(tool)) hint.textContent = toolHint(tool);
    },
    true,
  );

/** What to do next with the active tool (the hint line). */
function toolHint(tool: Tool): string {
  if (tool.mode === "create")
    return tool.sticky
      ? t("Click on the view to place a {type} (stays active: Esc to stop)", { type: label(tool.kind) })
      : t("Click on the view to place a {type}", { type: label(tool.kind) });
  if (tool.mode === "connect")
    return tool.source
      ? t("Now click the target element")
      : tool.sticky
        ? t("Click the source element (Esc to stop connecting)")
        : t("Click the source element");
  if (tool.mode === "format") return formatHint();
  return "";
}

/** When the Format Painter last clicked empty canvas (a double-click there clears it). */
let lastEmptyFormatClick = 0;

/** A Format Painter click (Archi's `handleButtonUp`): pick up the format, or paste it (one undo step). */
function formatClick(id: string | null) {
  const button = $("tool-format");
  if (!id) {
    const now = performance.now();
    if (now - lastEmptyFormatClick < 400) {
      setPrimed(null, button);
      hint.textContent = formatHint();
    }
    lastEmptyFormatClick = now;
    return;
  }
  const format = primed();
  if (!format) {
    const picked = model!.copyFormat(id) as FormatSource | undefined;
    if (!picked) {
      hint.textContent = t("Archi does not copy the format of junctions and images");
      return;
    }
    setPrimed(picked, button);
    hint.textContent = formatHint();
    return;
  }
  const result = session.dispatch({ type: "pasteFormat", format, target: id });
  if (!result.ok && result.error.error !== "empty") hint.textContent = describeRefusal(result.error);
}

/** After something was created: a sticky tool shows its hint again (a command clears the line). */
function stickyHint() {
  if (tool.mode !== "select") hint.textContent = toolHint(tool);
}

function selectedConcepts(): string[] {
  if (!view) return [];
  const ids: string[] = [];
  for (const id of selection) {
    const n = view.nodes.find((n) => n.id === id);
    const c = view.connections.find((c) => c.id === id);
    const concept = n?.element_id ?? c?.relationship_id;
    if (concept) ids.push(concept);
  }
  return [...new Set(ids)];
}

function deleteFromView() {
  if (!viewId || selection.size === 0) return;
  const ids = [...selection];
  dispatch({ type: "deleteFromView", view: viewId, ids });
}

function deleteFromModel(concepts = selectedConcepts()) {
  if (concepts.length === 0) return;
  const ok = confirm(
    (concepts.length === 1 ? t("Delete 1 concept from the model?") : t("Delete {n} concepts from the model?", { n: concepts.length })) +
      "\n\n" +
      t("Their relationships and every appearance in all views are deleted too. You can undo this."),
  );
  if (ok) dispatch({ type: "deleteFromModel", ids: concepts });
}

// ───────────────────────── export view as image ─────────────────────────

/** Images embedded as data URLs (standalone SVG/PDF/bitmap export). */
function imageDataUrl(path: string): string | undefined {
  const bytes = model?.image(path);
  return bytes && dataUrlOf(bytes);
}

/** The open view (a default that a parameter named `view` cannot refer to). */
const currentView = () => view;

/** Archi's "Export View As Image…": format, scale (bitmaps), file named after the view (or the visualiser's graph). */
async function exportViewDialog(view: RenderView | null = currentView()) {
  if (!model || !view) return;
  const format = document.createElement("select");
  format.id = "image-format";
  for (const [v, text] of [
    ["png", "PNG"],
    ["jpeg", "JPEG"],
    ["svg", t("SVG (vector)")],
    ["pdf", t("PDF (vector)")],
  ])
    format.add(new Option(text, v));
  const scale = document.createElement("input");
  scale.id = "image-scale";
  scale.type = "number";
  scale.min = "25";
  scale.max = "400";
  scale.step = "25";
  scale.value = "100";
  const scaleRow = document.createElement("label");
  scaleRow.className = "opt row";
  scaleRow.append(Object.assign(document.createElement("span"), { textContent: t("Scale (%)") }), scale);
  const formatRow = document.createElement("label");
  formatRow.className = "opt row";
  formatRow.append(Object.assign(document.createElement("span"), { textContent: t("Format") }), format);
  format.addEventListener("change", () => (scaleRow.hidden = format.value === "svg" || format.value === "pdf"));
  const note = Object.assign(document.createElement("p"), { textContent: t("The whole view with a 10 px margin, as Archi exports it.") });
  const ok = await dialog(
    t("Export View '{name}' as Image", { name: view.name }),
    [note, formatRow, scaleRow],
    [
      { label: t("Cancel"), value: "" },
      { label: t("Export"), value: "ok", primary: true },
    ],
    "image-export-dialog",
  );
  if (ok !== "ok") return;
  const fmt = format.value as ImageFormat;
  try {
    const blob = await exportView(view, fmt, Number(scale.value) / 100, imageDataUrl);
    const ext = fmt === "jpeg" ? "jpg" : fmt;
    download(`${view.name || "view"}.${ext}`, blob, blob.type);
  } catch (e) {
    hint.textContent = t("Export failed: {error}", { error: e instanceof Error ? e.message : String(e) });
  }
}

// ───────────────────────── clipboard ─────────────────────────

/** Archi's CopySnapshot, as plain data from the core (survives cut, deletion and other models). */
let clip: Clip | null = null;
/** Pastes without a mouse position move another 10/10 each time (Archi). */
let pasteCount = 0;

function copySelection(): boolean {
  if (!model || !view) return false;
  const objects = [...selection].filter((id) => view!.nodes.some((n) => n.id === id));
  if (!objects.length) return false;
  try {
    clip = model.copy(objects) as Clip;
    pasteCount = 0;
    hint.textContent = objects.length === 1 ? t("Copied 1 object") : t("Copied {n} objects", { n: objects.length });
    return true;
  } catch (e) {
    hint.textContent = describeError(e);
    return false;
  }
}

function cutSelection() {
  if (copySelection()) deleteFromView();
}

/**
 * Paste the clip on the open view: at `at` (view coordinates, top-left of the copied objects) or
 * 10/10 further each time. `special`: Archi's Paste Special, never copies of the model's own concepts.
 */
function pasteClip(at?: { x: number; y: number }, special = false) {
  if (!clip || !viewId) return;
  let dx: number;
  let dy: number;
  if (at) {
    const xs = clip.objects.map((o) => o.bounds?.x ?? 0);
    const ys = clip.objects.map((o) => o.bounds?.y ?? 0);
    dx = Math.round(at.x - Math.min(...xs));
    dy = Math.round(at.y - Math.min(...ys));
  } else {
    pasteCount++;
    dx = dy = 10 * pasteCount;
  }
  const ids = dispatch({ type: special ? "pasteSpecial" : "paste", view: viewId, clip, dx, dy }) as string[] | undefined;
  if (ids) select(ids);
}

// ───────────────────────── canvas interaction ─────────────────────────

/** Pointer position in model units (the SVG is drawn at `zoom`). */
function svgPoint(ev: { clientX: number; clientY: number }): { x: number; y: number } {
  const svg = canvas.querySelector("svg")!;
  const r = svg.getBoundingClientRect();
  return { x: (ev.clientX - r.left) / zoom, y: (ev.clientY - r.top) / zoom };
}

// ───────────────────────── zoom, pan, grid ─────────────────────────

/** Archi's zoom levels (AbstractDiagramEditor.createActions); fit levels can lie in between. */
const ZOOM_LEVELS = [0.25, 0.5, 0.75, 1, 1.5, 2, 3, 4, 6, 8];
let zoom = 1;

interface CanvasSettings {
  gridSize: number;
  gridVisible: boolean;
  snapToGrid: boolean;
  /** Snap to alignment guides (GEF SnapToGeometry). */
  guides: boolean;
  /** Beyond Archi: snap moved figures to equal gaps with their neighbours. */
  spacing: boolean;
  /** New figures open with their name in editing (Archi's EDIT_NAME_ON_NEW_OBJECT). */
  editNewName: boolean;
  /** Note the old type of relationships that become Associations (Archi's ADD_DOCUMENTATION_NOTE_ON_RELATION_CHANGE). */
  changeTypeNote: boolean;
  /** Arcs at bendpoints and half circles at crossings (Archi's USE_LINE_CURVES, USE_LINE_JUMPS). */
  lineCurves: boolean;
  lineJumps: boolean;
}
const CANVAS_KEY = "beam.canvas";
/** Archi's defaults (PreferenceInitializer): grid 12, hidden, snap to grid and to guides on. */
const CANVAS_DEFAULTS: CanvasSettings = {
  gridSize: 12,
  gridVisible: false,
  snapToGrid: true,
  guides: true,
  spacing: true,
  editNewName: true,
  changeTypeNote: false,
  lineCurves: true,
  lineJumps: true,
};
let canvasSettings: CanvasSettings = { ...CANVAS_DEFAULTS };
try {
  canvasSettings = { ...CANVAS_DEFAULTS, ...(JSON.parse(localStorage.getItem(CANVAS_KEY) ?? "{}") as Partial<CanvasSettings>) };
} catch {
  // Unreadable or blocked storage: Archi's defaults.
}
const applyLineStyle = () => Object.assign(lineStyle, { curves: canvasSettings.lineCurves, jumps: canvasSettings.lineJumps });
applyLineStyle();

function setCanvasSettings(change: Partial<CanvasSettings>) {
  canvasSettings = { ...canvasSettings, ...change };
  applyLineStyle();
  try {
    localStorage.setItem(CANVAS_KEY, JSON.stringify(canvasSettings));
  } catch {
    // Not remembered; still applies now.
  }
  showTabs();
}

/**
 * Set the zoom, keeping the model point under `anchor` (screen position, default the canvas
 * centre) where it is, like Draw2d's MouseLocationZoomScrollPolicy.
 */
function setZoom(z: number, anchor?: { clientX: number; clientY: number }) {
  const svg = canvas.querySelector("svg");
  const next = Math.min(ZOOM_LEVELS[ZOOM_LEVELS.length - 1], Math.max(ZOOM_LEVELS[0], z));
  const c = canvas.getBoundingClientRect();
  const a = anchor ?? { clientX: c.left + canvas.clientWidth / 2, clientY: c.top + canvas.clientHeight / 2 };
  const before = svg ? svgPoint(a) : null;
  const s = svg?.getBoundingClientRect();
  // Where the SVG sits in the scrolled content (stays the same at any zoom).
  const offset = s ? { x: s.left - c.left + canvas.scrollLeft, y: s.top - c.top + canvas.scrollTop } : { x: 0, y: 0 };
  zoom = next;
  zoomLevelBtn.textContent = `${Math.round(zoom * 100)}%`;
  draw();
  if (before) {
    canvas.scrollLeft = offset.x + before.x * zoom - (a.clientX - c.left);
    canvas.scrollTop = offset.y + before.y * zoom - (a.clientY - c.top);
  }
}

/** GEF ZoomManager: the next level above / below the current zoom. */
const zoomIn = (anchor?: { clientX: number; clientY: number }) => setZoom(ZOOM_LEVELS.find((l) => l > zoom + 1e-9) ?? zoom, anchor);
const zoomOut = (anchor?: { clientX: number; clientY: number }) => setZoom([...ZOOM_LEVELS].reverse().find((l) => l < zoom - 1e-9) ?? zoom, anchor);

/** Draw2d AbstractZoomManager.getFitXZoomLevel: the drawing from 0,0 to its far corner fills the canvas. */
function fitZoom(which: "page" | "width" | "height") {
  if (!view || view.nodes.length === 0) return;
  const w = Math.max(...view.nodes.map((n) => n.x + n.width));
  const h = Math.max(...view.nodes.map((n) => n.y + n.height));
  const sx = canvas.clientWidth / w;
  const sy = canvas.clientHeight / h;
  setZoom(which === "width" ? sx : which === "height" ? sy : Math.min(sx, sy));
  canvas.scrollLeft = 0;
  canvas.scrollTop = 0;
}

function zoomEntries(): MenuEntry[] {
  return [
    ...ZOOM_LEVELS.map((l) => ({ label: `${l * 100}%`, checked: Math.abs(l - zoom) < 1e-9, action: () => setZoom(l) })),
    "-",
    { label: t("Fit Page"), action: () => fitZoom("page") },
    { label: t("Fit Width"), action: () => fitZoom("width") },
    { label: t("Fit Height"), action: () => fitZoom("height") },
    "-",
    ...fullScreenEntries(),
  ];
}

function gridEntries(): MenuEntry[] {
  return [
    { label: t("Show Grid"), checked: canvasSettings.gridVisible, action: () => setCanvasSettings({ gridVisible: !canvasSettings.gridVisible }) },
    { label: t("Snap to Grid"), checked: canvasSettings.snapToGrid, action: () => setCanvasSettings({ snapToGrid: !canvasSettings.snapToGrid }) },
    { label: t("Snap to Alignment Guides"), checked: canvasSettings.guides, action: () => setCanvasSettings({ guides: !canvasSettings.guides }) },
    { label: t("Snap to Equal Spacing"), checked: canvasSettings.spacing, action: () => setCanvasSettings({ spacing: !canvasSettings.spacing }) },
    {
      label: t("Grid Size"),
      submenu: [4, 6, 8, 10, 12, 16, 20, 24, 32].map((g) => ({
        label: `${g}`,
        checked: canvasSettings.gridSize === g,
        action: () => setCanvasSettings({ gridSize: g }),
      })),
    },
  ];
}

/** Canvas "View" submenu: zoom and grid. */
function viewEntries(anchor?: { clientX: number; clientY: number }): MenuEntry[] {
  return [
    { label: t("Zoom In"), action: () => zoomIn(anchor), hint: "Ctrl+=" },
    { label: t("Zoom Out"), action: () => zoomOut(anchor), hint: "Ctrl+-" },
    { label: t("Actual Size"), action: () => setZoom(1, anchor), hint: "Ctrl+0" },
    { label: t("Fit Page"), action: () => fitZoom("page") },
    "-",
    ...gridEntries(),
  ];
}

/** Archi's "Connection Router ▸ Manual / Manhattan" for the open view (story 90f). */
function routerEntries(): MenuEntry[] {
  const manhattan = !!model && !!viewId && model.isManhattan(viewId);
  const set = (on: boolean) => () => void (on !== manhattan && dispatch({ type: "setConnectionRouter", view: viewId!, manhattan: on }));
  return [
    { label: t("Manual"), action: set(false), checked: !manhattan },
    { label: t("Manhattan"), action: set(true), checked: manhattan },
  ];
}

// ───────────────────────── arrange: align, match size, distribute, order ─────────────────────────

/** Selected figures (not connections) in selection order; the last is GEF's primary selection. */
const selectedFigures = () => [...selection].filter((id) => nodeById(id));

function arrangeEntries(): MenuEntry[] {
  const ids = selectedFigures();
  const n = ids.length;
  const run = (command: Command) => () => void dispatch(command);
  type Align = Extract<Command, { type: "align" }>["align"];
  type Order = Extract<Command, { type: "reorder" }>["order"];
  const align = (label: string, how: Align, key: string): MenuEntry => ({
    label,
    action: run({ type: "align", ids, align: how }),
    disabled: n < 2,
    hint: `Alt+Shift+${key}`,
  });
  const order = (label: string, how: Order, hint?: string): MenuEntry => ({ label, action: run({ type: "reorder", ids, order: how }), disabled: n < 1, hint });
  return [
    align(t("Align Left"), "left", "L"),
    align(t("Align Center"), "center", "C"),
    align(t("Align Right"), "right", "R"),
    align(t("Align Top"), "top", "T"),
    align(t("Align Middle"), "middle", "M"),
    align(t("Align Bottom"), "bottom", "B"),
    "-",
    { label: t("Match Width"), action: run({ type: "matchSize", ids, what: "width" }), disabled: n < 2 },
    { label: t("Match Height"), action: run({ type: "matchSize", ids, what: "height" }), disabled: n < 2 },
    { label: t("Match Size"), action: run({ type: "matchSize", ids, what: "size" }), disabled: n < 2 },
    "-",
    { label: t("Distribute Horizontally"), action: run({ type: "distribute", ids, horizontal: true }), disabled: n < 3, hint: "Alt+Shift+H" },
    { label: t("Distribute Vertically"), action: run({ type: "distribute", ids, horizontal: false }), disabled: n < 3, hint: "Alt+Shift+V" },
    "-",
    { label: t("Default Size"), action: () => defaultSizeCommands(ids, view).forEach((c) => dispatch(c)), disabled: n < 1 },
    resetAspectRatioEntry(ids),
    "-",
    order(t("Bring To Front"), "bring-to-front", "Ctrl+Shift+F"),
    order(t("Bring Forward"), "bring-forward"),
    order(t("Send Backward"), "send-backward"),
    order(t("Send To Back"), "send-to-back", "Ctrl+Shift+B"),
  ];
}

/** Archi's "Reset Image Aspect Ratio" (Position menu): image objects and figures their image fills. */
function resetAspectRatioEntry(ids: string[]): MenuEntry {
  const fits = ids.some((id) => {
    const n = nodeById(id);
    return !!n?.image_size && (n.kind === "DiagramModelImage" || n.image_position === 9);
  });
  return { label: t("Reset Image Aspect Ratio"), action: () => void dispatch({ type: "resetAspectRatio", ids }), disabled: !fits };
}

/** Keyboard shortcuts of the Arrange menu (draw.io's; Archi has none by default). */
function arrangeKey(ev: KeyboardEvent): boolean {
  const ids = selectedFigures();
  const k = ev.key.toLowerCase();
  if (ev.altKey && ev.shiftKey && !ev.ctrlKey) {
    const align = ({ l: "left", c: "center", r: "right", t: "top", m: "middle", b: "bottom" } as const)[k as "l"];
    if (align) return ids.length > 1 && (dispatch({ type: "align", ids, align }), true);
    if (k === "h" || k === "v") return ids.length > 2 && (dispatch({ type: "distribute", ids, horizontal: k === "h" }), true);
  }
  if ((ev.ctrlKey || ev.metaKey) && ev.shiftKey && (k === "f" || k === "b")) {
    return ids.length > 0 && (dispatch({ type: "reorder", ids, order: k === "f" ? "bring-to-front" : "send-to-back" }), true);
  }
  return false;
}

/**
 * Arrow keys move the selected figures by 1 px, with Shift by the grid size (as drawing tools do;
 * in Archi the arrow keys walk the selection instead). One undo step per key press.
 */
function nudge(ev: KeyboardEvent): boolean {
  const step = { ArrowLeft: [-1, 0], ArrowRight: [1, 0], ArrowUp: [0, -1], ArrowDown: [0, 1] }[ev.key];
  const ids = topSelected();
  if (!step || ids.length === 0 || ev.ctrlKey || ev.metaKey || ev.altKey) return false;
  const d = ev.shiftKey ? canvasSettings.gridSize : 1;
  const changes = ids.map((id) => {
    const n = nodeById(id)!;
    const at = relative({ x: n.x + step[0] * d, y: n.y + step[1] * d }, nodeById(n.parent_id));
    return { id, x: at.x, y: at.y, width: n.width, height: n.height };
  });
  dispatch({ type: "setBounds", changes });
  return true;
}

// Panning: drag with the middle mouse button, or with Space held (GEF PanningSelectionTool).
let pan: { x: number; y: number; left: number; top: number } | null = null;
let spaceDown = false;
/**
 * The button pressed with the pointer last, until Tab moves on: it keeps the focus, also while the canvas
 * is used. (`:focus-visible` is no help: it matches after any key.)
 */
let clickedButton: Element | null = null;
document.addEventListener("pointerdown", (ev) => (clickedButton = (ev.target as Element).closest("button, summary") ?? clickedButton), true);

/** What Archi lets you drop into: a Group or an ArchiMate element figure other than a Junction. */
const isContainer = (n: RenderNode) => n.kind === "Group" || (n.kind === "DiagramObject" && n.element_kind !== "Junction");

/** Deepest container under a point (where an object would be nested); `undefined` = the view. */
function containerAt(p: { x: number; y: number }, exclude?: Set<string>): RenderNode | undefined {
  return [...(view?.nodes ?? [])]
    .filter((n) => isContainer(n) && !exclude?.has(n.id) && p.x >= n.x && p.x <= n.x + n.width && p.y >= n.y && p.y <= n.y + n.height)
    .sort((a, b) => b.depth - a.depth)[0];
}

const displayName = (n: RenderNode) => n.name || label(n.element_kind ?? n.kind);

/**
 * Archi's "Nested Elements Relationship" dialog (NewNestedRelation(s)Dialog): per nested element a
 * relationship type from the parent, the first one preselected. Resolves to the picks; [] for
 * "None" or Esc (the elements are nested either way).
 */
function askNestedRelations(parentName: string, rows: { child: string; name: string; kinds: string[] }[]): Promise<{ child: string; kind: string }[]> {
  if (rows.length === 0) return Promise.resolve([]);
  return new Promise((resolve) => {
    const dlg = document.createElement("dialog");
    dlg.className = "nest-dialog";
    const title = document.createElement("h3");
    title.textContent = t("Nested Elements Relationship");
    const msg = document.createElement("p");
    msg.textContent =
      rows.length === 1
        ? t("Select a relationship type if you wish to create a new relationship between '{parent}' and '{child}'.", {
            parent: parentName,
            child: rows[0].name,
          })
        : t("Select a relationship type if you wish to create new relationships between '{parent}' and the following elements.", { parent: parentName });
    const form = document.createElement("form");
    form.method = "dialog";
    const selects: HTMLSelectElement[] = [];
    for (const r of rows) {
      const row = document.createElement("label");
      row.className = "row";
      const name = document.createElement("span");
      name.textContent = r.name;
      const sel = document.createElement("select");
      sel.dataset.child = r.child;
      sel.add(new Option("(none)", ""));
      for (const k of r.kinds) sel.add(new Option(label(k), k));
      sel.selectedIndex = 1;
      selects.push(sel);
      row.append(name, sel);
      form.appendChild(row);
    }
    const buttons = document.createElement("div");
    buttons.className = "buttons";
    const ok = document.createElement("button");
    ok.value = "ok";
    ok.textContent = t("OK");
    ok.className = "primary";
    const none = document.createElement("button");
    none.value = "none";
    none.textContent = t("None");
    buttons.append(none, ok);
    form.appendChild(buttons);
    dlg.append(title, msg, form);
    dlg.addEventListener("close", () => {
      const picks = dlg.returnValue === "ok" ? selects.filter((s) => s.value).map((s) => ({ child: s.dataset.child!, kind: s.value })) : [];
      dlg.remove();
      resolve(picks);
    });
    document.body.appendChild(dlg);
    dlg.showModal();
    ok.focus();
  });
}

/** Drop dragged objects into `target` (`undefined` = the view): reparent, with the ARM dialog when nesting into an element. */
async function nestInto(target: RenderNode | undefined, ids: string[], dx: number, dy: number) {
  const moves = ids.map((id) => {
    const n = nodeById(id)!;
    return { id, ...relative({ x: n.x + dx, y: n.y + dy }, target) };
  });
  let relations: { child: string; kind: string }[] = [];
  if (target?.element_id && model) {
    const nested = ids.map((id) => nodeById(id)!).filter((n) => n.parent_id !== target.id && n.element_id);
    const options = model.nestingOptions(
      target.id,
      nested.map((n) => n.element_id!),
    ) as NestOption[];
    const rows = nested.flatMap((n) => {
      const o = options.find((o) => o.element === n.element_id);
      return o ? [{ child: n.id, name: displayName(n), kinds: o.kinds }] : [];
    });
    relations = await askNestedRelations(displayName(target), rows);
  }
  dispatch({ type: "nest", parent: target?.id ?? viewId!, moves, relations });
}

/** ARM choice for one new element placed into `parent` (palette create). */
async function askForNewChild(parent: RenderNode | undefined, name: string, kinds: () => string[]): Promise<string | null> {
  if (!parent?.element_id) return null;
  const options = kinds();
  const picks = await askNestedRelations(displayName(parent), options.length ? [{ child: "new", name, kinds: options }] : []);
  return picks[0]?.kind ?? null;
}

/** Position relative to a parent object (or the view). */
function relative(p: { x: number; y: number }, parent: RenderNode | undefined) {
  return { x: Math.round(p.x - (parent?.x ?? 0)), y: Math.round(p.y - (parent?.y ?? 0)) };
}

/** Palette create (click with the create tool, or drag from the palette) at a view point. */
function createAt(kind: string, p: { x: number; y: number }) {
  const parent = containerAt(p);
  const at = relative(p, parent);
  if (kind === "Note" || kind === "Group" || kind === "Legend") {
    const where = { parent: parent?.id ?? viewId!, x: at.x, y: at.y, width: -1, height: -1 };
    const command: Command =
      kind === "Note" ? { type: "createNote", ...where, text: "" } : { type: kind === "Legend" ? "createLegend" : "createGroup", ...where };
    const id = dispatch(command) as string | undefined;
    if (id) selectNew(id);
    return;
  }
  // Archi's palette factory names it after its type: "Course of Action", "Junction".
  const name = ArchiModel.defaultName(kind);
  void askForNewChild(parent, name, () => model!.nestingOptionsForNew(parent!.id, kind) as string[]).then((relation) => {
    const created = dispatch({ type: "createElement", parent: parent?.id ?? viewId!, kind, name, x: at.x, y: at.y, relation }) as Created | undefined;
    if (created) selectNew(created.diagram);
  });
}

/** A new figure is selected, and its name opens in editing (Archi's `editNameOfNewObject`). */
function selectNew(id: string) {
  select([id]);
  stickyHint();
  if (canvasSettings.editNewName) editOnCanvas(id);
}

function descendantsOf(ids: Set<string>): Set<string> {
  const out = new Set(ids);
  let grew = true;
  while (grew) {
    grew = false;
    for (const n of view?.nodes ?? []) {
      if (n.parent_id && out.has(n.parent_id) && !out.has(n.id)) {
        out.add(n.id);
        grew = true;
      }
    }
  }
  return out;
}

/** Selected objects whose parent is not also selected (those are the ones that move). */
function topSelected(): string[] {
  return [...selection].filter((id) => {
    let n = nodeById(id);
    if (!n) return false;
    while (n?.parent_id) {
      if (selection.has(n.parent_id)) return false;
      n = nodeById(n.parent_id);
    }
    return true;
  });
}

// Double clicks are detected by hand: selecting on the first click redraws the SVG, so the second
// click hits a new DOM node and the browser never fires `dblclick`.
let lastClick = { id: "", time: 0 };
function doubleClick(ev: PointerEvent, id: string): boolean {
  const now = performance.now();
  const second = !ev.shiftKey && lastClick.id === id && now - lastClick.time < 400;
  lastClick = second ? { id: "", time: 0 } : { id, time: now };
  return second;
}

/**
 * A double-click (GEF's REQ_OPEN): a view reference opens its view; on the text it edits the name, elsewhere and on
 * notes it goes to the properties.
 */
function openObject(id: string, p: { x: number; y: number }) {
  const ref = nodeById(id);
  if (ref?.view_id) {
    const viewId = ref.view_id;
    if (ref.view_kind === "ArchimateDiagramModel") afterPress(() => openView(viewId));
    else status.textContent = t("Beam keeps sketches and canvases in the file but does not show them yet.");
  } else if (nodeById(id)?.kind !== "Note" && canEditOnCanvas(id) && onText(id, p)) editOnCanvas(id);
  else {
    showTab("inspector");
    afterPress(focusInspector);
  }
}

/** A press on an already selected figure: what the release does if there was no drag. */
let clickSelect: { id: string; mode: "only" | "append" | "toggle" } | null = null;

/** A connect target: a figure, or a relationship's connection (relationships to relationships). */
function connectEnd(id: string): { name: string; concept: string | null; kind: string } | undefined {
  const n = nodeById(id);
  if (n) return { name: n.name, concept: n.element_id ?? null, kind: n.element_kind ?? "" };
  const c = view?.connections.find((c) => c.id === id);
  return c && { name: c.name, concept: c.relationship_id, kind: c.relationship_kind ?? "" };
}

/**
 * A connection gesture ended (created, cancelled or refused): Archi unloads the tool and the Select
 * tool is active again, unless the tool was made sticky (`AbstractTool.handleFinished`, story 82).
 */
function connectDone(redraw = true) {
  const sticky = tool.mode === "connect" && !!tool.sticky;
  setTool(sticky ? { mode: "connect", source: null, sticky } : { mode: "select" }, redraw);
}

/** A plain line (Archi's "Connection" tool): notes, groups and other figures without a concept. */
function plainConnection(sourceId: string, targetId: string) {
  connectDone();
  const id = dispatch({ type: "createPlainConnection", source: sourceId, target: targetId }) as string | undefined;
  if (id) {
    select([id]);
    stickyHint();
  }
}

/** The concepts at the ends of a relationship's connection (none for a figure). */
function endConcepts(id: string): (string | null)[] {
  const c = view?.connections.find((c) => c.id === id);
  return c ? [c.source_id, c.target_id].map((e) => connectEnd(e)?.concept ?? null) : [];
}

/**
 * The second click (or the release of a drag) of the Connect tool, Archi's Magic Connector
 * (`MagicConnectionCreationTool.handleCreateConnection`, story 90a). `targetId`: the figure or
 * connection under the pointer, if any; `p`: the pointer in view coordinates.
 */
function magicConnect(ev: MouseEvent, sourceId: string, targetId: string | null, p: { x: number; y: number }) {
  cancelConnectFeedback();
  const source = connectEnd(sourceId);
  const target = targetId ? connectEnd(targetId) : undefined;
  if (!source) return connectDone();
  if (!source.concept) {
    // From a note or group: a plain line, or nothing on empty space.
    if (targetId) plainConnection(sourceId, targetId);
    else connectDone();
    return;
  }
  const targetNode = nodeById(targetId);
  // Archi's veto (`setTargetEditPart`, hasDirectRelationship): a relationship and one of its own
  // ends are no target for each other; the click counts as one on empty space.
  const ownEnd = !!target?.concept && (endConcepts(sourceId).includes(target.concept) || endConcepts(targetId!).includes(source.concept));
  if (target?.concept && !ownEnd) return showRelationshipMenu(ev, sourceId, targetId!);
  if (targetId && !ownEnd && targetNode?.kind !== "Group") return plainConnection(sourceId, targetId);
  // Empty space, a Group (the new element goes into it, Beam adds the plain line), or a vetoed
  // target (the new element goes into its container, as Archi does).
  const parent = targetNode?.kind === "Group" ? targetNode : ownEnd && targetNode ? nodeById(targetNode.parent_id) : undefined;
  const extra: MenuEntry[] =
    targetNode?.kind === "Group" ? [{ label: t("Connection"), hint: t("plain line"), action: () => plainConnection(sourceId, targetId!) }] : [];
  newElementMenu(ev, sourceId, parent, p, extra);
}

function showRelationshipMenu(ev: MouseEvent, sourceId: string, targetId: string) {
  const source = connectEnd(sourceId)!;
  const target = connectEnd(targetId)!;
  const forward = model!.validRelationships(source.concept!, target.concept!) as string[];
  const reverse = model!.validRelationships(target.concept!, source.concept!) as string[];
  if (forward.length + reverse.length === 0) {
    connectDone();
    hint.textContent = t("Archi allows no relationship from {source} to {target}", {
      source: source.name || label(source.kind),
      target: target.name || label(target.kind),
    });
    return;
  }
  // Dismissing the menu ends the gesture too. The source stays marked while the menu is open.
  connectDone(false);
  showMenu(
    ev.clientX,
    ev.clientY,
    `${source.name || label(source.kind)} → ${target.name || label(target.kind)}`,
    // Archi's Magic Connector: forward, then the reverse types (a relationship from target to source).
    connectionEntries(forward, reverse, (kind, reverse) => {
      const [from, to] = reverse ? [targetId, sourceId] : [sourceId, targetId];
      void createOrReuse(from, to, kind);
    }),
  );
}

/** A new relationship with its connection, or a connection to an existing one of that type (story 99). */
async function createOrReuse(from: string, to: string, kind: string) {
  const existing = model!.existingRelationships(kind, from, to) as Ref[];
  const name = (id: string) => connectEnd(id)!.name || label(connectEnd(id)!.kind);
  const choice = existing.length ? await chooseRelationship(existing, name(from), name(to)) : "new";
  if (!choice) return;
  const id =
    choice === "new"
      ? (dispatch({ type: "createConnection", view: viewId!, source: from, target: to, kind }) as Created | undefined)?.diagram
      : (dispatch({ type: "addRelationshipToView", relationship: choice, source: from, target: to }) as string | undefined);
  if (!id) return;
  select([id]);
  stickyHint();
}

/** Magic Connector to empty space: a new element and a relationship to it, in `parent` (the view if none). */
function newElementMenu(ev: MouseEvent, sourceId: string, parent: RenderNode | undefined, p: { x: number; y: number }, extra: MenuEntry[]) {
  const viewpoint = view?.viewpoint ?? "";
  const allowed = (kind: string) => ArchiModel.isAllowedInViewpoint(viewpoint, kind);
  const entries = newElementEntries(
    model!.magicMenu(sourceId) as MagicRelation[],
    ArchiModel.magicGroups() as MagicGroup[],
    allowed,
    ev.ctrlKey || ev.metaKey,
    (relationship, kind) => {
      const at = relative(p, parent);
      const created = dispatch({
        type: "createElementAndConnection",
        parent: parent?.id ?? viewId!,
        kind,
        x: at.x,
        y: at.y,
        source: sourceId,
        relationship,
      }) as Created[] | undefined;
      if (created) selectNew(created[0].diagram);
    },
  );
  if (!entries.length && !extra.length) {
    connectDone();
    return;
  }
  connectDone(false);
  const source = connectEnd(sourceId)!;
  showMenu(ev.clientX, ev.clientY, t("{source} → new element", { source: source.name || label(source.kind) }), [
    ...extra,
    ...(extra.length && entries.length ? (["-"] as MenuEntry[]) : []),
    ...entries,
  ]);
}

/** Pointer position while the Connect tool has a source: a line follows it (Archi's feedback). */
let connectPointer: { x: number; y: number } | null = null;
let connectFrame = 0;
/** A press on the source that may become a drag to the target (Beam: release completes it). */
let connectPress: { x: number; y: number; moved: boolean } | null = null;

function cancelConnectFeedback() {
  if (connectFrame) cancelAnimationFrame(connectFrame);
  connectFrame = 0;
  connectPointer = null;
  connectPress = null;
}

/** Centre of a connect end (a figure's middle, a connection's midpoint), in view coordinates. */
function endCentre(id: string): [number, number] | null {
  const n = nodeById(id);
  if (n) return [n.x + n.width / 2, n.y + n.height / 2];
  const c = view?.connections.find((c) => c.id === id);
  if (!c || c.points.length < 2) return null;
  const mid = Math.floor((c.points.length - 1) / 2);
  const [a, b] = [c.points[mid], c.points[mid + 1]];
  return [(a[0] + b[0]) / 2, (a[1] + b[1]) / 2];
}

function drawConnectFeedback() {
  connectFrame = 0;
  if (!view || tool.mode !== "connect" || !tool.source || !connectPointer) return;
  const from = endCentre(tool.source);
  if (!from) return;
  const svg = svgFor(view);
  canvas.replaceChildren(svg);
  const ns = "http://www.w3.org/2000/svg";
  const over = nodeAt(connectPointer);
  const conn = over ? undefined : connectionAt(connectPointer, tool.source);
  if (over && over.id !== tool.source) showNestTarget(svg, { target: over });
  else if (conn) {
    const outline = document.createElementNS(ns, "polyline");
    outline.setAttribute("class", "connect-outline");
    outline.setAttribute("points", conn.points.map((q) => q.join(",")).join(" "));
    svg.appendChild(outline);
  }
  const line = document.createElementNS(ns, "line");
  line.setAttribute("class", "reconnect-preview");
  for (const [k, v] of Object.entries({ x1: from[0], y1: from[1], x2: connectPointer.x, y2: connectPointer.y })) line.setAttribute(k, String(v));
  svg.appendChild(line);
}

/**
 * Import and export commands. Formats register themselves here (exchange.ts), so the header
 * drop-downs and every context menu offer the same list.
 */
const importCommands: FileCommand[] = [];
const exportCommands: FileCommand[] = [];

const fileEntries = (cmds: FileCommand[]): MenuEntry[] =>
  cmds.length
    ? cmds.map((c) => ({ label: c.label, action: () => void c.run(), disabled: c.needsModel && !model }))
    : [{ label: t("(none yet)"), disabled: true }];

/** Save As…, where Beam can write into files (story 63); elsewhere it would be the download that Save is. */
const saveAsEntry = (): MenuEntry[] =>
  canSaveInPlace() ? [{ label: t("Save As…"), action: () => void save(true), disabled: !model, hint: "Ctrl+Shift+S" }] : [];

/** The main functions, at the end of every context menu in the app. */
function commonEntries(): MenuEntry[] {
  const h = model ? (model.history() as History) : null;
  return [
    { label: h?.undo ? t("Undo {action}", { action: actionLabel(h.undo) }) : t("Undo"), action: undo, disabled: !h?.undo, hint: "Ctrl+Z" },
    { label: h?.redo ? t("Redo {action}", { action: actionLabel(h.redo) }) : t("Redo"), action: redo, disabled: !h?.redo, hint: "Ctrl+Y" },
    "-",
    { label: t("Find…"), action: () => searchEl.focus(), disabled: !model, hint: "Ctrl+F" },
    { label: t("Find/Replace…"), action: findReplace, disabled: !model, hint: "Ctrl+H" },
    { label: t("Specializations Manager…"), action: () => manageSpecializations(), disabled: !model },
    { label: t("Validate Model"), action: validateModel, disabled: !model },
    { label: t("Compare with File…"), action: () => void comparePanel?.compareWithFile(), disabled: !model },
    { label: t("Merge Versions…"), action: () => void mergeReviews.open(), disabled: !model },
    { label: t("New Release…"), action: () => void releasesPanel?.create(), disabled: !model },
    { label: t("New Model"), action: newModel },
    { label: t("New Model from Template…"), action: () => void newFromTemplate() },
    { label: t("Open…"), action: () => $<HTMLInputElement>("file").click(), hint: "Ctrl+O" },
    { label: t("Save"), action: () => void save(), disabled: !model, hint: "Ctrl+S" },
    ...saveAsEntry(),
    { label: t("Save As Template…"), action: () => void saveAsTemplate(), disabled: !model },
    { label: t("Import"), submenu: fileEntries(importCommands) },
    { label: t("Export"), submenu: fileEntries(exportCommands) },
    "-",
    { label: t("Settings…"), action: () => void openSettings() },
    { label: t("About Beam EA"), action: () => void showAbout() },
  ];
}

/** "About Beam EA": version, what it is, licence and credits. */
function showAbout() {
  const p = (text: string) => Object.assign(document.createElement("p"), { textContent: text });
  return dialog(
    `Beam EA ${__BEAM_VERSION__}`,
    [
      p(
        t(
          "A web ArchiMate modeller that reads and writes Archi's .archimate files without losing data. Archi is its reference: every feature Archi has is checked against real Archi.",
        ),
      ),
      p(t("Versions follow Semantic Versioning (0.MINOR.PATCH before 1.0); what changed is listed in CHANGELOG.md.")),
      p(t("MIT licence. Element hints from Archi (MIT, © Phillip Beauvoir, Jean-Baptiste Sarrodie, The Open Group).")),
      p(
        t("ArchiMate is a registered trademark of The Open Group. Beam is an independent project and not affiliated with The Open Group or the Archi project."),
      ),
    ],
    [{ label: t("Close"), value: "close", primary: true }],
    "about",
  );
}

/** Imports into the open model are looked at first (story 61). */
const importReviews = initImportReviews({
  model: () => model,
  fileName: () => session.fileName,
  read: (f) => session.read(f),
  change: (f) => session.change(f),
  explain: describeError,
  inspect: inspectNow,
  viewpointName,
});

/** Two versions of the open model made into one (story 177). */
const mergeReviews = initMergeReviews({
  model: () => model,
  fileName: () => session.fileName,
  shared: () => collab.shared,
  read: (f) => session.read(f),
  change: (f) => session.change(f),
  explain: describeError,
  viewpointName,
  releases,
});

// ── table export (CSV, Excel) and Settings ──

const tableHost: TableExportHost = {
  model: () => model,
  open: (m, name) => (mayReplace() ? openModel(m, name) : m.free()),
  change: (f) => session.change(f),
  download,
  explain: describeError,
  fileName: () => session.fileName,
  review: (file) => importReviews.open(file),
  scopes: tableScopes,
  openSettings,
  status: (text) => (status.textContent = text),
};

/** Export scopes from the canvas: the open view, and the concepts selected on it. */
function tableScopes(): ScopeChoice[] {
  if (!model || !viewId || !view) return [];
  const out: ScopeChoice[] = [{ label: t("Current view: {name}", { name: view.name || viewId }), items: [viewId] }];
  const concepts = new Set<string>();
  for (const id of selection) {
    const n = view.nodes.find((x) => x.id === id);
    if (n?.element_id) concepts.add(n.element_id);
    const c = view.connections.find((x) => x.id === id);
    if (c?.relationship_id) concepts.add(c.relationship_id);
  }
  if (concepts.size) out.push({ label: t("Selected on the view ({count})", { count: concepts.size }), items: [...concepts] });
  return out;
}

/** "Export to CSV / Excel" for a model tree item (the model itself: the whole model). */
function exportEntries(id: string, kind: string, name: string): MenuEntry[] {
  const scope =
    kind === "model"
      ? undefined
      : { label: t("Only '{name}' ({kind})", { name, kind: kind === "folder" ? t("folder") : kind === "view" ? t("view") : t("concept") }), items: [id] };
  return [
    { label: t("Export to CSV…"), action: () => void exportTablesDialog(tableHost, "csv", scope) },
    { label: t("Export to Excel…"), action: () => void exportTablesDialog(tableHost, "xlsx", scope) },
  ];
}

function registerSettings() {
  addSettingsSection({
    id: "general",
    label: t("General"),
    render: (root) => {
      const picker = document.createElement("select");
      picker.name = "language";
      for (const [code, name] of Object.entries(LANGUAGES)) picker.add(new Option(name, code, false, code === lang));
      picker.addEventListener("change", () => switchLanguage(picker.value));
      const row = document.createElement("label");
      row.className = "opt row";
      row.append(Object.assign(document.createElement("span"), { textContent: t("Language") }), picker);
      root.append(
        row,
        Object.assign(document.createElement("p"), {
          className: "note",
          textContent: t("Changing the language reloads the page; the open model stays only if it is saved."),
        }),
      );
    },
  });
  addSettingsSection({
    id: "canvas",
    label: t("Canvas"),
    render: (root) => {
      const box = (text: string, key: "gridVisible" | "snapToGrid" | "guides" | "spacing" | "lineCurves" | "lineJumps" | "editNewName" | "changeTypeNote") => {
        const l = document.createElement("label");
        l.className = "opt";
        const i = Object.assign(document.createElement("input"), { type: "checkbox", name: key, checked: canvasSettings[key] });
        i.addEventListener("change", () => setCanvasSettings({ [key]: i.checked }));
        l.append(i, ` ${text}`);
        return l;
      };
      const size = document.createElement("select");
      size.name = "gridSize";
      for (const g of [4, 6, 8, 10, 12, 16, 20, 24, 32]) size.add(new Option(String(g), String(g), false, g === canvasSettings.gridSize));
      size.addEventListener("change", () => setCanvasSettings({ gridSize: Number(size.value) }));
      const row = document.createElement("label");
      row.className = "opt row";
      row.append(Object.assign(document.createElement("span"), { textContent: t("Grid Size") }), size);
      root.append(
        box(t("Show Grid"), "gridVisible"),
        box(t("Snap to Grid"), "snapToGrid"),
        box(t("Snap to Alignment Guides"), "guides"),
        box(t("Snap to Equal Spacing"), "spacing"),
        row,
        box(t("Use line curves"), "lineCurves"),
        box(t("Use line jumps for intersecting connections"), "lineJumps"),
        box(t("Edit the name of a new object"), "editNewName"),
        box(t("Note the old type of relationships changed to Association"), "changeTypeNote"),
      );
    },
  });
  addSettingsSection({ id: "export", label: t("Export"), render: renderProfileEditor });
  addSettingsSection({ id: "visualiser", label: t("Visualiser"), render: renderVisualiserSettings });
}

/** Right-click anywhere else in the app: what fits the spot, then the main functions. */
document.addEventListener("contextmenu", (ev) => {
  if (ev.defaultPrevented) return; // canvas and model tree have their own menus
  const target = ev.target as Element;
  // Text fields keep the browser's menu (cut, copy, paste, spelling).
  if (target.closest("input:not([type=checkbox]):not([type=color]), textarea")) return;
  ev.preventDefault();
  const specific: MenuEntry[] = [];
  const paletteItem = target.closest<HTMLElement>(".palette-item");
  if (paletteItem?.dataset.kind) {
    const kind = paletteItem.dataset.kind;
    specific.push({ heading: label(kind) }, { label: t("Place on View…"), action: () => paletteItem.click(), disabled: !viewId });
  } else if (target.closest("#inspector") && inspected && model) {
    const id = inspected;
    specific.push({ label: t("Add Property"), action: () => dispatch({ type: "addProperty", id, key: "", value: "" }) });
  }
  showMenu(ev.clientX, ev.clientY, null, [...specific, ...(specific.length ? (["-"] as MenuEntry[]) : []), ...commonEntries()]);
});

/** Focus the inspector's name field (context menu "Properties"). */
function focusInspector() {
  inspectorEl.querySelector<HTMLInputElement>('[data-field="name"], textarea, input')?.focus();
}

canvas.addEventListener("contextmenu", (ev) => {
  if (!model || !viewId || !view) return;
  ev.preventDefault();
  const target = ev.target as Element;
  const nodeId = target.closest("g.node")?.getAttribute("data-id") ?? null;
  const connId = target.closest(".conn-hit, .conn-label")?.getAttribute("data-id") ?? null;
  const hitId = nodeId ?? connId;
  if (tool.mode !== "select") setTool({ mode: "select" });

  const bend = target.closest("[data-bend]");
  if (bend) {
    const conn = bend.getAttribute("data-bend")!;
    const index = Number(bend.getAttribute("data-index"));
    showMenu(ev.clientX, ev.clientY, null, [
      { label: t("Remove Bendpoint"), action: () => dispatch({ type: "deleteBendpoint", connection: conn, index }) },
      { label: t("Remove All Bendpoints"), action: () => dispatch({ type: "clearBendpoints", connection: conn }) },
    ]);
    return;
  }

  const p = svgPoint(ev);
  if (!hitId) {
    select([]);
    showMenu(ev.clientX, ev.clientY, null, [
      { label: t("Paste Here"), action: () => pasteClip(p), disabled: !clip, hint: "Ctrl+V" },
      { label: t("Paste Special Here"), action: () => pasteClip(p, true), disabled: !clip, hint: "Ctrl+Shift+V" },
      copyAsImageEntry(),
      { label: t("Select All"), action: () => select(view!.nodes.map((n) => n.id)), hint: "Ctrl+A" },
      { label: t("View Properties"), action: () => (inspect(viewId), focusInspector()) },
      { label: t("Zoom and Grid"), submenu: viewEntries(ev) },
      { label: t("Connection Router"), submenu: routerEntries() },
      { label: t("Export View as Image…"), action: () => void exportViewDialog() },
      ...screenEntries(),
      "-",
      ...commonEntries(),
    ]);
    return;
  }
  if (!selection.has(hitId)) select([hitId]);
  const n = nodeById(nodeId);
  const conn = view.connections.find((c) => c.id === connId);
  const concept = n?.element_id ?? conn?.relationship_id ?? null;
  const shown = (n && shownFor(n)) ?? concept;
  const many = selection.size > 1;
  showMenu(ev.clientX, ev.clientY, many ? `${selection.size} selected` : null, [
    { label: t("Rename"), action: () => renameOnCanvas(hitId), disabled: many || !canRename(hitId), hint: "F2" },
    changeTypeEntry(typeHost, selectedConcepts()),
    ...(n?.view_id ? [{ label: t("Open View"), action: () => openView(n.view_id!), disabled: many || !shown }] : []),
    { label: t("Properties"), action: () => (inspect(shown ?? hitId), focusInspector()), disabled: many },
    { label: t("Select in Model Tree"), action: () => revealInTree(shown!), disabled: many || !shown },
    sameTypeEntry(),
    { label: t("Analyse Relations"), action: () => (inspect(concept), showTab("analysis")), disabled: many || !concept },
    { label: t("Show in Visualiser"), action: () => showInVisualiser(concept!), disabled: many || !concept },
    "-",
    {
      label: t("Connect from Here…"),
      action: () => setTool({ mode: "connect", source: n!.id }),
      disabled: many || !n?.element_id,
    },
    ...(conn
      ? [
          {
            label: t("Remove All Bendpoints"),
            action: () => dispatch({ type: "clearBendpoints", connection: conn.id }),
            disabled: many || conn.bendpoints === 0,
          },
        ]
      : []),
    ...(n ? [{ label: t("Arrange"), submenu: arrangeEntries() }] : []),
    { label: t("Connection Router"), submenu: routerEntries() },
    "-",
    { label: t("Copy"), action: copySelection, disabled: !selection.size || (!n && [...selection].every((id) => !nodeById(id))), hint: "Ctrl+C" },
    { label: t("Cut"), action: cutSelection, disabled: !n && [...selection].every((id) => !nodeById(id)), hint: "Ctrl+X" },
    { label: t("Paste"), action: () => pasteClip(), disabled: !clip, hint: "Ctrl+V" },
    { label: t("Paste Special"), action: () => pasteClip(undefined, true), disabled: !clip, hint: "Ctrl+Shift+V" },
    copyAsImageEntry(),
    "-",
    { label: t("Delete from View"), action: deleteFromView, hint: "Del" },
    { label: t("Delete from Model"), action: () => deleteFromModel(), disabled: selectedConcepts().length === 0, hint: "Shift+Del" },
    "-",
    ...commonEntries(),
  ]);
});

$("sidebar").addEventListener("contextmenu", (ev) => {
  const row = (ev.target as Element).closest<HTMLElement>(".item, summary");
  if (!model || !row?.dataset.id) return;
  ev.preventDefault();
  const id = row.dataset.id;
  const kind = row.dataset.kind ?? (row.classList.contains("model") ? "model" : "folder");
  const isConcept = kind !== "view" && kind !== "folder" && kind !== "model";
  // A right click on a selected row keeps the selection; on another row it selects that row.
  inspect(id);
  const name = row.dataset.name ?? row.querySelector(".name")?.textContent ?? row.textContent ?? "";
  // Several rows selected (story 102): the edit commands take them all; the rest is for one row.
  const many = treeSel.size > 1;
  const title = many ? t("{n} selected", { n: treeSel.size }) : null;
  if (kind === "folder") {
    const folderName = name.replace(/ \(\d+\)$/, "");
    const branch = branchEntries(id);
    showMenu(ev.clientX, ev.clientY, title, [
      ...folderEntries(id, row.dataset.folderType ?? "", !!row.dataset.top),
      ...treeEditEntries(),
      "-",
      ...branch,
      "-",
      ...exportEntries(id, kind, folderName),
      "-",
      ...commonEntries(),
    ]);
    return;
  }
  showMenu(ev.clientX, ev.clientY, title, [
    ...(kind === "model" ? ([...branchEntries(null), "-"] as MenuEntry[]) : []),
    ...(kind === "view" ? [{ label: t("Open View"), action: () => openView(id) }, "-" as const] : []),
    ...(isConcept && view
      ? [
          {
            label: t("Select in View"),
            action: () => selectOnView(id),
            disabled: many || (!view.nodes.some((n) => n.element_id === id) && !view.connections.some((c) => c.relationship_id === id)),
          },
        ]
      : []),
    ...(duplicable().length ? [{ label: t("Duplicate"), action: duplicateInTree, hint: "Ctrl+D" }] : []),
    { label: t("Rename"), action: () => editInTree(id), disabled: many, hint: "F2" },
    ...(isConcept ? [changeTypeEntry(typeHost, treeSel.get())] : []),
    { label: t("Properties"), action: focusInspector },
    ...(isConcept
      ? [
          { label: t("Analyse Relations"), action: () => (inspect(id), showTab("analysis")), disabled: many },
          { label: t("Show in Visualiser"), action: () => showInVisualiser(id), disabled: many },
        ]
      : []),
    ...(kind === "model" ? [] : (["-", ...treeEditEntries()] as MenuEntry[])),
    "-",
    ...exportEntries(id, kind, name),
    "-",
    ...commonEntries(),
  ]);
});

/** "New ▸" and folder commands for a folder in the model tree (Archi's tree "New" menu). */
function folderEntries(id: string, folderType: string, top: boolean): MenuEntry[] {
  const types = (ArchiModel.elementTypes() as { kind: string; folder: string }[]).filter((t) => t.folder === folderType);
  const created = (newId: string | undefined) => {
    if (!newId) return;
    revealInTree(newId);
    editInTree(newId);
  };
  const newEntries: MenuEntry[] = [
    { label: t("Folder"), action: () => created(dispatch({ type: "createFolder", parent: id, name: "New Folder" }) as string | undefined) },
    ...(folderType === "diagrams"
      ? [
          {
            label: t("ArchiMate View"),
            action: () => {
              const v = dispatch({ type: "createView", name: "New View", folder: id }) as string | undefined;
              if (v) {
                openView(v);
                created(v);
              }
            },
          },
        ]
      : []),
    ...(types.length ? (["-"] as MenuEntry[]) : []),
    ...types.map((t) => ({
      label: label(t.kind),
      action: () => created(dispatch({ type: "createConcept", kind: t.kind, name: label(t.kind), folder: id }) as string | undefined),
    })),
  ];
  return [
    { label: t("New"), submenu: newEntries },
    { label: t("Rename"), action: () => editInTree(id), disabled: top || treeSel.size > 1, hint: "F2" },
  ];
}

/** The model tree's edit commands for its selection, as Archi's: Cut, Paste (102), Delete (93). */
function treeEditEntries(): MenuEntry[] {
  return [...cutPasteEntries(), { label: t("Delete"), action: () => void deleteFromTree(), disabled: treeTargets().length === 0, hint: "Del" }];
}

/** The selected tree rows Archi can duplicate: elements and views (`DuplicateCommandHandler.canDuplicate`). */
const duplicable = () =>
  treeSel.get().filter((id) => {
    const kind = treeSel.info(id)?.kind;
    return !!kind && kind !== "model" && kind !== "folder" && !kind.endsWith("Relationship");
  });

/** Archi's Duplicate (story 90d): copied views open, the copies are selected. */
function duplicateInTree() {
  const ids = duplicable();
  const copies = ids.length ? (dispatch({ type: "duplicate", ids }) as string[] | undefined) : undefined;
  if (!copies?.length) return;
  copies.filter((id) => viewNames.has(id)).forEach(openView);
  selectInTree(copies);
}

/** "Change Type ▸" (story 97); afterwards the new concepts are selected in the tree, as the old ones were. */
const typeHost: ChangeTypeHost = {
  inspect: (id) => model!.inspect(id) as Inspection,
  groups: () => ArchiModel.magicGroups() as MagicGroup[],
  conversions: (ids, kind) => model!.typeChangeConversions(ids, kind),
  relationshipTypes: (ids) => model!.relationshipTypeChoices(ids),
  dispatch,
  note: () => canvasSettings.changeTypeNote,
  changed: (ids) => {
    inspect(ids[0]);
    treeSel.set(ids);
  },
};

/** Selected tree rows a tree command can take: not the model, not a top-level folder (Archi's canDelete). */
function treeTargets(): string[] {
  return treeSel.get().filter((id) => !treeSel.info(id)?.top);
}

/**
 * The model tree's Delete (story 93): the selected concepts, views and user folders leave the
 * model in one step, after Archi's question (naming the views they appear in). The row before
 * the first one is selected afterwards, as in Archi.
 */
async function deleteFromTree(ids = treeTargets()) {
  if (!model || ids.length === 0) return;
  const views = model.viewsReferencing(ids).map((v) => viewNames.get(v) ?? v);
  if (!(await confirmTreeDelete(views))) return;
  const before = treeSel.rowsBefore(ids[0]);
  if (!dispatchOk({ type: "deleteModelObjects", ids })) return;
  const next = before.find((id) => treeSel.info(id));
  if (next) inspect(next);
}

canvas.addEventListener("pointerdown", (ev) => {
  if (ev.button === 1 || (ev.button === 0 && spaceDown)) {
    ev.preventDefault(); // no autoscroll with the middle button
    pan = { x: ev.clientX, y: ev.clientY, left: canvas.scrollLeft, top: canvas.scrollTop };
    canvas.classList.add("panning");
    canvas.setPointerCapture(ev.pointerId);
    return;
  }
  if (!model || !viewId || !view || ev.button !== 0) return;
  closeMenu();
  const target = ev.target as Element;
  const p = svgPoint(ev);
  const handle = target.closest("[data-handle]")?.getAttribute("data-handle");
  const nodeId = target.closest("g.node")?.getAttribute("data-id") ?? null;
  const connId = target.closest(".conn-hit, .conn-label")?.getAttribute("data-id") ?? null;

  if (tool.mode === "create") {
    const kind = tool.kind;
    if (!tool.sticky) setTool({ mode: "select" });
    createAt(kind, p);
    return;
  }

  if (tool.mode === "connect") {
    // Either end may be a relationship's connection (Archi allows associations from and to
    // relationships, and notes attached to them).
    // A selection handle on top counts as the figure or connection under it.
    const under = nodeId || connId ? null : (nodeAt(p)?.id ?? connectionAt(p, tool.source ?? "")?.id ?? null);
    const clicked = nodeId ?? (connId !== tool.source ? connId : null) ?? under;
    if (tool.source) {
      magicConnect(ev, tool.source, clicked, p);
    } else if (clicked) {
      setTool({ mode: "connect", source: clicked, sticky: tool.sticky });
      // Releasing over a target after a drag completes the connection too (beyond Archi).
      connectPress = { x: ev.clientX, y: ev.clientY, moved: false };
    }
    // A first click on empty space starts nothing; the tool stays (GEF).
    return;
  }

  if (tool.mode === "format") {
    formatClick(nodeId ?? connId ?? nodeAt(p)?.id ?? connectionAt(p, "")?.id ?? null);
    return;
  }

  const endHandle = target.closest<SVGElement>("[data-end]");
  const bend = target.closest<SVGElement>("[data-bend], [data-bend-new]");
  if (endHandle) {
    drag = { type: "end", conn: endHandle.getAttribute("data-conn")!, source: endHandle.getAttribute("data-end") === "source", x0: p.x, y0: p.y, dx: 0, dy: 0 };
  } else if (bend) {
    const insert = bend.hasAttribute("data-bend-new");
    const conn = bend.getAttribute(insert ? "data-bend-new" : "data-bend")!;
    // The handle in the middle lies over the label: a double-click there means the label.
    if (doubleClick(ev, conn) && onText(conn, p)) {
      editOnCanvas(conn);
      return;
    }
    drag = { type: "bend", conn, index: Number(bend.getAttribute("data-index")), insert, x0: p.x, y0: p.y, dx: 0, dy: 0 };
  } else if (handle) {
    const dir = HANDLE_DIRS[target.closest("[data-dir]")?.getAttribute("data-dir") ?? "se"] ?? SOUTH | EAST;
    drag = { type: "resize", id: handle, dir, x0: p.x, y0: p.y, dx: 0, dy: 0 };
  } else if (nodeId) {
    if (doubleClick(ev, nodeId)) {
      openObject(nodeId, p);
      return;
    }
    // GEF SelectEditPartTracker: a press on an unselected figure selects it at once (Shift or
    // Ctrl adds it); on a selected one the choice waits for the release, so a multi-selection can
    // be dragged. Released without dragging: Ctrl deselects it, Shift makes it the primary
    // selection, no key makes it the only one.
    const toggle = ev.ctrlKey || ev.metaKey;
    if (!selection.has(nodeId)) {
      select(ev.shiftKey || toggle ? [...selection, nodeId] : [nodeId]);
      clickSelect = null;
    } else {
      clickSelect = { id: nodeId, mode: toggle ? "toggle" : ev.shiftKey ? "append" : "only" };
      inspectSelection();
    }
    const ids = topSelected();
    // The grabbed figure, or its selected ancestor that actually moves.
    let primary = nodeById(nodeId);
    while (primary && !ids.includes(primary.id)) primary = nodeById(primary.parent_id);
    drag = { type: "move", ids, primary: primary?.id ?? ids[0], moving: descendantsOf(new Set(ids)), x0: p.x, y0: p.y, dx: 0, dy: 0 };
  } else if (connId) {
    if (doubleClick(ev, connId)) {
      openObject(connId, p);
      return;
    }
    // A click on the label of a selected connection edits its name (story 94).
    if (selection.has(connId) && !ev.shiftKey && !ev.ctrlKey && !ev.metaKey) clickToEdit(connId, p);
    select(ev.shiftKey ? [...selection, connId] : [connId]);
  } else {
    // Empty canvas: marquee (GEF MarqueeSelectionTool; Ctrl toggles, Shift appends).
    drag = { type: "marquee", mode: ev.ctrlKey || ev.metaKey ? "toggle" : ev.shiftKey ? "append" : "replace", x0: p.x, y0: p.y, dx: 0, dy: 0 };
  }
  if (drag) canvas.setPointerCapture(ev.pointerId);
});

let previewFrame = 0;

/**
 * The open view as the core draws it with some objects moved or resized. The figures that stay
 * where they are keep their data, so only the dragged ones are drawn again (`svgFor`).
 */
function previewView(preview: Record<string, unknown>): RenderView {
  const v = model!.renderViewPreview(viewId!, preview) as RenderView;
  const before = new Map(view!.nodes.map((n) => [n.id, n]));
  const nodes = v.nodes.map((n) => {
    const o = before.get(n.id);
    return o && o.x === n.x && o.y === n.y && o.width === n.width && o.height === n.height ? o : n;
  });
  return { ...v, nodes };
}

/**
 * Live drag feedback: the view is re-rendered by the core with the dragged objects moved or
 * resized, so connections (and nested objects) follow the pointer as in Archi.
 */
function drawPreview(p: { x: number; y: number }) {
  previewFrame = 0;
  const d = drag;
  if (!d || !model || !viewId || !view) return;
  if (d.type === "end") {
    // The other end stays; a dashed line follows the pointer, the object under it is outlined.
    const c = view.connections.find((c) => c.id === d.conn);
    const svg = svgFor(view);
    canvas.replaceChildren(svg);
    if (!c) return;
    const fixed = d.source ? c.points[c.points.length - 1] : c.points[0];
    const line = document.createElementNS("http://www.w3.org/2000/svg", "line");
    line.setAttribute("class", "reconnect-preview");
    line.setAttribute("x1", String(fixed[0]));
    line.setAttribute("y1", String(fixed[1]));
    line.setAttribute("x2", String(d.x0 + d.dx));
    line.setAttribute("y2", String(d.y0 + d.dy));
    svg.appendChild(line);
    const at = { x: d.x0 + d.dx, y: d.y0 + d.dy };
    const over = nodeAt(at);
    if (over) showNestTarget(svg, { target: over });
    else {
      // An end over another connection: outline that connection.
      const c = connectionAt(at, d.conn);
      if (c) {
        const outline = document.createElementNS("http://www.w3.org/2000/svg", "polyline");
        outline.setAttribute("class", "connect-outline");
        outline.setAttribute("points", c.points.map((q) => q.join(",")).join(" "));
        svg.appendChild(outline);
      }
    }
    return;
  }
  if (d.type === "marquee") {
    // Archi's MarqueeSelectionFigure: a dashed black-and-white rectangle.
    const svg = svgFor(view);
    canvas.replaceChildren(svg);
    const r = marqueeRect(d);
    const rect = document.createElementNS("http://www.w3.org/2000/svg", "rect");
    rect.setAttribute("class", "marquee");
    for (const [k, v] of Object.entries(r)) rect.setAttribute(k, String(v));
    svg.appendChild(rect);
    return;
  }
  if (d.type === "bend") {
    // The core routes the connection with the dragged bendpoint (Archi's anchors).
    const t = bendTarget(d);
    if (!t) return;
    canvas.replaceChildren(svgFor(previewView({ [d.conn]: { dx: 0, dy: 0, bend: { index: d.index, insert: d.insert, x: t.x, y: t.y } } })));
    return;
  }
  const preview: Record<string, { dx: number; dy: number; dw?: number; dh?: number }> = {};
  if (d.type === "move") for (const id of d.ids) preview[id] = { dx: d.dx, dy: d.dy };
  else if (d.rect) preview[d.id] = { dx: d.rect.dx, dy: d.rect.dy, dw: d.rect.dw, dh: d.rect.dh };
  const scroll = { left: canvas.scrollLeft, top: canvas.scrollTop };
  const svg = svgFor(previewView(preview));
  canvas.replaceChildren(svg);
  canvas.scrollLeft = scroll.left;
  canvas.scrollTop = scroll.top;
  if (d.type === "move") showNestTarget(svg, nestTarget(d, p));
}

canvas.addEventListener("pointermove", (ev) => {
  if (pan) {
    canvas.scrollLeft = pan.left - (ev.clientX - pan.x);
    canvas.scrollTop = pan.top - (ev.clientY - pan.y);
    return;
  }
  if (tool.mode === "connect" && tool.source) {
    connectPointer = svgPoint(ev);
    if (connectPress && Math.hypot(ev.clientX - connectPress.x, ev.clientY - connectPress.y) >= 3) connectPress.moved = true;
    if (!connectFrame) connectFrame = requestAnimationFrame(drawConnectFeedback);
    return;
  }
  if (!drag) return;
  const p = svgPoint(ev);
  const raw = { dx: Math.round(p.x - drag.x0), dy: Math.round(p.y - drag.y0) };
  // GEF's drag threshold is in screen pixels.
  if (!drag.started && Math.abs(raw.dx * zoom) < 3 && Math.abs(raw.dy * zoom) < 3) return;
  drag.started = true;
  const snapped = snapDrag(drag, p, raw, snapSettings(ev));
  drag.dx = snapped.dx;
  drag.dy = snapped.dy;
  dragGuides = snapped.guides;
  dragGaps = snapped.gaps ?? [];
  if (drag.type === "resize") drag.rect = snapped.rect;
  if (!previewFrame) previewFrame = requestAnimationFrame(() => drawPreview(p));
});

// ───────────────────────── snapping (GEF via core snap.rs) ─────────────────────────

interface Guide {
  vertical: boolean;
  at: number;
}
interface Gap {
  horizontal: boolean;
  from: number;
  to: number;
  at: number;
}
interface Snapped {
  correction: { x: number; y: number; width: number; height: number };
  guides: Guide[];
  spacing: Gap[];
}
type SnapSettings = { grid: number | null; geometry: boolean; spacing: boolean };

// draw2d PositionConstants.
const NORTH = 1;
const SOUTH = 4;
const WEST = 8;
const EAST = 16;
const HANDLE_DIRS: Record<string, number> = { n: NORTH, s: SOUTH, e: EAST, w: WEST, ne: NORTH | EAST, nw: NORTH | WEST, se: SOUTH | EAST, sw: SOUTH | WEST };

/** A change of a figure's bounds: location and size deltas. */
type RectDelta = { dx: number; dy: number; dw: number; dh: number };

/** Moving the `dir` edges by `d`; the opposite edges stay. */
function edgeDelta(dir: number, d: { dx: number; dy: number }): RectDelta {
  const r = { dx: 0, dy: 0, dw: 0, dh: 0 };
  if (dir & WEST) {
    r.dx = d.dx;
    r.dw = -d.dx;
  }
  if (dir & EAST) r.dw = d.dx;
  if (dir & NORTH) {
    r.dy = d.dy;
    r.dh = -d.dy;
  }
  if (dir & SOUTH) r.dh = d.dy;
  return r;
}

/** Keep the 20 x 15 minimum (Beam's resize minimum), moving the dragged edge, not the fixed one. */
function clampSize(n: Box, dir: number, r: RectDelta): RectDelta {
  const out = { ...r };
  if (n.width + out.dw < 20) {
    const fix = 20 - (n.width + out.dw);
    out.dw += fix;
    if (dir & WEST) out.dx -= fix;
  }
  if (n.height + out.dh < 15) {
    const fix = 15 - (n.height + out.dh);
    out.dh += fix;
    if (dir & NORTH) out.dy -= fix;
  }
  return out;
}

/** Guides and equal-spacing gaps the current drag snapped to (absolute), drawn by the preview. */
let dragGuides: Guide[] = [];
let dragGaps: Gap[] = [];

/** What snaps now: Archi's preferences; Alt held = no snapping (GEF `MODIFIER_NO_SNAPPING`). */
function snapSettings(ev: { altKey: boolean }): SnapSettings | null {
  if (ev.altKey) return null;
  const s = { grid: canvasSettings.snapToGrid ? canvasSettings.gridSize : null, geometry: canvasSettings.guides, spacing: canvasSettings.spacing };
  return s.grid || s.geometry || s.spacing ? s : null;
}

type Box = { x: number; y: number; width: number; height: number };
const relBox = (n: Box, o: { x: number; y: number }, dw = 0, dh = 0): Box => ({ x: n.x - o.x, y: n.y - o.y, width: n.width + dw, height: n.height + dh });

/** Other figures in a container (GEF snaps to siblings only), relative to it. */
function siblingBoxes(container: RenderNode | undefined, exclude: Set<string>): Box[] {
  const origin = container ?? { x: 0, y: 0 };
  return (view?.nodes ?? []).filter((n) => (n.parent_id ?? undefined) === container?.id && !exclude.has(n.id)).map((n) => relBox(n, origin));
}

/**
 * Snap a move or resize delta like Archi: in the coordinates of the container the figure goes
 * into (GEF asks the target edit part for its snap helper), alignment guides first, then the grid.
 */
function snapDrag(
  d: Drag,
  p: { x: number; y: number },
  raw: { dx: number; dy: number },
  s: SnapSettings | null,
): { dx: number; dy: number; guides: Guide[]; gaps?: Gap[]; rect?: RectDelta } {
  if (d.type === "resize") {
    const n = nodeById(d.id)!;
    const container = nodeById(n.parent_id);
    const origin = container ?? { x: 0, y: 0 };
    let rect = edgeDelta(d.dir, raw);
    let guides: Guide[] = [];
    if (s) {
      const moved = { x: n.x - origin.x + rect.dx, y: n.y - origin.y + rect.dy, width: n.width + rect.dw, height: n.height + rect.dh };
      const r = ArchiModel.snapResize(moved, d.dir, siblingBoxes(container, new Set([n.id])), s) as Snapped;
      const c = r.correction;
      rect = { dx: rect.dx + c.x, dy: rect.dy + c.y, dw: rect.dw + c.width, dh: rect.dh + c.height };
      guides = r.guides.map((g) => ({ vertical: g.vertical, at: g.at + (g.vertical ? origin.x : origin.y) }));
    }
    rect = clampSize(n, d.dir, { dx: Math.round(rect.dx), dy: Math.round(rect.dy), dw: Math.round(rect.dw), dh: Math.round(rect.dh) });
    return { ...raw, guides, rect };
  }
  if (!s || d.type !== "move") return { ...raw, guides: [] };
  const container = containerAt(p, d.moving);
  const origin = container ?? { x: 0, y: 0 };
  const moved = d.ids.map((id) => nodeById(id)!).filter(Boolean);
  const primary = nodeById(d.primary) ?? moved[0];
  const x1 = Math.min(...moved.map((n) => n.x));
  const y1 = Math.min(...moved.map((n) => n.y));
  const joint = { x: x1, y: y1, width: Math.max(...moved.map((n) => n.x + n.width)) - x1, height: Math.max(...moved.map((n) => n.y + n.height)) - y1 };
  const shift = (b: Box) => ({ ...relBox(b, origin), x: b.x - origin.x + raw.dx, y: b.y - origin.y + raw.dy });
  const r = ArchiModel.snapMove(shift(primary), shift(joint), siblingBoxes(container, d.moving), s) as Snapped;
  return {
    dx: Math.round(raw.dx + r.correction.x),
    dy: Math.round(raw.dy + r.correction.y),
    guides: r.guides.map((g) => ({ vertical: g.vertical, at: g.at + (g.vertical ? origin.x : origin.y) })),
    gaps: r.spacing.map((g) => ({
      ...g,
      from: g.from + (g.horizontal ? origin.x : origin.y),
      to: g.to + (g.horizontal ? origin.x : origin.y),
      at: g.at + (g.horizontal ? origin.y : origin.x),
    })),
  };
}

/** Deepest object (any kind) under a point. */
/** The topmost connection within 5 screen pixels of `p` (its click area), other than `except`. */
function connectionAt(p: { x: number; y: number }, except: string): RenderConnection | undefined {
  const near = (c: RenderConnection) =>
    c.points.slice(1).some(([x2, y2], i) => {
      const [x1, y1] = c.points[i];
      const len = (x2 - x1) ** 2 + (y2 - y1) ** 2;
      const k = len ? Math.max(0, Math.min(1, ((p.x - x1) * (x2 - x1) + (p.y - y1) * (y2 - y1)) / len)) : 0;
      return Math.hypot(p.x - (x1 + k * (x2 - x1)), p.y - (y1 + k * (y2 - y1))) <= 5 / zoom;
    });
  return [...(view?.connections ?? [])].reverse().find((c) => c.id !== except && near(c));
}

function nodeAt(p: { x: number; y: number }): RenderNode | undefined {
  return [...(view?.nodes ?? [])].filter((n) => p.x >= n.x && p.x <= n.x + n.width && p.y >= n.y && p.y <= n.y + n.height).sort((a, b) => b.depth - a.depth)[0];
}

/** The dragged bendpoint's position (absolute, rounded) and the connection's polyline with it. */
function bendTarget(d: Extract<Drag, { type: "bend" }>): { c: RenderConnection; x: number; y: number } | null {
  const c = view?.connections.find((c) => c.id === d.conn);
  if (!c) return null;
  const pts = c.points;
  // A fanned straight connection (FanRouter point, no stored bendpoints): the new one starts there.
  const fanned = pts.length - 2 !== c.bendpoints;
  const base =
    d.insert && fanned ? pts[1] : d.insert ? [(pts[d.index][0] + pts[d.index + 1][0]) / 2, (pts[d.index][1] + pts[d.index + 1][1]) / 2] : pts[d.index + 1];
  return { c, x: Math.round(base[0] + d.dx), y: Math.round(base[1] + d.dy) };
}

/**
 * Container a move would drop into, or `null` if every dragged object stays in its parent (a plain
 * move). Like GEF, the pointer position decides; `{ target: undefined }` = onto the view.
 */
function nestTarget(d: Extract<Drag, { type: "move" }>, p: { x: number; y: number }): { target: RenderNode | undefined } | null {
  const target = containerAt(p, d.moving);
  const stays = d.ids.every((id) => (nodeById(id)?.parent_id ?? undefined) === target?.id);
  return stays ? null : { target };
}

function showNestTarget(svg: SVGSVGElement, t: { target: RenderNode | undefined } | null) {
  svg.querySelector(".nest-target")?.remove();
  if (!t) return;
  const r = document.createElementNS("http://www.w3.org/2000/svg", "rect");
  r.setAttribute("class", "nest-target");
  const n = t.target;
  // Onto the view: outline the visible canvas area.
  const box = n
    ? { x: n.x, y: n.y, w: n.width, h: n.height }
    : { x: (canvas.scrollLeft + 3) / zoom, y: (canvas.scrollTop + 3) / zoom, w: (canvas.clientWidth - 6) / zoom, h: (canvas.clientHeight - 6) / zoom };
  r.setAttribute("x", String(box.x - 3));
  r.setAttribute("y", String(box.y - 3));
  r.setAttribute("width", String(box.w + 6));
  r.setAttribute("height", String(box.h + 6));
  svg.appendChild(r);
}

canvas.addEventListener("pointerup", (ev) => {
  if (pan) {
    pan = null;
    canvas.classList.remove("panning");
    return;
  }
  if (connectPress) {
    // A drag from the source released over a target or empty space: the second click.
    const press = connectPress;
    connectPress = null;
    if (press.moved && tool.mode === "connect" && tool.source) {
      const p = svgPoint(ev);
      const over = nodeAt(p)?.id ?? connectionAt(p, tool.source)?.id ?? null;
      if (over !== tool.source) magicConnect(ev, tool.source, over, p);
    }
    return;
  }
  const d = drag;
  drag = null;
  dragGuides = [];
  dragGaps = [];
  if (previewFrame) cancelAnimationFrame(previewFrame);
  previewFrame = 0;
  // A drag is not the first half of a double click.
  if (d?.started) lastClick = { id: "", time: 0 };
  const pending = clickSelect;
  clickSelect = null;
  if (d?.type === "marquee") {
    // A plain click on the empty canvas clears the selection; with Shift or Ctrl it stays.
    if (d.started) marqueeSelect(d);
    else if (d.mode === "replace") select([]);
    else draw();
    return;
  }
  if (!d || !d.started || (d.dx === 0 && d.dy === 0)) {
    if (d?.type === "bend" && !d.started) clickToEdit(d.conn, svgPoint(ev));
    if (pending && !d?.started) {
      const rest = [...selection].filter((id) => id !== pending.id);
      select(pending.mode === "toggle" ? rest : pending.mode === "append" ? [...rest, pending.id] : [pending.id]);
      if (pending.mode === "only") clickToEdit(pending.id, svgPoint(ev));
      // Before the drag threshold nothing was previewed: the press drew what is selected.
    } else if (d?.started) draw();
    return;
  }
  if (d.type === "end") {
    // An end can also be dropped on another connection (relationship to or from a relationship).
    const p = svgPoint(ev);
    const over = nodeAt(p)?.id ?? connectionAt(p, d.conn)?.id;
    if (over) dispatch({ type: "reconnect", connection: d.conn, object: over, sourceEnd: d.source });
    else draw();
  } else if (d.type === "bend") {
    const t = bendTarget(d);
    if (t) dispatch({ type: d.insert ? "createBendpoint" : "moveBendpoint", connection: d.conn, index: d.index, x: t.x, y: t.y });
  } else if (d.type === "move") {
    const nest = nestTarget(d, svgPoint(ev));
    if (nest) {
      void nestInto(nest.target, d.ids, d.dx, d.dy);
      return;
    }
    const changes = d.ids.map((id) => {
      const n = nodeById(id)!;
      const parent = nodeById(n.parent_id);
      const at = relative({ x: n.x + d.dx, y: n.y + d.dy }, parent);
      return { id, x: at.x, y: at.y, width: n.width, height: n.height };
    });
    dispatch({ type: "setBounds", changes });
  } else if (d.rect) {
    const n = nodeById(d.id)!;
    const r = d.rect;
    const at = relative({ x: n.x + r.dx, y: n.y + r.dy }, nodeById(n.parent_id));
    dispatch({ type: "setBounds", changes: [{ id: d.id, x: at.x, y: at.y, width: n.width + r.dw, height: n.height + r.dh }] });
  }
});

/** Rename (F2, the menu) the selected figure or connection in place; a junction, which shows no name, in the tree. */
function renameOnCanvas(id: string) {
  const n = nodeById(id);
  if (n?.element_kind === "Junction") {
    revealInTree(n.element_id!);
    editInTree(n.element_id!);
  } else editOnCanvas(id);
}

const canRename = (id: string) => canEditOnCanvas(id) || nodeById(id)?.element_kind === "Junction";

const treeDrop: TreeDropHost = {
  elements: (parent, items) => model!.dropElements(parent, items),
  nesting: (parent, elements) => model!.nestingOptions(parent, elements) as NestOption[],
  ask: askNestedRelations,
  inspect: (id) => model!.inspect(id) as Inspection,
  dispatch,
  select,
};

// Drop onto the view: items from the model tree / search results, or a new element from the palette.
canvas.addEventListener("dragover", (ev) => {
  const types = ev.dataTransfer?.types ?? [];
  if (viewId && (draggedFor(viewId).length || types.includes(PALETTE_MIME))) {
    ev.preventDefault();
    if (ev.dataTransfer) ev.dataTransfer.dropEffect = "copy";
    canvas.classList.add("drop-target");
  }
});
canvas.addEventListener("dragleave", () => canvas.classList.remove("drop-target"));
canvas.addEventListener("drop", (ev) => {
  canvas.classList.remove("drop-target");
  if (!viewId || !canvas.querySelector("svg")) return;
  const p = svgPoint(ev);
  const newKind = ev.dataTransfer?.getData(PALETTE_MIME);
  if (newKind) {
    ev.preventDefault();
    setTool({ mode: "select" });
    createAt(newKind, p);
    return;
  }
  const items = draggedFor(viewId);
  if (!items.length) return;
  ev.preventDefault();
  const parent = containerAt(p);
  const into = parent?.element_id ? displayName(parent) : null;
  void dropTreeItems(treeDrop, items, parent?.id ?? viewId, relative(p, parent), wantsConnections(ev), into);
});

document.addEventListener("keydown", (ev) => {
  if (ev.key === "Tab") clickedButton = null;
  // Behind a modal dialog nothing happens, also when its focused control is gone or disabled and the page gets the key.
  if (document.querySelector("dialog:modal") || (ev.target as Element).closest("input, select, textarea, dialog")) return;
  const mod = ev.ctrlKey || ev.metaKey;
  if (mod && ev.key.toLowerCase() === "o") {
    ev.preventDefault();
    $<HTMLInputElement>("file").click();
    return;
  }
  if (!model) return;
  if (treeFocused() && treeKey(ev)) {
    ev.preventDefault();
    return;
  }
  // Model tree: Expand / Collapse the selected folder, or everything when the model is selected
  // (Eclipse's Expand All M1+Numpad*, Collapse All M1+M2+Numpad/, which Archi's tree binds).
  if (mod && (ev.code === "NumpadMultiply" || (ev.shiftKey && ev.code === "NumpadDivide"))) {
    const branch = selectedBranch();
    if (branch !== undefined) {
      ev.preventDefault();
      tree.setBranchOpen(branch, ev.code === "NumpadMultiply");
      return;
    }
  }
  if (viewActionKey(ev)) {
    ev.preventDefault();
    return;
  }
  // The visualiser has its own keys; undo, redo, save and search work everywhere.
  if (pane === "visualiser" && !(mod && "zysfh".includes(ev.key.toLowerCase()))) {
    if (visualiserKey(ev)) ev.preventDefault();
    return;
  }
  if (pane === "compare" && comparePanel?.views.key(ev)) {
    ev.preventDefault();
    return;
  }
  // Zoom keys (GEF: M1+= / M1++ in, M1+- out; Archi: M1+0 actual size); the browser's own zoom stays off.
  if (mod && (ev.key === "=" || ev.key === "+")) {
    ev.preventDefault();
    zoomIn();
    return;
  }
  if (mod && ev.key === "-") {
    ev.preventDefault();
    zoomOut();
    return;
  }
  if (mod && ev.key === "0") {
    ev.preventDefault();
    setZoom(1);
    return;
  }
  if (ev.key === " " && !mod) {
    // Space presses the focused button, unless it has the focus from a click and the pointer is on the
    // canvas now, to pan it.
    const button = (ev.target as Element).closest("button, summary");
    if (button && (button !== clickedButton || !canvas.matches(":hover"))) return;
    ev.preventDefault();
    spaceDown = true;
    canvas.classList.add("pan-ready");
    return;
  }
  if (view && (arrangeKey(ev) || nudge(ev))) {
    ev.preventDefault();
    return;
  }
  if (mod && ev.key.toLowerCase() === "z" && !ev.shiftKey) {
    ev.preventDefault();
    undo();
  } else if (mod && (ev.key.toLowerCase() === "y" || (ev.key.toLowerCase() === "z" && ev.shiftKey))) {
    ev.preventDefault();
    redo();
  } else if (mod && ev.key.toLowerCase() === "a" && view) {
    ev.preventDefault();
    select(view.nodes.map((n) => n.id));
  } else if (mod && ev.key.toLowerCase() === "c") {
    ev.preventDefault();
    copySelection();
  } else if (mod && ev.key.toLowerCase() === "x") {
    ev.preventDefault();
    cutSelection();
  } else if (mod && ev.key.toLowerCase() === "v") {
    ev.preventDefault();
    pasteClip(undefined, ev.shiftKey);
  } else if (mod && ev.key.toLowerCase() === "s") {
    ev.preventDefault();
    void save(ev.shiftKey);
  } else if (mod && ev.key.toLowerCase() === "f") {
    ev.preventDefault();
    searchEl.focus();
  } else if (mod && ev.key.toLowerCase() === "h") {
    ev.preventDefault();
    findReplace();
  } else if (ev.key === "F2" && !mod && selection.size === 1) {
    ev.preventDefault();
    renameOnCanvas([...selection][0]);
  } else if (ev.key === "Delete" || ev.key === "Backspace") {
    ev.preventDefault();
    if (ev.shiftKey) deleteFromModel();
    else deleteFromView();
  } else if (ev.key === "Escape") {
    closeMenu();
    selection.clear();
    setTool({ mode: "select" });
    inspectSelection();
  }
});

document.addEventListener("keyup", (ev) => {
  if (ev.key === " ") {
    spaceDown = false;
    canvas.classList.remove("pan-ready");
  }
});

// Ctrl + mouse wheel zooms around the pointer (GEF MouseWheelZoomHandler). Trackpad pinches come
// as many small ctrl+wheel events, so steps are taken per 50 units of delta.
let wheelDelta = 0;
canvas.addEventListener(
  "wheel",
  (ev) => {
    if (!(ev.ctrlKey || ev.metaKey) || !view) return;
    ev.preventDefault();
    wheelDelta += ev.deltaY;
    if (Math.abs(wheelDelta) < 50) return;
    if (wheelDelta < 0) zoomIn(ev);
    else zoomOut(ev);
    wheelDelta = 0;
  },
  { passive: false },
);

document.addEventListener("pointerdown", (ev) => {
  // The canvas manages its own menus (the connect menu opens on a canvas pointerdown).
  if (menuOpen() && !inMenu(ev.target as Node) && !canvas.contains(ev.target as Node)) closeMenu();
});
window.addEventListener("blur", closeMenu);

const undo = () => sayUndone(session.undo());

function sayUndone(labelDone: string | undefined) {
  if (labelDone) hint.textContent = t("Undid {action}", { action: actionLabel(labelDone) });
}

function redo() {
  const labelDone = session.redo();
  if (labelDone) hint.textContent = t("Redid {action}", { action: actionLabel(labelDone) });
}

// ───────────────────────── layout ─────────────────────────

const LAYOUT_KEY = "beam.layout";

/** Panel sizes (CSS variables) remembered per browser; storage may be unavailable. */
function saveLayout() {
  const style = document.documentElement.style;
  const sizes = Object.fromEntries(
    ["--sidebar-width", "--palette-width", "--inspector-height"].map((v) => [v, style.getPropertyValue(v)] as const).filter(([, v]) => v),
  );
  try {
    localStorage.setItem(LAYOUT_KEY, JSON.stringify(sizes));
  } catch {
    // Private mode or blocked storage: sizes just are not remembered.
  }
}

function restoreLayout() {
  try {
    const sizes = JSON.parse(localStorage.getItem(LAYOUT_KEY) ?? "{}") as Record<string, string>;
    for (const [k, v] of Object.entries(sizes)) document.documentElement.style.setProperty(k, v);
  } catch {
    // Ignore unreadable storage.
  }
}

/**
 * Splitters: drag to resize the model tree and palette (width) and the inspector (height).
 * Double-click restores the default size.
 */
function initResizers() {
  const bars: { bar: HTMLElement; panel: HTMLElement; cssVar: string; axis: "x" | "y"; dir: number; min: number; max: () => number }[] = [
    ...[...document.querySelectorAll<HTMLElement>(".splitter")].map((bar) => ({
      bar,
      panel: $(bar.dataset.panel!),
      cssVar: bar.dataset.var!,
      axis: "x" as const,
      dir: Number(bar.dataset.dir),
      min: 140,
      max: () => window.innerWidth * 0.45,
    })),
    { bar: $("inspector-resize"), panel: inspectorEl, cssVar: "--inspector-height", axis: "y", dir: -1, min: 80, max: () => window.innerHeight * 0.7 },
  ];
  for (const b of bars) {
    b.bar.addEventListener("pointerdown", (ev) => {
      ev.preventDefault();
      b.bar.setPointerCapture(ev.pointerId);
      b.bar.classList.add("dragging");
      const start = b.axis === "x" ? ev.clientX : ev.clientY;
      // The inspector's height is shared by every bottom tab; measure the one that is shown.
      const shown = b.axis === "y" ? (document.querySelector<HTMLElement>("#bottom-tabs ~ section:not([hidden])") ?? b.panel) : b.panel;
      const rect = shown.getBoundingClientRect();
      const size0 = b.axis === "x" ? rect.width : rect.height;
      const move = (e: PointerEvent) => {
        const delta = ((b.axis === "x" ? e.clientX : e.clientY) - start) * b.dir;
        const size = Math.round(Math.min(Math.max(size0 + delta, b.min), b.max()));
        document.documentElement.style.setProperty(b.cssVar, `${size}px`);
      };
      const up = () => {
        b.bar.removeEventListener("pointermove", move);
        b.bar.removeEventListener("pointerup", up);
        b.bar.classList.remove("dragging");
        saveLayout();
        draw();
      };
      b.bar.addEventListener("pointermove", move);
      b.bar.addEventListener("pointerup", up);
    });
    b.bar.addEventListener("dblclick", () => {
      document.documentElement.style.removeProperty(b.cssVar);
      saveLayout();
      draw();
    });
  }
}

// ───────────────────────── load / save ─────────────────────────

/** Offer a file for download. */
export function download(name: string, content: BlobPart, type: string) {
  const a = document.createElement("a");
  a.href = URL.createObjectURL(new Blob([content], { type }));
  a.download = name;
  a.click();
  setTimeout(() => URL.revokeObjectURL(a.href), 1000);
}

/** Save into the opened file, or as a download where the browser cannot (story 63). */
const save = initSave({
  model: () => model,
  fileName: () => session.fileName,
  file: () => autosave.file,
  onlyDownload: () => collab.shared || session.broken !== null,
  download: (name, bytes) => download(name, bytes, "application/octet-stream"),
  saved,
  savedState() {
    const version = model?.savedVersion();
    const state = version === undefined ? undefined : model!.modelAt(version);
    if (!state) return null;
    try {
      return { label: t("the model as last saved (version {n})", { n: version! }), bytes: state.toBytes() };
    } finally {
      state.free();
    }
  },
  merge: (base, theirs, merged) => mergeReviews.openWith(base, theirs, merged),
});

function saved(version: number, file: KeptFile | null) {
  autosave.setFile(file);
  if (file) {
    session.rename(file.handle.name);
    status.textContent = t("Saved {name}", { name: file.handle.name });
  }
  // Changed while the file was written: what came after is not in it, and the model stays unsaved.
  if (model?.version() === version) {
    session.markSaved();
    autosave.noteSaved();
  } else void autosave.flush();
  // Ask the browser not to evict the kept copies under storage pressure (Chromium decides
  // itself, Firefox may ask the user): after a save, when the user cares about the model.
  void navigator.storage?.persist?.().catch(() => undefined);
  updateButtons();
}

const randomSeed = () => crypto.getRandomValues(new BigUint64Array(1))[0];

/** Unsaved changes in the open model may be thrown away? */
function mayReplace(): boolean {
  if (collab.shared) return collab.mayLeave();
  return !model || !(model.history() as History).dirty || confirm(t("The open model has unsaved changes. Discard them?"));
}

/** Open a model from text (the sample) or file bytes (plain XML or Archi's ZIP archive with images). */
function load(content: string | Uint8Array, name: string, file: KeptFile | null = null) {
  if (!mayReplace()) return;
  let next: ArchiModel;
  try {
    next = typeof content === "string" ? ArchiModel.fromXml(content, randomSeed()) : ArchiModel.fromBytes(content, randomSeed());
  } catch (e) {
    status.textContent = t("Could not load {name}: {error}", { name, error: String(e) });
    return;
  }
  openModel(next, name);
  autosave.setFile(file);
}

/** Open with the browser's picker, so that Save can write into the file; `false`: it cannot be shown here. */
async function openWithPicker(): Promise<boolean> {
  const handle = await pickToOpen();
  if (handle === "unavailable") return false;
  if (!handle) return true;
  try {
    const { bytes, file } = await readFile(handle);
    load(bytes, handle.name, file);
  } catch (e) {
    status.textContent = t("Could not load {name}: {error}", { name: handle.name, error: String(e) });
  }
  return true;
}

// ───────────────────────── templates (Archi .architemplate) ─────────────────────────

/** Ask for one local file. */
function pickFile(accept: string): Promise<File | null> {
  return new Promise((resolve) => {
    const input = Object.assign(document.createElement("input"), { type: "file", accept });
    input.addEventListener("change", () => resolve(input.files?.[0] ?? null));
    input.addEventListener("cancel", () => resolve(null));
    input.click();
  });
}

/** Archi's "New Model From Template…": pick an .architemplate, see its name, description and key thumbnail. */
async function newFromTemplate() {
  if (!mayReplace()) return;
  const file = await pickFile(".architemplate");
  if (!file) return;
  const bytes = new Uint8Array(await file.arrayBuffer());
  let info: { name: string; description: string; key_thumbnail: string | null };
  try {
    info = ArchiModel.templateInfo(bytes) as typeof info;
  } catch (e) {
    hint.textContent = describeError(e);
    return;
  }
  const body: (HTMLElement | string)[] = [Object.assign(document.createElement("p"), { className: "tpl-name", textContent: info.name || file.name })];
  if (info.description) body.push(Object.assign(document.createElement("p"), { className: "tpl-description", textContent: info.description }));
  const thumb = info.key_thumbnail ? ArchiModel.templateFile(bytes, info.key_thumbnail) : undefined;
  let url: string | null = null;
  if (thumb) {
    url = URL.createObjectURL(new Blob([thumb], { type: "image/png" }));
    body.push(Object.assign(document.createElement("img"), { className: "tpl-thumb", src: url, alt: t("Template preview") }));
  }
  const answer = await dialog(
    t("New Model from Template"),
    body,
    [
      { label: t("Cancel"), value: "cancel" },
      { label: t("Create"), value: "create", primary: true },
    ],
    "template",
  );
  if (url) URL.revokeObjectURL(url);
  if (answer !== "create") return;
  try {
    const m = ArchiModel.fromTemplate(bytes, randomSeed());
    openModel(m, "new model.archimate");
  } catch (e) {
    hint.textContent = describeError(e);
  }
}

/**
 * Archi's "Save As Template…": name, description, thumbnails (the open view first as the key
 * thumbnail, then up to 49 more views; `ITemplate.MAX_THUMBNAILS` = 50). Downloads an .architemplate.
 */
async function saveAsTemplate() {
  if (!model) return;
  const s = model.summary() as Summary;
  const name = Object.assign(document.createElement("input"), { value: s.name, required: true });
  name.dataset.field = "tpl-name";
  const description = document.createElement("textarea");
  description.dataset.field = "tpl-description";
  description.rows = 4;
  const thumbs = Object.assign(document.createElement("input"), { type: "checkbox", checked: true });
  const row = (text: string, el: HTMLElement) => {
    const l = document.createElement("label");
    l.className = "field";
    l.append(text, el);
    return l;
  };
  const check = document.createElement("label");
  check.append(thumbs, " " + t("Include thumbnails of the views"));
  const answer = await dialog(
    t("Save As Template"),
    [row(t("Name"), name), row(t("Description"), description), check],
    [
      { label: t("Cancel"), value: "cancel" },
      { label: t("Save"), value: "save", primary: true },
    ],
    "template",
  );
  if (answer !== "save") return;
  const pngs: number[][] = [];
  if (thumbs.checked) {
    const views = (JSON.parse(model.treeViews()) as TreeRow[]).map((v) => v.id);
    const order = viewId ? [viewId, ...views.filter((v) => v !== viewId)] : views;
    for (const id of order.slice(0, 50)) {
      const blob = await thumbnailPng(model.renderView(id) as RenderView, imageDataUrl);
      pngs.push(Array.from(new Uint8Array(await blob.arrayBuffer())));
    }
  }
  const bytes = model.saveAsTemplate(name.value.trim() || s.name, description.value, pngs, Date.now(), randomSeed());
  download(`${(name.value.trim() || s.name || "template").replace(/[\/:*?"<>|]/g, "_")}.architemplate`, bytes, "application/zip");
}
function newModel() {
  if (!mayReplace()) return;
  const m = ArchiModel.newModel("(new model)", randomSeed());
  m.markSaved();
  openModel(m, "new model.archimate");
}

/** Make `next` the open model. */
function openModel(next: ArchiModel, name: string) {
  // The last changes of the model that goes are kept first (taken from it right now).
  void autosave.flush();
  session.open(next, name);
}

// ───────────────────────── autosave and recent models (backlog 52) ─────────────────────────

const COPY_KEY = "beam.copy";

/** The copy this tab has open, so a reload of the tab opens it again (sessionStorage is per tab). */
function rememberCopy(id: string) {
  try {
    sessionStorage.setItem(COPY_KEY, id);
  } catch {
    // Storage blocked: a reload offers the copy instead.
  }
}

/** The page reloads in the new language; the model comes back from its working copy, written first. */
function switchLanguage(code: string) {
  void autosave.flush().finally(() => setLanguage(code));
}

const shortTime = (ms: number) => new Date(ms).toLocaleString(lang, { dateStyle: "short", timeStyle: "short" });

function autosaveWritten(meta: CopyMeta) {
  if (meta.id !== autosave.copyId) return;
  rememberCopy(meta.id);
  const el = $("autosave");
  el.classList.remove("warn");
  el.textContent = t("Autosaved");
  el.title = t("Kept in this browser at {time}. Recent ▾ lists the models kept here.", { time: new Date(meta.updated).toLocaleTimeString(lang) });
  el.dataset.version = String(meta.version);
}

async function autosaveFailed(e: AutosaveError) {
  const el = $("autosave");
  el.classList.add("warn");
  el.textContent = t("Autosave stopped");
  el.title = e.message;
  const quota = e.kind === "quota";
  await dialog(
    quota ? t("Browser storage is full") : t("Autosave failed"),
    [
      para(t("Autosave has stopped: changes from now on are not kept in this browser.")),
      para(
        quota
          ? t("Save the model as a file to keep them. Clearing the list under Recent ▾ or deleting releases frees space.")
          : t("Save the model as a file to keep them. Error: {error}", { error: e.message }),
      ),
    ],
    [{ label: t("OK"), value: "ok", primary: true }],
    "autosave-failed",
  );
}

/** Open a kept copy with its tabs; `waitMs` for a reloading page to let go of it. */
async function openKept(id: string, waitMs = 0): Promise<boolean> {
  let result: "ok" | "locked" | "missing";
  try {
    result = await autosave.open(id, waitMs);
  } catch (e) {
    hint.textContent = t("Could not restore the kept model: {error}", { error: describeError(e) });
    return false;
  }
  if (result === "locked") hint.textContent = t("This model is open in another tab.");
  if (result !== "ok") return false;
  const kept = autosave.meta;
  if (kept?.tabs) tabs.restoreTabs(kept.tabs, (view) => viewNames.has(view));
  if (kept) autosaveWritten(kept);
  rememberCopy(id);
  status.textContent = t("Restored {name}", { name: session.fileName });
  return true;
}

/**
 * At start: a reload opens this tab's copy again (also after a language switch or a crash of the
 * tab). Otherwise unsaved changes that a closed or crashed tab left behind are offered.
 */
async function restoreAtStart() {
  let last: string | null = null;
  try {
    last = sessionStorage.getItem(COPY_KEY);
  } catch {
    // Storage blocked.
  }
  // A duplicated tab finds the copy held by the tab it came from, and gets the offer instead.
  if (last && (await openKept(last, 3000))) return;
  let entries;
  try {
    entries = (await autosave.library()).filter((e) => !e.current && !e.elsewhere && unsaved(e.meta));
  } catch (e) {
    console.warn("Beam: the models kept in this browser cannot be read", e);
    return;
  }
  const first = entries[0];
  if (!first) return;
  const body = [
    para(t("Beam kept unsaved changes to {name} in this browser, last changed {time}.", { name: first.meta.fileName, time: shortTime(first.meta.updated) })),
  ];
  if (entries.length > 1) body.push(para(t("Recent ▾ lists {count} more models with unsaved changes.", { count: entries.length - 1 })));
  const answer = await dialog(
    t("Restore unsaved changes?"),
    body,
    [
      { label: t("Discard Changes"), value: "discard" },
      { label: t("Later"), value: "later" },
      { label: t("Restore"), value: "restore", primary: true },
    ],
    "restore-dialog",
  );
  if (answer === "restore") await openKept(first.meta.id);
  else if (answer === "discard") await autosave.discard(first.meta.id);
}

async function recentEntries(): Promise<MenuEntry[]> {
  const entries = await autosave.library().catch(() => []);
  if (entries.length === 0) return [{ label: t("No models kept in this browser yet"), disabled: true }];
  const items: MenuEntry[] = entries.map((e) => ({
    label: `${e.meta.fileName} — ${e.meta.modelName}${e.elsewhere ? " " + t("(open in another tab)") : ""}`,
    hint: unsaved(e.meta) ? t("{time} · unsaved", { time: shortTime(e.meta.updated) }) : shortTime(e.meta.updated),
    checked: e.current,
    disabled: e.current || e.elsewhere,
    action: () => {
      if (mayReplace()) void openKept(e.meta.id);
    },
  }));
  return [{ heading: t("Kept in this browser") }, ...items, "-", { label: t("Clear List…"), action: () => void clearLibrary() }];
}

/** Remove the kept copies no tab has open. */
async function clearLibrary() {
  const entries = (await autosave.library()).filter((e) => !e.current && !e.elsewhere);
  if (entries.length === 0) return;
  if (entries.some((e) => unsaved(e.meta)) && !confirm(t("Remove the models kept in this browser? Their unsaved changes are lost."))) return;
  for (const e of entries) await autosave.discard(e.meta.id);
  status.textContent = t("Removed {count} kept models", { count: entries.length });
}

/** What earlier changes of the same step affect: they are shown together with the last one. */
let waiting: Affected | null = null;

/** Every change to the open model refreshes the UI; another model resets it first. */
function onChange(change: Change) {
  // A damaged file was opened or came in (159): say what the core repaired.
  if (change.kind !== "broken" && session.model) void tellRepairs(JSON.parse(session.model.takeRepairs()) as RepairedId[], change.kind === "open");
  if (change.kind === "open") queryPanel?.reset();
  else {
    queryPanel?.modelChanged();
    comparePanel?.modelChanged();
    mergeReviews.modelChanged();
  }
  if (change.kind === "open") {
    waiting = null;
    importReviews.reset();
    mergeReviews.reset();
    showOpenedModel();
    // Last: closing a comparison closes its editor tab, which needs the new model.
    comparePanel?.reset();
    releasesPanel?.reset();
  } else if (change.kind === "broken") void showBroken(change.label);
  else {
    const affected: Affected = waiting
      ? {
          rows: change.rows && waiting.rows && [...new Set([...waiting.rows, ...change.rows])],
          rules: change.rules || waiting.rules,
          keys: change.keys || waiting.keys,
          texts: change.texts || waiting.texts,
        }
      : change;
    // The core is ahead: the next change is told right after this one.
    if (session.model && session.model.version() > change.version) {
      waiting = affected;
      return;
    }
    waiting = null;
    refresh(affected);
    updateButtons();
  }
}

/**
 * The core failed inside (a Rust panic, backlog 51): its state can no longer be trusted, so editing
 * has stopped. Offer to save what it still holds, or to reload: the reload opens the working copy,
 * which autosave (52) stopped writing at the failure.
 */
async function showBroken(message: string) {
  console.error("Beam core failure:", message);
  hint.textContent = t("Editing has stopped after an internal error");
  const answer = await dialog(
    t("Internal error"),
    [
      para(t("Beam ran into an internal error and stopped editing, so the model cannot be damaged further.")),
      para(t("Reload the page to go on with the model as it was autosaved before the error, or save a copy of the model as it is now.")),
    ],
    [
      { label: t("Save a Copy"), value: "save", primary: true },
      { label: t("Reload"), value: "reload" },
    ],
    "broken-dialog",
  );
  if (answer === "save") {
    try {
      const name = session.fileName.replace(/\.archimate$/i, "") + " (copy).archimate";
      download(name, session.model!.toBytes(), "application/octet-stream");
    } catch (e) {
      hint.textContent = t("The copy could not be written: {error}", { error: String(e) });
    }
  } else if (answer === "reload") location.reload();
}

/** The UI for a model that was just opened: nothing of the previous one is left. */
function showOpenedModel() {
  resetValidator();
  resetVisualiser();
  model = session.model;
  // The old model's view is gone: nothing may draw it before the tabs are reset.
  viewId = null;
  view = null;
  liveKey = null;
  zoom = 1;
  zoomLevelBtn.textContent = "100%";
  inspected = null;
  selection.clear();
  setTool({ mode: "select" });
  // No model's tree is shown: this one's is built new, with its small folders open.
  modelId = null;
  issues = [];
  refresh();
  // Like Beam always did: the first view opens; the visualiser tab stays as the user left it.
  const firstView = tree.data.firstView();
  tabs.resetTabs(firstView ? [firstView] : [], tabsStarted ? tabs.visualiserOpen() : true);
  tabsStarted = true;
  saveBtn.disabled = false;
  showValidator();
}

async function main() {
  await init();
  session.subscribe(onChange);
  setViewpoints(ArchiModel.viewpoints() as Viewpoint[]);
  $("beam-version").textContent = __BEAM_VERSION__;
  // UI language: the static page, then the picker (switching reloads the page).
  document.documentElement.lang = lang;
  translateStatic();
  const picker = $<HTMLSelectElement>("language");
  for (const [code, name] of Object.entries(LANGUAGES)) picker.add(new Option(name, code, false, code === lang));
  picker.addEventListener("change", () => switchLanguage(picker.value));
  buildPalette(
    paletteEl,
    [
      { kind: "Note", folder: "view" },
      { kind: "Group", folder: "view" },
      { kind: "Legend", folder: "view" },
      ...(ArchiModel.elementTypes() as { kind: string; folder: string }[]),
    ],
    {
      pick: (kind, sticky) => {
        if (!model || !viewId) {
          hint.textContent = t("Open a view first");
          return;
        }
        setTool(!sticky && tool.mode === "create" && tool.kind === kind ? { mode: "select" } : { mode: "create", kind, sticky });
      },
      hover: (kind) => renderHint($("hints"), hintFor(kind)),
    },
  );
  $<HTMLInputElement>("file").addEventListener("change", async (ev) => {
    const input = ev.target as HTMLInputElement;
    const file = input.files?.[0];
    if (file) load(new Uint8Array(await file.arrayBuffer()), file.name);
    input.value = "";
  });
  // The button and the menu's Open… both click this input.
  let classic = false;
  $("file").addEventListener("click", (ev) => {
    if (classic || !canSaveInPlace()) return;
    ev.preventDefault();
    void openWithPicker().then((shown) => {
      if (shown) return;
      // Not while this click is still going on: the input would not take another one.
      classic = true;
      setTimeout(() => $("file").click());
    });
  });
  $("sample").addEventListener("click", () => load(sampleXml, "basic.archimate"));
  $("recent-menu").addEventListener("click", (ev) => {
    const button = ev.currentTarget as HTMLElement;
    void recentEntries().then((entries) => showMenuBelow(button, entries));
  });
  saveBtn.addEventListener("click", () => void save());
  $("import-menu").addEventListener("click", (ev) => showMenuBelow(ev.currentTarget as HTMLElement, fileEntries(importCommands)));
  $("export-menu").addEventListener("click", (ev) => {
    const saveAs = saveAsEntry();
    showMenuBelow(ev.currentTarget as HTMLElement, [...saveAs, ...(saveAs.length ? (["-"] as const) : []), ...fileEntries(exportCommands)]);
  });
  $("new-model").addEventListener("click", newModel);
  $("settings").addEventListener("click", () => void openSettings());
  registerExchange(tableHost, importCommands, exportCommands);
  exportCommands.unshift(
    { label: t("Model to CSV…"), needsModel: true, run: () => void exportTablesDialog(tableHost, "csv") },
    { label: t("Model to Excel…"), needsModel: true, run: () => void exportTablesDialog(tableHost, "xlsx") },
  );
  registerSettings();
  tabs.initTabs($("editor-area"), tabsHost);
  $("tree-expand").addEventListener("click", () => tree.setBranchOpen(null, true));
  $("tree-collapse").addEventListener("click", () => tree.setBranchOpen(null, false));
  initVisualiser($("visualiser"), {
    model: () => model,
    inspected: () => inspected,
    inspect,
    revealInTree,
    analyse: (id) => (inspect(id), showTab("analysis")),
    dispatch: (command) => {
      const result = session.dispatch(command);
      if (!result.ok) throw new Error(describeRefusal(result.error));
      return result.value;
    },
    viewCreated: (id) => {
      openView(id);
      revealInTree(id);
    },
    exportImage: (v) => void exportViewDialog(v),
    copyImage: (v) => void copyAsImage(v),
    openSettings: (section) => void openSettings(section),
    imageUrl: (path) => session.imageUrl(path),
    elementTypes: ArchiModel.elementTypes() as { kind: string; folder: string }[],
    relationshipTypes: ArchiModel.relationshipTypes(),
    viewpoints: ArchiModel.viewpoints() as { id: string; name: string }[],
  });
  openQueryPanel();
  openComparePanel();
  openReleasesPanel();
  importCommands.push({ label: t("Compare with File…"), needsModel: true, run: () => comparePanel?.compareWithFile() });
  importCommands.push({ label: t("Merge Versions…"), needsModel: true, run: () => mergeReviews.open() });
  const scripts = initScriptConsole($("scripts"), {
    model: () => (model ? { xml: model.toXml(), id: (model.summary() as { id: string }).id } : null),
    applyChanges: (changes, id) => (model ? session.change((m) => m.applyChanges(changes, "Script", id)) : 0),
    explain: (e) => {
      // `changed`: the result belongs to a model that is not open any more.
      const text = e instanceof Error ? e.message : String(e);
      return text.startsWith('{"error":"changed"') ? t("another model was opened meanwhile") : describeError(e);
    },
    selection: () => (selection.size ? [...selection] : inspected ? [inspected] : []),
    saveAs: (name, xml) => download(name, xml, "application/xml"),
    download: (name, bytes, type) => download(name, bytes, type),
  });
  document.querySelectorAll<HTMLElement>("#bottom-tabs [data-tab]").forEach((b) => b.addEventListener("click", () => showTab(b.dataset.tab!)));
  exportCommands.push({ label: t("View as Image…"), needsModel: true, run: () => void exportViewDialog() });
  importCommands.push({
    label: "jArchi Script…",
    run: () => {
      showTab("scripts");
      $<HTMLInputElement>("scripts").querySelector<HTMLInputElement>("[data-open-files]")?.click();
    },
  });
  void scripts;
  undoBtn.addEventListener("click", undo);
  redoBtn.addEventListener("click", redo);
  deleteViewBtn.addEventListener("click", deleteFromView);
  deleteModelBtn.addEventListener("click", () => deleteFromModel());
  $("tool-select").addEventListener("click", () => setTool({ mode: "select" }));
  // Format Painter: a double-click on its button clears what it picked up (Archi's palette entry).
  $("tool-format").addEventListener("click", (ev) => {
    if (ev.detail > 1) setPrimed(null, $("tool-format"));
    setTool({ mode: "format" });
  });
  // Shift+click or a double-click keeps the tool after a connection (Archi's palette listener).
  $("tool-connect").addEventListener("click", (ev) => setTool({ mode: "connect", source: null, sticky: ev.shiftKey || ev.detail > 1 }));
  $("zoom-in").addEventListener("click", () => zoomIn());
  $("zoom-out").addEventListener("click", () => zoomOut());
  zoomLevelBtn.addEventListener("click", () => showMenuBelow(zoomLevelBtn, zoomEntries()));
  $("grid-menu").addEventListener("click", (ev) => showMenuBelow(ev.currentTarget as HTMLElement, gridEntries()));
  $("arrange-menu").addEventListener("click", (ev) => showMenuBelow(ev.currentTarget as HTMLElement, arrangeEntries()));

  // Search & filter.
  let timer = 0;
  searchEl.addEventListener("input", () => {
    clearTimeout(timer);
    timer = window.setTimeout(runSearch, 120);
  });
  searchEl.addEventListener("keydown", (ev) => {
    if (ev.key === "Escape") clearSearch();
  });
  for (const e of [checks.name, checks.doc, checks.prop, keySelect, scopeSelect]) e.addEventListener("change", runSearch);
  const toggle = $("filter-toggle");
  toggle.addEventListener("click", () => {
    const f = $("filter");
    f.hidden = !f.hidden;
    toggle.setAttribute("aria-expanded", String(!f.hidden));
  });
  $("f-clear").addEventListener("click", clearSearch);

  restoreLayout();
  initResizers();
  window.addEventListener("beforeunload", (ev) => {
    if (collab.shared ? collab.pending > 0 : model && (model.history() as History).dirty) ev.preventDefault();
  });
  // Leaving or hiding the page writes what autosave has not written yet; a crash loses at most
  // the last two seconds (REL-2).
  window.addEventListener("pagehide", () => void autosave.flush());
  document.addEventListener("visibilitychange", () => {
    if (document.visibilityState === "hidden") void autosave.flush();
  });
  status.textContent = t("Ready.");
  // A /m/<id> address opens a shared model from the server instead of the copy kept in the browser.
  if (!(await collab.start())) await restoreAtStart();
}

void main();
