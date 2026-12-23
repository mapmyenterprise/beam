// Actions on the whole view (story 90g), as Archi's diagram editor has them: "Select Objects of Same
// Type" (`SelectSameObjectTypeAction`), "Copy As Image to Clipboard" (`ExportAsImageToClipboardAction`,
// also in the Visualiser: `CopyZestViewAsImageToClipboardAction`), Print (`PrintDiagramAction`) and
// "Full Screen" (`FullScreenAction`).

import { viewPng } from "./export-image";
import { t } from "./i18n";
import type { MenuEntry } from "./menu";
import { printView } from "./print-view";
import type { RenderView } from "./render";

export interface ViewActionsHost {
  /** The view shown: the open view, or the Visualiser's graph while it is shown. */
  view(): RenderView | null;
  /** The open view's selection; null while the Visualiser is shown. */
  selection(): string[] | null;
  select(ids: string[]): void;
  imageData: (path: string) => string | undefined;
  hint(text: string): void;
}

let host: ViewActionsHost;

const message = (e: unknown) => (e instanceof Error ? e.message : String(e));

/**
 * Everything on the view of the same types as `selected`: the concept's type, else the figure's or
 * connection's class. Empty if that is only one object (Archi then does nothing).
 */
export function sameType(view: RenderView, selected: string[]): string[] {
  const all = [
    ...view.nodes.map((n) => ({ id: n.id, type: n.element_kind ?? n.kind })),
    ...view.connections.map((c) => ({ id: c.id, type: c.relationship_kind ?? "Connection" })),
  ];
  const types = new Set(all.filter((o) => selected.includes(o.id)).map((o) => o.type));
  const same = all.filter((o) => types.has(o.type)).map((o) => o.id);
  return same.length > 1 ? same : [];
}

function selectSameType() {
  const view = host.view();
  const ids = view ? sameType(view, host.selection() ?? []) : [];
  if (ids.length) host.select(ids);
}

/** The whole view with a 10 px margin as PNG, at the screen's resolution as Archi does it. */
export async function copyAsImage(view = host.view()) {
  if (!view) return;
  try {
    const png = viewPng(view, host.imageData, window.devicePixelRatio || 1);
    // The promise goes into the item: Safari only allows the write during the user's action.
    await navigator.clipboard.write([new ClipboardItem({ "image/png": png })]);
    host.hint(t("Copied the view as an image"));
  } catch (e) {
    host.hint(t("Error exporting image: {error}", { error: message(e) }));
  }
}

async function print() {
  const view = host.view();
  if (!view) return;
  try {
    await printView(view, host.imageData);
  } catch (e) {
    host.hint(t("Printing failed: {error}", { error: message(e) }));
  }
}

// ── full screen ──

const isFull = () => document.body.classList.contains("full-screen");

/**
 * Archi shows the diagram alone on the whole screen, with a floating palette that can be switched
 * off; Esc or F11 ends it. Beam hides everything around the editor and keeps the view's toolbar.
 */
function setFull(on: boolean) {
  document.body.classList.toggle("full-screen", on);
  host.hint(on ? t("Full screen: Esc or F11 to close") : "");
  // Refused (e.g. in an embedded page): the editor still fills the window.
  if (on) document.documentElement.requestFullscreen?.().catch(() => undefined);
  else if (document.fullscreenElement) document.exitFullscreen().catch(() => undefined);
}

// ── menus and keys ──

export function sameTypeEntry(): MenuEntry {
  return { label: t("Select Objects of Same Type"), action: selectSameType, disabled: !host.selection()?.length };
}

export function copyAsImageEntry(): MenuEntry {
  return { label: t("Copy as Image to Clipboard"), action: () => void copyAsImage(), hint: "Ctrl+Shift+C" };
}

/** Print and full screen, for the canvas menu. */
export function screenEntries(): MenuEntry[] {
  return [{ label: t("Print…"), action: () => void print(), hint: "Ctrl+P" }, ...fullScreenEntries()];
}

export function fullScreenEntries(): MenuEntry[] {
  if (!isFull()) return [{ label: t("Full Screen"), action: () => setFull(true), hint: "F11" }];
  const palette = !document.body.classList.contains("no-palette");
  return [
    { label: t("Show Palette"), action: () => document.body.classList.toggle("no-palette", palette), checked: palette },
    { label: t("Close Full Screen"), action: () => setFull(false), hint: "F11" },
  ];
}

/** Ctrl+Shift+C, Ctrl+P and F11 on the canvas and in the Visualiser; true = handled. */
export function viewActionKey(ev: KeyboardEvent): boolean {
  const mod = ev.ctrlKey || ev.metaKey;
  const key = ev.key.toLowerCase();
  if (ev.key === "F11" && !mod) setFull(!isFull());
  else if (mod && ev.shiftKey && key === "c" && host.view()) void copyAsImage();
  else if (mod && !ev.shiftKey && !ev.altKey && key === "p" && host.view()) void print();
  else return false;
  return true;
}

export function initViewActions(h: ViewActionsHost) {
  host = h;
  // Esc in the browser's full screen ends it without a key event for the page.
  document.addEventListener("fullscreenchange", () => {
    if (!document.fullscreenElement && isFull()) setFull(false);
  });
  // Where the browser refused its full screen, Esc still ends Beam's, unless it closes a menu, a dialog or an editor.
  document.addEventListener(
    "keydown",
    (ev) => {
      if (ev.key !== "Escape" || !isFull() || document.fullscreenElement) return;
      if (!document.querySelector(".menu, dialog[open], .inline-edit")) setFull(false);
    },
    true,
  );
}
