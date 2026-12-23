// The model tree's actions on its selection (story 102): drag several rows onto a folder, Cut and
// Paste onto a folder, and the keys (arrows, Home/End, Enter, F2, Ctrl+A/X/V, Delete).
// Archi: TreeModelViewerDragDropHandler (all-or-nothing drop, same top-level folder), CutAction /
// PasteAction (per-object check, the cut list is cleared after a paste), TreeModelView
// (handleOpenAction: Enter and double-click open views and show the Properties). The move itself
// is one core command, MoveItemsToFolder (one undo step; oracle tests/build-fixture-tree-move.ajs).

import type { Command } from "./commands";
import { t } from "./i18n";
import { closeMenu, type MenuEntry } from "./menu";
import type { ModelTree } from "./model-tree";
import type { TreeSelection } from "./tree-select";

/** Drag data: the dragged rows' ids as a JSON array (concepts, views, user folders). */
export const TREE_MIME = "application/x-beam-tree-item";

/** What the tree actions need from the workbench. */
export interface TreeHost {
  sel: TreeSelection;
  tree: ModelTree;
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

/** Can the tree's commands move or delete a row: not the model, not a top-level folder. */
const movable = (id: string) => host.tree.info(id)?.top === false;

/** The top-level folder a row is in (itself for a top-level folder). */
const topOf = (id: string) => host.tree.data.above(id).at(-1) ?? id;

/** The last answer of `canDrop`: dragging over a folder asks it many times a second. */
let asked: { ids: string[]; target: string; can: boolean } | null = null;

/**
 * Can these rows be dropped on folder `target`? Archi's tree refuses the whole drop unless each
 * one is in the same top-level folder, is not the folder itself and is not a folder above it.
 */
function canDrop(ids: string[], target: string): boolean {
  if (asked?.ids === ids && asked.target === target) return asked.can;
  const above = new Set(host.tree.data.above(target));
  const top = topOf(target);
  // A folder can't go into itself or below itself.
  const can = host.tree.data.isFolder(target) && ids.every((id) => id !== target && !above.has(id) && movable(id) && topOf(id) === top);
  asked = { ids, target, can };
  return can;
}

/** Start dragging rows: the whole selection when the row is in it, else that row alone. */
export function dragStart(e: DragEvent, id: string) {
  if (!host.sel.has(id)) {
    host.sel.set([id]);
    host.show(id);
  }
  // In the order of the rows, as Archi's tree hands them over (not the order they were clicked in).
  dragged = host.tree.data.sorted(host.sel.get().filter(movable));
  e.dataTransfer?.setData(TREE_MIME, JSON.stringify(dragged));
}

/**
 * What is being dragged, if view `view` takes any of it (`ArchimateDiagramTransferDropTargetListener`):
 * a concept or another view. Folders and the view itself in between are left out by the drop.
 */
export function draggedFor(view: string): string[] {
  const takes = (id: string) => id !== view && !host.tree.data.isFolder(id);
  return dragged?.some(takes) ? dragged : [];
}

/** Is a row of the tree being dragged? */
export const isDragging = () => dragged !== null;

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
    if (host.dispatch({ type: "moveItemsToFolder", ids, folder: folderId })) host.tree.setOpen(folderId, true);
  });
}

/** Ctrl+X: remember the selected concepts, views and user folders (Archi's CutAction). */
export function cutSelection() {
  cut = host.sel.get().filter(movable);
  markCut();
  if (cut.length) host.hint(t("Cut {n} – select a folder and paste (Ctrl+V)", { n: cut.length }));
}

/** The folder Paste would move into: the first selected row, if it is a folder (Archi's PasteAction). */
function pasteTarget(): string | null {
  const first = host.sel.get()[0];
  return first && host.sel.info(first)?.kind === "folder" ? first : null;
}

/** Ctrl+V: move the cut rows into the selected folder (one undo step), then forget them. */
export function paste() {
  const folder = pasteTarget();
  const there = host.tree.existing(cut);
  const ids = cut.filter((id) => there.has(id));
  if (!folder || ids.length === 0) return;
  if (!host.dispatch({ type: "moveItemsToFolder", ids, folder })) return;
  cut = [];
  markCut();
  host.tree.setOpen(folder, true);
}

/** Show cut rows dimmed (Beam; Archi shows nothing): on `rows`, or on all in the page. */
export function markCut(rows: Iterable<HTMLElement> = document.querySelectorAll<HTMLElement>("#tree .item[data-id], #tree summary[data-id]")) {
  const ids = new Set(cut);
  for (const r of rows) r.classList.toggle("cut", ids.has(r.dataset.id!));
}

/** Cut and Paste for the tree's menu (Delete comes after them, as in Archi). */
export function cutPasteEntries(): MenuEntry[] {
  const any = host.sel.get().some((id) => host.sel.info(id)?.top === false);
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
  const leadRow = lead ? host.sel.info(lead) : null;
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
      const folder = leadRow?.kind === "folder" ? leadRow.id : null;
      const open = !!folder && host.tree.isOpen(folder);
      if (ev.key === "ArrowRight") {
        if (folder && !open) host.tree.setOpen(folder, true);
        else if (folder) go(host.sel.step(1, false));
      } else if (folder && open) {
        host.tree.setOpen(folder, false);
      } else if (leadRow && host.sel.element(leadRow.id)?.closest("#tree")) {
        const id = host.tree.data.above(leadRow.id)[0];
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
      const views = ids.filter((id) => host.sel.info(id)?.kind === "view");
      if (views.length) host.openViews(views);
      if (views.length < ids.length) host.showProperties();
      return true;
    }
    case "F2":
      if (lead && host.sel.size === 1 && leadRow?.top === false) host.rename(lead);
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
