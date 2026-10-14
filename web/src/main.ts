import init, { ArchiModel } from "./pkg/archimate";
import sampleXml from "../../tests/fixtures/basic.archimate?raw";
import { renderSvg, type RenderNode, type RenderView } from "./render";

interface TreeNode {
  id: string;
  name: string;
  kind: string;
  children: TreeNode[];
}

interface Summary {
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
  reason: string;
}

interface History {
  undo: string | null;
  redo: string | null;
  dirty: boolean;
}

interface Created {
  concept: string | null;
  diagram: string;
}

type Tool = { mode: "select" } | { mode: "create"; kind: string } | { mode: "connect"; source: string | null };

interface NestOption {
  element: string;
  kinds: string[];
}

type Drag =
  /** `moving`: the dragged objects and everything nested in them (never a drop target). */
  | { type: "move"; ids: string[]; moving: Set<string>; x0: number; y0: number; dx: number; dy: number }
  | { type: "resize"; id: string; x0: number; y0: number; dx: number; dy: number };

const $ = <T extends HTMLElement>(id: string) => document.getElementById(id) as T;
const status = $("status");
const hint = $("hint");
const treeEl = $("tree");
const canvas = $("canvas");
const saveBtn = $<HTMLButtonElement>("save");
const undoBtn = $<HTMLButtonElement>("undo");
const redoBtn = $<HTMLButtonElement>("redo");
const deleteViewBtn = $<HTMLButtonElement>("delete-view");
const deleteModelBtn = $<HTMLButtonElement>("delete-model");
const palette = $<HTMLSelectElement>("palette");

let model: ArchiModel | null = null;
let fileName = "model.archimate";
let viewId: string | null = null;
let view: RenderView | null = null;
let issues: Issue[] = [];
let invalid = new Set<string>();
let selection = new Set<string>();
let tool: Tool = { mode: "select" };
let drag: Drag | null = null;

const REASON_TEXT: Record<string, string> = {
  "not-allowed": "not allowed between these types",
  "dangling-reference": "points to a missing concept",
  "unknown-type": "unknown type",
  "own-endpoint": "attached to its own endpoint",
  "junction-indirect": "invalid through the junction",
  "junction-mixed-types": "mixed relationship types on a junction",
};

const FOLDER_LABEL: Record<string, string> = {
  strategy: "Strategy",
  business: "Business",
  application: "Application",
  technology: "Technology & Physical",
  motivation: "Motivation",
  implementation_migration: "Implementation & Migration",
  other: "Other",
};

const label = (kind: string) => kind.replace(/Relationship$/, "").replace(/([a-z])([A-Z])/g, "$1 $2");
const isElementKind = (kind: string) => kind !== "folder" && kind !== "view" && !kind.endsWith("Relationship");

// ───────────────────────── rendering ─────────────────────────

function nodeById(id: string | null): RenderNode | undefined {
  return id === null ? undefined : view?.nodes.find((n) => n.id === id);
}

function draw() {
  if (!model || !viewId) return;
  view = model.renderView(viewId) as RenderView;
  // Drop selected ids that no longer exist (after undo/delete).
  const ids = new Set([...view.nodes.map((n) => n.id), ...view.connections.map((c) => c.id)]);
  selection = new Set([...selection].filter((id) => ids.has(id)));
  canvas.replaceChildren(
    renderSvg(view, {
      invalid,
      selected: selection,
      connectSource: tool.mode === "connect" ? tool.source : null,
      minWidth: canvas.clientWidth,
      minHeight: canvas.clientHeight,
    }),
  );
  treeEl.querySelectorAll(".view").forEach((e) => e.classList.toggle("active", (e as HTMLElement).dataset.id === viewId));
  updateButtons();
}

function updateButtons() {
  const h = model ? (model.history() as History) : null;
  undoBtn.disabled = !h?.undo;
  redoBtn.disabled = !h?.redo;
  undoBtn.title = h?.undo ? `Undo ${h.undo} (Ctrl+Z)` : "Undo (Ctrl+Z)";
  redoBtn.title = h?.redo ? `Redo ${h.redo} (Ctrl+Y)` : "Redo (Ctrl+Y)";
  document.title = `${h?.dirty ? "• " : ""}${fileName} — Beam`;
  deleteViewBtn.disabled = selection.size === 0;
  deleteModelBtn.disabled = selectedConcepts().length === 0;
}

