// Names edited in place (story 94), as in Archi: on the figure (ArchimateElementEditPart,
// GroupEditPart, NoteEditPart), at a connection's label (DiagramConnectionEditPart) and in the
// model tree (RenameAction, TreeTextCellEditor). See knowledge/archi-internals/canvas.md.

import { cssFont, parseFont } from "./font";
import { t } from "./i18n";
import { afterPress, editInPlace } from "./inline-edit";
import { labelBox, type RenderConnection, type RenderNode } from "./render";

/** What in-place editing needs from the workbench. */
export interface NameEditHost {
  canvas: HTMLElement;
  zoom(): number;
  node(id: string): RenderNode | undefined;
  connection(id: string): RenderConnection | undefined;
  /** An object's stored name, or a note's text. */
  text(id: string): string;
  setName(id: string, name: string): void;
  setNoteText(id: string, text: string): void;
  /** The row of an object in the model tree (or the search results). */
  treeRow(id: string): HTMLElement | null;
  focusTree(): void;
}

let host: NameEditHost;

export function initNameEdit(h: NameEditHost) {
  host = h;
}

/** Can this be edited on the canvas? As in Archi not a junction, an image or a legend; Beam keeps sketches and canvases as they are. */
export function canEditOnCanvas(id: string): boolean {
  const n = host.node(id);
  if (n)
    return (
      n.kind === "Group" || (n.kind === "Note" && !n.legend) || n.view_kind === "ArchimateDiagramModel" || (!!n.element_id && n.element_kind !== "Junction")
    );
  return !!host.connection(id);
}

/** The drawn text of a figure or connection: [x, y, width, height] in model units. */
function textBox(id: string): number[] | null {
  const data = host.canvas.querySelector(`svg [data-text][data-id="${CSS.escape(id)}"]`)?.getAttribute("data-text");
  return data ? data.split(" ").map(Number) : null;
}

/** Is a point (view coordinates) on the text of a figure or on a connection's label (`didClickTextControl`)? */
export function onText(id: string, p: { x: number; y: number }): boolean {
  const box = textBox(id);
  if (!box) return false;
  const [x, y, w, h] = box;
  return p.x >= x && p.x <= x + w && p.y >= y && p.y <= y + h;
}

/** Edit the name of a figure or connection (a note's text) over its label. */
export function editOnCanvas(id: string) {
  if (!canEditOnCanvas(id)) return;
  afterPress(() => {
    const n = host.node(id);
    const c = host.connection(id);
    if (!n && !c) return;
    const note = n?.kind === "Note";
    // A view reference shows its view's name.
    const target = n?.element_id ?? n?.view_id ?? c?.relationship_id ?? id;
    editInPlace({
      label: note ? t("Text") : t("Name"),
      text: host.text(target),
      multiline: note,
      align: n ? alignment(n) : "center",
      font: editorFont((n ?? c)!.font),
      box: () => canvasBox(id),
      commit: (text) => (note ? host.setNoteText(target, text) : host.setName(target, text)),
    });
  });
}

/** The figure's font; it grows with the zoom but never shrinks, to stay readable (Archi's doesn't scale). */
function editorFont(data: string | null): string {
  const font = parseFont(data);
  return cssFont({ ...font, size: font.size * Math.max(1, host.zoom()) });
}

/** The figure's text alignment (`ITextAlignment` 1 left, 2 centre, 4 right; defaults as drawn). */
function alignment(n: RenderNode): "left" | "center" | "right" {
  const a = n.text_alignment ?? (!n.element_id || n.element_kind === "Grouping" ? 1 : 2);
  return a === 1 ? "left" : a === 4 ? "right" : "center";
}

/** MultiLineCellEditorLocator: a figure's full width at the height of its text; notes the whole figure. */
function canvasBox(id: string) {
  const svg = host.canvas.querySelector("svg")?.getBoundingClientRect();
  const n = host.node(id);
  const c = host.connection(id);
  if (!svg || (!n && !c)) return null;
  const z = host.zoom();
  const text = textBox(id);
  if (n) {
    const top = n.kind === "Note" ? n.y : (text?.[1] ?? n.y + 3);
    return { left: svg.left + n.x * z, top: svg.top + top * z, width: n.width * z, height: n.height * z };
  }
  // A connection: at its label, 100 to 600 px wide; without a label where it would be.
  const at = labelBox(c!, text?.[2] ?? 0, text?.[3] ?? 0);
  const [x, y] = [at.x + at.width / 2, at.y + at.height / 2];
  const width = Math.max(100, Math.min(600, (text?.[2] ?? 0) * z + 12));
  return { left: svg.left + x * z - width / 2, top: svg.top + y * z - 11, width, height: 22 };
}

let delayed = 0;

/**
 * A click on the text of an already selected figure edits it, after the double-click time in
 * which a second press, a key or the wheel calls it off (GEF's DelayedDirectEditHelper).
 */
export function clickToEdit(id: string, p: { x: number; y: number }) {
  // A note is edited wherever it is clicked (NoteEditPart.performRequest).
  if (host.node(id)?.kind !== "Note" && !onText(id, p)) return;
  cancelDelayed();
  delayed = window.setTimeout(() => editOnCanvas(id), 450);
}

function cancelDelayed() {
  clearTimeout(delayed);
}
for (const type of ["pointerdown", "keydown", "wheel"]) document.addEventListener(type, cancelDelayed, { capture: true, passive: true });

/** Rename a row of the model tree in place (F2, the menu, new objects). */
export function editInTree(id: string) {
  const row = host.treeRow(id);
  if (!row || row.dataset.top) return;
  afterPress(() => {
    host.treeRow(id)?.scrollIntoView({ block: "nearest" });
    editInPlace({
      label: t("Name"),
      text: host.text(id),
      className: "tree-edit",
      box: () => treeBox(id),
      commit: (text) => host.setName(id, text),
      refocus: () => host.focusTree(),
    });
  });
}

/** Over the row's text, to the right edge of the row. */
function treeBox(id: string) {
  const row = host.treeRow(id);
  if (!row) return null;
  const range = document.createRange();
  range.selectNodeContents(row.querySelector(".name") ?? row);
  const text = range.getBoundingClientRect();
  const r = row.getBoundingClientRect();
  const left = text.left - 4;
  return { left, top: r.top - 1, width: Math.max(80, r.right - left), height: r.height };
}
