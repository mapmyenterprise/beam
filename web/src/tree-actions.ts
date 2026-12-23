// The model tree's actions on its selection (story 102): drag several rows onto a folder, Cut and
// Paste onto a folder, and the keys (arrows, Home/End, Enter, F2, Ctrl+A/X/V, Delete).
// Archi: TreeModelViewerDragDropHandler (all-or-nothing drop, same top-level folder), CutAction /
// PasteAction (per-object check, the cut list is cleared after a paste), TreeModelView
// (handleOpenAction: Enter and double-click open views and show the Properties). The move itself
// is one core command, MoveItemsToFolder (one undo step; oracle tests/build-fixture-tree-move.ajs).

import type { Command } from "./commands";
import { t } from "./i18n";
import { closeMenu, type MenuEntry } from "./menu";
import { rowInfo, TreeSelection } from "./tree-select";

/** Drag data: the dragged rows' ids as a JSON array (concepts, views, user folders). */
export const TREE_MIME = "application/x-beam-tree-item";

/** What the tree actions need from the workbench. */
export interface TreeHost {
  sel: TreeSelection;
  /** The tree's container (`#tree`). */
  tree: HTMLElement;
  /** Run a command; false when the core refused it (the hint line says why). */
  dispatch(command: Command): boolean;
  /** Show a row's object in the inspector (and on the open view). */
  show(id: string): void;
  /** Open these views (Enter on views). */
  openViews(ids: string[]): void;
  /** Bring the Properties tab forward (Enter on concepts and folders). */
  showProperties(): void;
  rename(id: string): void;
  delete(): void;
  /** Archi's Duplicate (elements and views). */
  duplicate(): void;
  hint(text: string): void;
}

let host: TreeHost;
/** Ids being dragged from the tree (drag data can't be read during dragover). */
let dragged: string[] | null = null;
/** Rows cut with Ctrl+X, waiting for a Paste onto a folder. */
let cut: string[] = [];

export function initTreeActions(h: TreeHost) {
  host = h;
  document.addEventListener("dragend", () => (dragged = null));
}

/** The row of `id` in the tree (not the search results). */
const treeRow = (id: string) => host.tree.querySelector<HTMLElement>(`.item[data-id="${CSS.escape(id)}"], summary[data-id="${CSS.escape(id)}"]`);

/** The `<details>` of a folder row, or the folder a row is in. */
const folderOf = (row: HTMLElement) => (row.tagName === "SUMMARY" ? row.parentElement : row.parentElement?.closest("details")) as HTMLElement | null;

/** The top-level folder a row is in (its outermost `<details>` in the tree). */
function topOf(row: HTMLElement): string | null {
  let top: HTMLElement | null = null;
  for (let d = folderOf(row); d && host.tree.contains(d); d = d.parentElement?.closest("details") ?? null) top = d;
  return top?.dataset.id ?? null;
}

/**
 * Can these rows be dropped on folder `target`? Archi's tree refuses the whole drop unless each
 * one is in the same top-level folder, is not the folder itself and is not a folder above it.
 */
function canDrop(ids: string[], target: string): boolean {
  const targetRow = treeRow(target);
  if (!targetRow) return false;
  const top = topOf(targetRow);
  return ids.every((id) => {
    const row = treeRow(id);
    if (!row || id === target || rowInfo(row).top || topOf(row) !== top) return false;
    // A folder can't go into itself or below itself.
    return !(row.tagName === "SUMMARY" && row.parentElement!.contains(targetRow));
  });
}

/** Start dragging rows: the whole selection when the row is in it, else that row alone. */
export function dragStart(e: DragEvent, id: string) {
  if (!host.sel.has(id)) {
    host.sel.set([id]);
    host.show(id);
  }
  dragged = host.sel.get().filter((x) => {
    const row = treeRow(x) ?? host.sel.row(x);
    return !!row && !rowInfo(row).top;
  });
  // In the order of the rows, as Archi's tree hands them over (not the order they were clicked in).
  const rowOf = (x: string) => (treeRow(x) ?? host.sel.row(x))!;
  dragged.sort((a, b) => (rowOf(a).compareDocumentPosition(rowOf(b)) & Node.DOCUMENT_POSITION_FOLLOWING ? -1 : 1));
  e.dataTransfer?.setData(TREE_MIME, JSON.stringify(dragged));
}

/**
 * What is being dragged, if view `view` takes any of it (`ArchimateDiagramTransferDropTargetListener`):
 * a concept or another view. Folders and the view itself in between are left out by the drop.
 */
export function draggedFor(view: string): string[] {
  const takes = (id: string) => {
    const row = treeRow(id) ?? host.sel.row(id);
    return !!row && id !== view && rowInfo(row).kind !== "folder";
  };
  return dragged?.some(takes) ? dragged : [];
}