function buildProblems() {
  if (issues.length === 0) return;
  const d = document.createElement("details");
  d.className = "problems";
  d.open = true;
  const s = document.createElement("summary");
  s.textContent = `Problems (${issues.length})`;
  d.appendChild(s);
  for (const i of issues) {
    const div = document.createElement("div");
    div.className = "problem";
    div.textContent = `${label(i.relationship_kind)}: ${i.source_name} → ${i.target_name}`;
    const why = document.createElement("small");
    why.textContent = REASON_TEXT[i.reason] ?? i.reason;
    div.appendChild(why);
    d.appendChild(div);
  }
  treeEl.appendChild(d);
}

function buildTree(nodes: TreeNode[], parent: HTMLElement, open: Set<string>, firstView: { id?: string }) {
  for (const n of nodes) {
    if (n.kind === "folder") {
      const d = document.createElement("details");
      d.dataset.id = n.id;
      d.open = open.has(n.id) || (open.size === 0 && nodes.length < 12);
      const s = document.createElement("summary");
      s.textContent = `${n.name} (${n.children.length})`;
      d.appendChild(s);
      buildTree(n.children, d, open, firstView);
      parent.appendChild(d);
    } else {
      const div = document.createElement("div");
      div.className = n.kind === "view" ? "item view" : invalid.has(n.id) ? "item invalid" : "item";
      div.textContent = n.name || `(${label(n.kind)})`;
      div.title = label(n.kind);
      div.dataset.id = n.id;
      if (n.kind === "view") {
        firstView.id ??= n.id;
        div.addEventListener("click", () => {
          viewId = n.id;
          selection.clear();
          draw();
        });
      } else if (isElementKind(n.kind)) {
        div.draggable = true;
        div.addEventListener("dragstart", (e) => e.dataTransfer?.setData("application/x-beam-element", n.id));
      }
      parent.appendChild(div);
    }
  }
}

/** Re-read everything from the model after a change (tree, problems, status, view). */
function refresh() {
  if (!model) return;
  const s = model.summary() as Summary;
  issues = model.validate() as Issue[];
  invalid = new Set(issues.map((i) => i.relationship_id));
  status.textContent =
    `${s.name} — ${s.elements} elements, ${s.relationships} relationships, ${s.views} views` +
    (issues.length ? ` — ⚠ ${issues.length} invalid relationship${issues.length === 1 ? "" : "s"}` : "");
  const open = new Set([...treeEl.querySelectorAll<HTMLDetailsElement>("details[data-id]")].filter((d) => d.open).map((d) => d.dataset.id!));
  treeEl.replaceChildren();
  buildProblems();
  const firstView: { id?: string } = {};
  buildTree(model.tree() as TreeNode[], treeEl, open, firstView);
  viewId ??= firstView.id ?? null;
  if (viewId) draw();
  else canvas.replaceChildren();
  updateButtons();
}

// ───────────────────────── editing helpers ─────────────────────────

function describeError(e: unknown): string {
  const msg = e instanceof Error ? e.message : String(e);
  try {
    const err = JSON.parse(msg);
    if (err.error === "not-allowed") return `Archi doesn't allow that: ${REASON_TEXT[err.violation?.reason] ?? err.violation?.reason}`;
    if (err.error === "not-found") return `Not found: ${err.id}`;
    if (err.error === "missing-folder") return `The model has no "${err.folder}" folder`;
    return err.error;
  } catch {
    return msg;
  }
}

/** Run an edit; on error explain it in the hint line. */
function edit<T>(fn: (m: ArchiModel) => T): T | undefined {
  if (!model) return undefined;
  try {
    const result = fn(model);
    hint.textContent = "";
    refresh();
    return result;
  } catch (e) {
    hint.textContent = describeError(e);
    return undefined;
  }
}

function setTool(t: Tool) {
  tool = t;
  $("tool-select").classList.toggle("active", t.mode === "select");
  $("tool-connect").classList.toggle("active", t.mode === "connect");
  if (t.mode !== "create") palette.value = "";
  canvas.classList.toggle("tool-create", t.mode === "create");
  canvas.classList.toggle("tool-connect", t.mode === "connect");
  hint.textContent =
    t.mode === "create" ? `Click on the view to place a ${label(t.kind)}`
    : t.mode === "connect" ? (t.source ? "Now click the target element" : "Click the source element")
    : "";
  closeMenu();
  draw();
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
  edit((m) => m.deleteFromView(viewId!, ids));
}

function deleteFromModel() {
  const concepts = selectedConcepts();
  if (concepts.length === 0) return;
  const ok = confirm(
    `Delete ${concepts.length} concept${concepts.length === 1 ? "" : "s"} from the model?\n\n` +
      "Their relationships and every appearance in all views are deleted too. You can undo this.",
  );
  if (ok) edit((m) => m.deleteFromModel(concepts));
}

// ───────────────────────── canvas interaction ─────────────────────────

function svgPoint(ev: MouseEvent): { x: number; y: number } {
  const svg = canvas.querySelector("svg")!;
  const r = svg.getBoundingClientRect();
  return { x: ev.clientX - r.left, y: ev.clientY - r.top };
}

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
    title.textContent = "Nested Elements Relationship";
    const msg = document.createElement("p");
    msg.textContent =
      rows.length === 1
        ? `Select a relationship type if you wish to create a new relationship between '${parentName}' and '${rows[0].name}'.`
        : `Select a relationship type if you wish to create new relationships between '${parentName}' and the following elements.`;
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
    ok.textContent = "OK";
    ok.className = "primary";
    const none = document.createElement("button");
    none.value = "none";
    none.textContent = "None";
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
    const options = model.nestingOptions(target.id, nested.map((n) => n.element_id!)) as NestOption[];
    const rows = nested.flatMap((n) => {
      const o = options.find((o) => o.element === n.element_id);
      return o ? [{ child: n.id, name: displayName(n), kinds: o.kinds }] : [];
    });
    relations = await askNestedRelations(displayName(target), rows);
  }
  edit((m) => m.nest(target?.id ?? viewId!, moves, relations));
}

/** ARM choice for one element placed into `parent` (palette create or drop from the tree). */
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

let menu: HTMLElement | null = null;

function closeMenu() {
  menu?.remove();
  menu = null;
}

function showRelationshipMenu(ev: MouseEvent, sourceId: string, targetId: string) {
  const source = nodeById(sourceId)!;
  const target = nodeById(targetId)!;
  if (!source.element_id || !target.element_id) {
    hint.textContent = "Relationships connect two ArchiMate elements";
    return;
  }
  const kinds = model!.validRelationships(source.element_id, target.element_id) as string[];
  if (kinds.length === 0) {
    hint.textContent = `Archi allows no relationship from ${source.name || label(source.element_kind ?? "")} to ${target.name || label(target.element_kind ?? "")}`;
    tool = { mode: "connect", source: null };
    draw();
    return;
  }
  closeMenu();
  menu = document.createElement("div");
  menu.className = "menu";
  menu.style.left = `${ev.clientX + 4}px`;
  menu.style.top = `${ev.clientY + 4}px`;
  const title = document.createElement("div");
  title.className = "title";
  title.textContent = `${source.name} → ${target.name}`;
  menu.appendChild(title);
  for (const kind of kinds) {
    const b = document.createElement("button");
    b.textContent = label(kind);
    b.addEventListener("click", () => {
      closeMenu();
      tool = { mode: "connect", source: null };
      const created = edit((m) => m.createConnection(viewId!, sourceId, targetId, kind) as Created);
      if (created) {
        selection = new Set([created.diagram]);
        draw();
      }
      hint.textContent = "Click the source element (Esc to stop connecting)";
    });
    menu.appendChild(b);
  }
  document.body.appendChild(menu);
}