/** A folder row as a drop target for rows dragged in the tree: move them there, one undo step. */
export function folderDropTarget(el: HTMLElement, folderId: string) {
  el.addEventListener("dragover", (e) => {
    if (dragged && e.dataTransfer?.types.includes(TREE_MIME) && canDrop(dragged, folderId)) {
      e.preventDefault();
      el.classList.add("drop-into");
    }
  });
  el.addEventListener("dragleave", () => el.classList.remove("drop-into"));
  el.addEventListener("drop", (e) => {
    el.classList.remove("drop-into");
    const ids = dragged;
    dragged = null;
    if (!ids || !canDrop(ids, folderId)) return;
    e.preventDefault();
    if (host.dispatch({ type: "moveItemsToFolder", ids, folder: folderId })) openFolder(folderId);
  });
}

function openFolder(id: string) {
  const d = treeRow(id)?.parentElement;
  if (d instanceof HTMLDetailsElement) d.open = true;
}

/** Ctrl+X: remember the selected concepts, views and user folders (Archi's CutAction). */
export function cutSelection() {
  cut = host.sel.get().filter((id) => {
    const row = treeRow(id) ?? host.sel.row(id);
    return !!row && !rowInfo(row).top;
  });
  markCut();
  if (cut.length) host.hint(t("Cut {n} – select a folder and paste (Ctrl+V)", { n: cut.length }));
}

/** The folder Paste would move into: the first selected row, if it is a folder (Archi's PasteAction). */
function pasteTarget(): string | null {
  const first = host.sel.get()[0];
  const row = first ? host.sel.row(first) : null;
  return row && rowInfo(row).kind === "folder" ? first : null;
}

/** Ctrl+V: move the cut rows into the selected folder (one undo step), then forget them. */
export function paste() {
  const folder = pasteTarget();
  const ids = cut.filter((id) => treeRow(id));
  if (!folder || ids.length === 0) return;
  if (!host.dispatch({ type: "moveItemsToFolder", ids, folder })) return;
  cut = [];
  markCut();
  openFolder(folder);
}

/** Show cut rows dimmed (Beam; Archi shows nothing). Call after the tree is rebuilt. */
export function markCut() {
  const ids = new Set(cut);
  host.tree.querySelectorAll<HTMLElement>(".item[data-id], summary[data-id]").forEach((r) => r.classList.toggle("cut", ids.has(r.dataset.id!)));
}

/** Cut and Paste for the tree's menu (Delete comes after them, as in Archi). */
export function cutPasteEntries(): MenuEntry[] {
  const any = host.sel.get().some((id) => {
    const row = host.sel.row(id);
    return !!row && !rowInfo(row).top;
  });
  return [
    { label: t("Cut"), action: cutSelection, disabled: !any, hint: "Ctrl+X" },
    { label: t("Paste"), action: paste, disabled: !pasteTarget() || cut.length === 0, hint: "Ctrl+V" },
  ];
}

/** Move the keyboard to `id` and show it, like a click without opening a view. */
function go(id: string | null) {
  if (id) host.show(id);
}

/** Keys while the tree has the focus; true if handled. */
export function treeKey(ev: KeyboardEvent): boolean {
  const mod = ev.ctrlKey || ev.metaKey;
  const lead = host.sel.lead;
  const leadRow = lead ? host.sel.row(lead) : null;
  switch (ev.key) {
    case "Delete":
    case "Backspace":
      host.delete();
      return true;
    case "ArrowDown":
    case "ArrowUp":
      go(host.sel.step(ev.key === "ArrowDown" ? 1 : -1, ev.shiftKey));
      return true;
    case "Home":
    case "End":
      go(host.sel.step(ev.key === "Home" ? -Infinity : Infinity, ev.shiftKey));
      return true;
    case "ArrowRight":
    case "ArrowLeft": {
      // Folders: Right opens, then goes to the first row inside; Left closes, then goes to the parent.
      const d = leadRow?.tagName === "SUMMARY" ? (leadRow.parentElement as HTMLDetailsElement) : null;
      if (ev.key === "ArrowRight") {
        if (d && !d.open) d.open = true;
        else if (d) go(host.sel.step(1, false));
      } else if (d?.open) {
        d.open = false;
      } else if (leadRow) {
        const own = d ?? leadRow;
        const id = own.parentElement?.closest("details")?.querySelector<HTMLElement>(":scope > summary")?.dataset.id;
        if (id) {
          host.sel.set([id]);
          host.sel.reveal(id);
          go(id);
        }
      }
      return true;
    }
    case "Enter": {
      // Archi's handleOpenAction: views open; anything else shows the Properties.
      const ids = host.sel.get();
      const views = ids.filter((id) => host.sel.row(id)?.dataset.kind === "view");
      if (views.length) host.openViews(views);
      if (views.length < ids.length) host.showProperties();
      return true;
    }
    case "F2":
      if (lead && host.sel.size === 1 && leadRow && !rowInfo(leadRow).top) host.rename(lead);
      return true;
    case "Escape":
      // Closes a menu; the tree's selection stays (the canvas's Escape clears its own).
      closeMenu();
      return true;
  }
  if (mod && !ev.altKey) {
    switch (ev.key.toLowerCase()) {
      case "a":
        host.sel.selectAll();
        return true;
      case "x":
        cutSelection();
        return true;
      case "d":
        host.duplicate();
        return true;
      case "v":
        paste();
        return true;
      case "c":
        // Archi's tree has no Copy (it has Duplicate); the canvas selection is not copied from here.
        return true;
    }
  }
  return false;
}