canvas.addEventListener("pointerdown", (ev) => {
  if (!model || !viewId || !view || ev.button !== 0) return;
  closeMenu();
  const target = ev.target as Element;
  const p = svgPoint(ev);
  const handle = target.closest("[data-handle]")?.getAttribute("data-handle");
  const nodeId = target.closest("g.node")?.getAttribute("data-id") ?? null;
  const connId = target.closest(".conn-hit")?.getAttribute("data-id") ?? null;

  if (tool.mode === "create") {
    const parent = containerAt(p);
    const at = relative(p, parent);
    const kind = tool.kind;
    const name = kind === "Junction" ? "" : label(kind);
    setTool({ mode: "select" });
    void askForNewChild(parent, name, () => model!.nestingOptionsForNew(parent!.id, kind) as string[]).then((relation) => {
      const created = edit((m) => m.createElement(parent?.id ?? viewId!, kind, name, at.x, at.y, relation) as Created);
      if (created) {
        selection = new Set([created.diagram]);
        draw();
      }
    });
    return;
  }

  if (tool.mode === "connect") {
    if (!nodeId) {
      setTool({ mode: "connect", source: null });
    } else if (!tool.source) {
      setTool({ mode: "connect", source: nodeId });
    } else {
      showRelationshipMenu(ev, tool.source, nodeId);
    }
    return;
  }

  if (handle) {
    drag = { type: "resize", id: handle, x0: p.x, y0: p.y, dx: 0, dy: 0 };
  } else if (nodeId) {
    const now = performance.now();
    if (!ev.shiftKey && lastClick.id === nodeId && now - lastClick.time < 400) {
      lastClick = { id: "", time: 0 };
      rename(nodeId);
      return;
    }
    lastClick = { id: nodeId, time: now };
    if (ev.shiftKey) {
      if (selection.has(nodeId)) selection.delete(nodeId);
      else selection.add(nodeId);
    } else if (!selection.has(nodeId)) {
      selection = new Set([nodeId]);
    }
    draw();
    const ids = topSelected();
    drag = { type: "move", ids, moving: descendantsOf(new Set(ids)), x0: p.x, y0: p.y, dx: 0, dy: 0 };
  } else if (connId) {
    if (ev.shiftKey) selection.add(connId);
    else selection = new Set([connId]);
    draw();
  } else {
    selection.clear();
    draw();
  }
  if (drag) canvas.setPointerCapture(ev.pointerId);
});

canvas.addEventListener("pointermove", (ev) => {
  if (!drag) return;
  const p = svgPoint(ev);
  drag.dx = Math.round(p.x - drag.x0);
  drag.dy = Math.round(p.y - drag.y0);
  const svg = canvas.querySelector("svg")!;
  if (drag.type === "move") {
    // Live preview: shift the moved objects, their children and outlines; connections follow on drop.
    for (const id of drag.moving) {
      svg.querySelectorAll(`g.node[data-id="${id}"], .selection[data-id="${id}"], [data-handle="${id}"]`).forEach((e) =>
        e.setAttribute("transform", `translate(${drag!.dx},${drag!.dy})`),
      );
    }
    showNestTarget(svg, nestTarget(drag, p));
  } else {
    const n = nodeById(drag.id)!;
    const outline = svg.querySelector(`.selection[data-id="${drag.id}"]`);
    outline?.setAttribute("width", String(Math.max(20, n.width + drag.dx) + 4));
    outline?.setAttribute("height", String(Math.max(15, n.height + drag.dy) + 4));
    svg.querySelector(`[data-handle="${drag.id}"]`)?.setAttribute("transform", `translate(${drag.dx},${drag.dy})`);
  }
});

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
  const box = n ? { x: n.x, y: n.y, w: n.width, h: n.height } : { x: canvas.scrollLeft + 3, y: canvas.scrollTop + 3, w: canvas.clientWidth - 6, h: canvas.clientHeight - 6 };
  r.setAttribute("x", String(box.x - 3));
  r.setAttribute("y", String(box.y - 3));
  r.setAttribute("width", String(box.w + 6));
  r.setAttribute("height", String(box.h + 6));
  svg.appendChild(r);
}

canvas.addEventListener("pointerup", (ev) => {
  const d = drag;
  drag = null;
  if (!d || (Math.abs(d.dx) < 3 && Math.abs(d.dy) < 3)) {
    if (d) draw();
    return;
  }
  if (d.type === "move") {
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
    edit((m) => m.setBounds(changes));
  } else {
    const n = nodeById(d.id)!;
    const at = relative({ x: n.x, y: n.y }, nodeById(n.parent_id));
    edit((m) => m.setBounds([{ id: d.id, x: at.x, y: at.y, width: Math.max(20, n.width + d.dx), height: Math.max(15, n.height + d.dy) }]));
  }
});

function rename(nodeId: string) {
  const n = nodeById(nodeId);
  if (!n || n.kind === "Note") return;
  const name = prompt(`Rename ${label(n.element_kind ?? n.kind)}`, n.name);
  if (name !== null && name !== n.name) edit((m) => m.rename(n.element_id ?? n.id, name));
}

// Drag an element from the model tree onto the view.
canvas.addEventListener("dragover", (ev) => {
  if (viewId && ev.dataTransfer?.types.includes("application/x-beam-element")) {
    ev.preventDefault();
    canvas.classList.add("drop-target");
  }
});
canvas.addEventListener("dragleave", () => canvas.classList.remove("drop-target"));
canvas.addEventListener("drop", (ev) => {
  canvas.classList.remove("drop-target");
  const elementId = ev.dataTransfer?.getData("application/x-beam-element");
  if (!elementId || !viewId || !canvas.querySelector("svg")) return;
  ev.preventDefault();
  const p = svgPoint(ev);
  const parent = containerAt(p);
  const at = relative(p, parent);
  const name = treeEl.querySelector<HTMLElement>(`.item[data-id="${elementId}"]`)?.textContent ?? "";
  const options = () => (model!.nestingOptions(parent!.id, [elementId]) as NestOption[])[0]?.kinds ?? [];
  void askForNewChild(parent, name, options).then((relation) => {
    const created = edit((m) => m.addToView(parent?.id ?? viewId!, elementId, at.x, at.y, relation) as Created);
    if (created) {
      selection = new Set([created.diagram]);
      draw();
    }
  });
});

document.addEventListener("keydown", (ev) => {
  if (!model || (ev.target as Element).closest("input, select, textarea, dialog")) return;
  const mod = ev.ctrlKey || ev.metaKey;
  if (mod && ev.key.toLowerCase() === "z" && !ev.shiftKey) {
    ev.preventDefault();
    undo();
  } else if (mod && (ev.key.toLowerCase() === "y" || (ev.key.toLowerCase() === "z" && ev.shiftKey))) {
    ev.preventDefault();
    redo();
  } else if (ev.key === "Delete" || ev.key === "Backspace") {
    ev.preventDefault();
    if (ev.shiftKey) deleteFromModel();
    else deleteFromView();
  } else if (ev.key === "Escape") {
    selection.clear();
    setTool({ mode: "select" });
  }
});

document.addEventListener("pointerdown", (ev) => {
  if (menu && !menu.contains(ev.target as Node) && !canvas.contains(ev.target as Node)) closeMenu();
});

function undo() {
  const labelDone = model?.undo();
  if (labelDone) {
    refresh();
    hint.textContent = `Undid ${labelDone}`;
  }
}

function redo() {
  const labelDone = model?.redo();
  if (labelDone) {
    refresh();
    hint.textContent = `Redid ${labelDone}`;
  }
}

// ───────────────────────── load / save ─────────────────────────

function load(xml: string, name: string) {
  try {
    const seed = crypto.getRandomValues(new BigUint64Array(1))[0];
    const next = ArchiModel.fromXml(xml, seed);
    model?.free();
    model = next;
  } catch (e) {
    status.textContent = `Could not load ${name}: ${e}`;
    return;
  }
  fileName = name;
  viewId = null;
  selection.clear();
  treeEl.replaceChildren();
  setTool({ mode: "select" });
  refresh();
  saveBtn.disabled = false;
}

function populatePalette() {
  const types = ArchiModel.elementTypes() as { kind: string; folder: string }[];
  for (const [folder, title] of Object.entries(FOLDER_LABEL)) {
    const group = document.createElement("optgroup");
    group.label = title;
    for (const t of types.filter((t) => t.folder === folder)) {
      const o = document.createElement("option");
      o.value = t.kind;
      o.textContent = label(t.kind);
      group.appendChild(o);
    }
    palette.appendChild(group);
  }
}

async function main() {
  await init();
  populatePalette();
  $<HTMLInputElement>("file").addEventListener("change", async (ev) => {
    const input = ev.target as HTMLInputElement;
    const file = input.files?.[0];
    if (file) load(await file.text(), file.name);
    input.value = "";
  });
  $("sample").addEventListener("click", () => load(sampleXml, "basic.archimate"));
  saveBtn.addEventListener("click", () => {
    if (!model) return;
    const blob = new Blob([model.toXml()], { type: "application/xml" });
    const a = document.createElement("a");
    a.href = URL.createObjectURL(blob);
    a.download = fileName;
    a.click();
    URL.revokeObjectURL(a.href);
    model.markSaved();
    updateButtons();
  });
  undoBtn.addEventListener("click", undo);
  redoBtn.addEventListener("click", redo);
  deleteViewBtn.addEventListener("click", deleteFromView);
  deleteModelBtn.addEventListener("click", deleteFromModel);
  $("tool-select").addEventListener("click", () => setTool({ mode: "select" }));
  $("tool-connect").addEventListener("click", () => setTool({ mode: "connect", source: null }));
  palette.addEventListener("change", () => {
    if (palette.value) setTool({ mode: "create", kind: palette.value });
    palette.blur();
  });
  window.addEventListener("beforeunload", (ev) => {
    if (model && (model.history() as History).dirty) ev.preventDefault();
  });
  status.textContent = "Ready.";
}

main();
