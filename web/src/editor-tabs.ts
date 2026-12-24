// Editor tabs in the canvas area, like Archi's (Eclipse) editor area: several views open at once,
// the Visualiser as a tab of equal rank, close (×, middle click), reorder by dragging, and a split
// into two panes side by side or stacked, to compare views.
//
// This module owns the tab state and the tab strips. What a pane shows (the live canvas, a static
// picture of a view in the inactive pane, the visualiser) is filled in by the host in `show()`.

import { t } from "./i18n";
import { showMenu, showMenuBelow, type MenuEntry } from "./menu";

export interface ViewTab {
  kind: "view";
  key: number;
  id: string;
  /** Per-tab view state (Archi keeps it per open editor). */
  zoom: number;
  left: number;
  top: number;
  selection: string[];
}
export interface VisualiserTab {
  kind: "visualiser";
  key: number;
}
/** The views of a comparison side by side (story 59); not kept with a working copy. */
export interface CompareTab {
  kind: "compare";
  key: number;
}
export type Tab = ViewTab | VisualiserTab | CompareTab;

interface Pane {
  tabs: Tab[];
  /** Key of the selected tab, null when the pane is empty. */
  selected: number | null;
  /** Most recently selected first: closing a tab selects the one used before (Eclipse). */
  recent: number[];
}

export type Orientation = "row" | "column";

export interface TabsHost {
  label(tab: Tab): string;
  tooltip(tab: Tab): string;
  /** The active tab is about to lose focus: keep its state (zoom, scroll, selection). */
  leave(tab: Tab): void;
  /** Tabs, panes or the active tab changed: fill the pane bodies. */
  show(): void;
  /** Extra context-menu entries for a tab (e.g. Select in Model Tree). */
  entries(tab: Tab): MenuEntry[];
  /** A view dragged from the model tree onto a pane edge or a tab strip. */
  viewDragged(ev: DragEvent): string | null;
}

/** Set on a tab drag; the value is the tab key. */
export const TAB_MIME = "application/x-beam-tab";
/** Set when a view is dragged from the model tree (the value is the view id). */
export const VIEW_MIME = "application/x-beam-view";
const SPLIT_KEY = "beam.editorSplit";

let host: TabsHost | null = null;
let area: HTMLElement;
let panes: Pane[] = [{ tabs: [], selected: null, recent: [] }];
let current = 0;
let orientation: Orientation = "row";
let ratio = 0.5;
let nextKey = 1;
const strips: HTMLElement[] = [];
const bodies: HTMLElement[] = [];
const paneEls: HTMLElement[] = [];
let splitter: HTMLElement;

try {
  const saved = JSON.parse(localStorage.getItem(SPLIT_KEY) ?? "{}") as { orientation?: Orientation; ratio?: number };
  if (saved.orientation === "row" || saved.orientation === "column") orientation = saved.orientation;
  if (typeof saved.ratio === "number" && saved.ratio > 0.1 && saved.ratio < 0.9) ratio = saved.ratio;
} catch {
  // Unreadable storage: side by side, half and half.
}

function remember() {
  try {
    localStorage.setItem(SPLIT_KEY, JSON.stringify({ orientation, ratio }));
  } catch {
    // Not remembered; still applies now.
  }
}

// ───────────────────────── state ─────────────────────────

export const allTabs = (): Tab[] => panes.flatMap((p) => p.tabs);
export const paneCount = () => panes.length;
export const activePane = () => current;
export const splitOrientation = () => orientation;

const selectedOf = (p: Pane): Tab | null => p.tabs.find((tab) => tab.key === p.selected) ?? null;

/** The tab with the focus: the selected tab of the active pane. */
export function activeTab(): Tab | null {
  return selectedOf(panes[current]);
}

/** What each pane shows, for the host to fill: the selected tab and its body element. */
export function shown(): { pane: number; tab: Tab | null; body: HTMLElement; active: boolean }[] {
  return panes.map((p, i) => ({ pane: i, tab: selectedOf(p), body: bodies[i], active: i === current }));
}

function paneOf(key: number): number {
  return panes.findIndex((p) => p.tabs.some((tab) => tab.key === key));
}

function find(key: number): Tab | undefined {
  return allTabs().find((tab) => tab.key === key);
}

/** Call before anything changes the active tab. */
function leaveActive() {
  const tab = activeTab();
  if (tab) host?.leave(tab);
}

function selectIn(p: Pane, key: number | null) {
  p.selected = key;
  if (key !== null) p.recent = [key, ...p.recent.filter((k) => k !== key)];
}

/** Make a tab the active one (its pane becomes the active pane). */
export function activate(key: number) {
  const i = paneOf(key);
  if (i < 0) return;
  if (i === current && panes[i].selected === key) return;
  leaveActive();
  current = i;
  selectIn(panes[i], key);
  update();
}

/** Make a pane active (a click into its body). */
export function activatePane(i: number) {
  if (i === current || !panes[i]) return;
  leaveActive();
  current = i;
  update();
}

function newViewTab(id: string, from?: ViewTab): ViewTab {
  return { kind: "view", key: nextKey++, id, zoom: from?.zoom ?? 1, left: from?.left ?? 0, top: from?.top ?? 0, selection: [] };
}

/** Insert a tab after the selected one of a pane and select it. */
function insert(i: number, tab: Tab, at?: number) {
  const p = panes[i];
  const index = at ?? (p.selected === null ? p.tabs.length : p.tabs.findIndex((x) => x.key === p.selected) + 1);
  p.tabs.splice(index, 0, tab);
  selectIn(p, tab.key);
}

/**
 * Open a view as a tab: an open tab of it is activated (in the active pane first, as Eclipse finds
 * an open editor for the same input); otherwise a new tab opens next to the active one.
 */
export function openView(id: string): ViewTab {
  const here = panes[current].tabs.find((tab) => tab.kind === "view" && tab.id === id);
  const any = here ?? allTabs().find((tab) => tab.kind === "view" && tab.id === id);
  if (any) {
    activate(any.key);
    return any as ViewTab;
  }
  leaveActive();
  const tab = newViewTab(id);
  insert(current, tab);
  update();
  return tab;
}

/** Open (or show) the tab of a kind there is only one of. */
function openSingle(kind: "visualiser" | "compare") {
  const open = allTabs().find((tab) => tab.kind === kind);
  if (open) return activate(open.key);
  leaveActive();
  insert(current, { kind, key: nextKey++ });
  update();
}

export const openVisualiser = () => openSingle("visualiser");
export const openCompare = () => openSingle("compare");

export const compareOpen = () => allTabs().some((tab) => tab.kind === "compare");
export const closeCompare = () =>
  close(
    allTabs()
      .filter((tab) => tab.kind === "compare")
      .map((tab) => tab.key),
  );

export const visualiserOpen = () => allTabs().some((tab) => tab.kind === "visualiser");

/** Start over (a model was opened): one pane with these tabs, the first selected. */
export function resetTabs(views: string[], visualiser: boolean) {
  panes = [{ tabs: [], selected: null, recent: [] }];
  current = 0;
  for (const id of views) insert(0, newViewTab(id), panes[0].tabs.length);
  if (visualiser) insert(0, { kind: "visualiser", key: nextKey++ }, panes[0].tabs.length);
  selectIn(panes[0], panes[0].tabs[0]?.key ?? null);
  update();
}

/** The open tabs per pane, kept with a working copy (autosave, backlog 52). */
export interface TabsState {
  panes: { tabs: ({ view: string; zoom: number; left: number; top: number } | { visualiser: true })[]; selected: number }[];
  current: number;
}

export function tabsState(): TabsState {
  leaveActive();
  return {
    panes: panes.map((p) => {
      const kept = p.tabs.filter((tab) => tab.kind !== "compare");
      return {
        tabs: kept.map((tab) => (tab.kind === "view" ? { view: tab.id, zoom: tab.zoom, left: tab.left, top: tab.top } : { visualiser: true as const })),
        selected: Math.max(
          0,
          kept.findIndex((tab) => tab.key === p.selected),
        ),
      };
    }),
    current,
  };
}

/** Open a working copy's tabs again; views that no longer exist are left out. */
export function restoreTabs(state: TabsState, exists: (id: string) => boolean) {
  const restored: Pane[] = [];
  for (const saved of state.panes.slice(0, 2)) {
    const p: Pane = { tabs: [], selected: null, recent: [] };
    saved.tabs.forEach((s, i) => {
      if ("view" in s && !exists(s.view)) return;
      const tab: Tab = "view" in s ? { ...newViewTab(s.view), zoom: s.zoom, left: s.left, top: s.top } : { kind: "visualiser", key: nextKey++ };
      p.tabs.push(tab);
      if (i === saved.selected) selectIn(p, tab.key);
    });
    if (p.tabs.length === 0) continue;
    if (p.selected === null) selectIn(p, p.tabs[0].key);
    restored.push(p);
  }
  if (restored.length === 0) return;
  panes = restored;
  current = Math.min(state.current, panes.length - 1);
  update();
}

/** Close tabs; the closed active tab hands over to the tab used before it. */
export function close(keys: number[]) {
  if (!keys.length) return;
  const active = activeTab();
  if (active && keys.includes(active.key)) {
    // Its state would be stale anyway.
  } else leaveActive();
  for (const p of panes) {
    p.tabs = p.tabs.filter((tab) => !keys.includes(tab.key));
    p.recent = p.recent.filter((k) => !keys.includes(k));
    if (p.selected !== null && keys.includes(p.selected)) selectIn(p, p.recent[0] ?? p.tabs[0]?.key ?? null);
  }
  if (panes.length > 1) {
    const empty = panes.findIndex((p) => p.tabs.length === 0);
    if (empty >= 0) {
      panes.splice(empty, 1);
      current = 0;
    }
  }
  update();
}

/** Close the tabs of views that no longer exist (deleted, undone). */
export function closeMissingViews(exists: (id: string) => boolean) {
  close(
    allTabs()
      .filter((tab) => tab.kind === "view" && !exists(tab.id))
      .map((tab) => tab.key),
  );
}

/** Split: move a tab into a new pane on one side (a copy when it is the pane's only view tab). */
export function split(key: number, side: "left" | "right" | "top" | "bottom") {
  if (panes.length > 1) return moveTo(key, side === "left" || side === "top" ? 0 : 1);
  const tab = find(key);
  if (!tab) return;
  const p = panes[0];
  const copy = p.tabs.length === 1;
  if (copy && tab.kind !== "view") return;
  leaveActive();
  const moved: Tab = copy ? newViewTab((tab as ViewTab).id, tab as ViewTab) : tab;
  if (!copy) {
    p.tabs = p.tabs.filter((x) => x.key !== key);
    p.recent = p.recent.filter((k) => k !== key);
    if (p.selected === key) selectIn(p, p.recent[0] ?? p.tabs[0]?.key ?? null);
  }
  const fresh: Pane = { tabs: [moved], selected: null, recent: [] };
  selectIn(fresh, moved.key);
  orientation = side === "left" || side === "right" ? "row" : "column";
  const first = side === "left" || side === "top";
  panes = first ? [fresh, p] : [p, fresh];
  current = first ? 0 : 1;
  remember();
  update();
}

/** Move a tab to a pane (at an index, default after the selected tab). */
export function moveTo(key: number, target: number, at?: number) {
  const from = paneOf(key);
  const tab = find(key);
  if (from < 0 || !tab || !panes[target]) return;
  leaveActive();
  const src = panes[from];
  let index = at;
  if (from === target && index !== undefined) {
    const old = src.tabs.findIndex((x) => x.key === key);
    if (old < index) index--;
  }
  src.tabs = src.tabs.filter((x) => x.key !== key);
  src.recent = src.recent.filter((k) => k !== key);
  if (src.selected === key) selectIn(src, src.recent[0] ?? src.tabs[0]?.key ?? null);
  insert(target, tab, index);
  current = target;
  if (src.tabs.length === 0 && panes.length > 1) {
    panes.splice(from, 1);
    current = 0;
  }
  update();
}

/** Open a copy of a view tab in the other pane (the same view twice, like Eclipse's split editor). */
export function copyToOtherPane(key: number) {
  const tab = find(key);
  if (!tab || tab.kind !== "view") return;
  if (panes.length === 1) return split(key, orientation === "row" ? "right" : "bottom");
  const other = 1 - paneOf(key);
  leaveActive();
  insert(other, newViewTab(tab.id, tab));
  current = other;
  update();
}

/** Open a view in a pane at a side (dragged from the model tree), splitting if needed. */
export function openViewAt(id: string, side: "left" | "right" | "top" | "bottom" | "center", pane: number, at?: number) {
  leaveActive();
  const tab = newViewTab(id);
  if (side === "center" || panes.length > 1) {
    insert(pane, tab, at);
    current = pane;
  } else {
    const fresh: Pane = { tabs: [tab], selected: null, recent: [] };
    selectIn(fresh, tab.key);
    orientation = side === "left" || side === "right" ? "row" : "column";
    const first = side === "left" || side === "top";
    panes = first ? [fresh, panes[0]] : [panes[0], fresh];
    current = first ? 0 : 1;
    remember();
  }
  update();
}

/** Both panes' tabs into one. */
export function join() {
  if (panes.length < 2) return;
  leaveActive();
  const keep = selectedOf(panes[current]);
  const merged: Pane = { tabs: [...panes[0].tabs, ...panes[1].tabs], selected: null, recent: [...panes[current].recent, ...panes[1 - current].recent] };
  selectIn(merged, keep?.key ?? merged.tabs[0]?.key ?? null);
  panes = [merged];
  current = 0;
  update();
}

export function setOrientation(o: Orientation) {
  orientation = o;
  remember();
  update();
}

// ───────────────────────── DOM ─────────────────────────

export function initTabs(el: HTMLElement, h: TabsHost) {
  area = el;
  host = h;
  area.replaceChildren();
  for (let i = 0; i < 2; i++) {
    const pane = document.createElement("div");
    pane.className = "editor-pane";
    pane.dataset.pane = String(i);
    const strip = document.createElement("div");
    strip.className = "tab-strip";
    strip.setAttribute("role", "tablist");
    const body = document.createElement("div");
    body.className = "pane-body";
    pane.append(strip, body);
    paneEls.push(pane);
    strips.push(strip);
    bodies.push(body);
    stripDrop(strip, i);
    bodyDrop(body, i);
    // A press in a pane body makes the pane active (before the canvas sees the press). Not in the
    // strip: redrawing it under the pointer would lose the click; a tab click activates anyway.
    body.addEventListener("pointerdown", () => activatePane(Number(pane.dataset.pane)), true);
  }
  splitter = document.createElement("div");
  splitter.className = "pane-splitter";
  splitter.title = t("Drag to resize, double-click for half and half");
  initSplitter();
  area.append(paneEls[0], splitter, paneEls[1]);
  update();
}

/** Redraw the strips and pane layout, then let the host fill the bodies. */
function update() {
  if (!host) return;
  layout();
  renderStrips();
  host.show();
}

function layout() {
  const two = panes.length > 1;
  area.classList.toggle("split", two);
  area.style.flexDirection = orientation;
  paneEls[1].hidden = !two;
  splitter.hidden = !two;
  splitter.classList.toggle("column", orientation === "column");
  paneEls[0].style.flex = two ? `${ratio} 1 0` : "1 1 0";
  paneEls[1].style.flex = `${1 - ratio} 1 0`;
  paneEls.forEach((p, i) => p.classList.toggle("active", two && i === current));
}

/** Tab labels changed (rename) or tabs changed. */
export function renderStrips() {
  if (!host) return;
  panes.forEach((p, i) => renderStrip(strips[i], p, i));
}

function renderStrip(strip: HTMLElement, p: Pane, i: number) {
  strip.replaceChildren();
  for (const tab of p.tabs) {
    const on = tab.key === p.selected;
    const el = document.createElement("div");
    el.className = `tab${on ? " selected" : ""}${on && i === current ? " active" : ""}`;
    el.setAttribute("role", "tab");
    el.setAttribute("aria-selected", String(on));
    el.tabIndex = on ? 0 : -1;
    el.dataset.key = String(tab.key);
    el.dataset.kind = tab.kind;
    if (tab.kind === "view") el.dataset.id = tab.id;
    else el.id = `pane-${tab.kind}`;
    el.title = host!.tooltip(tab);
    el.draggable = true;
    const text = document.createElement("span");
    text.className = "tab-label";
    text.textContent = host!.label(tab);
    const x = document.createElement("button");
    x.className = "tab-close";
    x.textContent = "×";
    x.title = t("Close");
    x.setAttribute("aria-label", t("Close {name}", { name: text.textContent }));
    x.tabIndex = -1;
    x.addEventListener("click", (ev) => {
      ev.stopPropagation();
      close([tab.key]);
    });
    el.append(text, x);
    el.addEventListener("click", () => activate(tab.key));
    el.addEventListener("keydown", (ev) => {
      if (ev.key === "Enter" || ev.key === " ") activate(tab.key);
      else if (ev.key === "Delete") close([tab.key]);
      else if (ev.key === "ArrowRight" || ev.key === "ArrowLeft") {
        const n = p.tabs[(p.tabs.indexOf(tab) + (ev.key === "ArrowRight" ? 1 : p.tabs.length - 1)) % p.tabs.length];
        activate(n.key);
        strip.querySelector<HTMLElement>(`.tab[data-key="${n.key}"]`)?.focus();
      } else return;
      ev.preventDefault();
    });
    // Middle click closes (as in Eclipse and browsers).
    el.addEventListener("mousedown", (ev) => {
      if (ev.button === 1) ev.preventDefault();
    });
    el.addEventListener("auxclick", (ev) => {
      if (ev.button !== 1) return;
      ev.preventDefault();
      close([tab.key]);
    });
    el.addEventListener("contextmenu", (ev) => {
      ev.preventDefault();
      ev.stopPropagation();
      activate(tab.key);
      showMenu(ev.clientX, ev.clientY, null, tabEntries(tab));
    });
    el.addEventListener("dragstart", (ev) => {
      ev.dataTransfer?.setData(TAB_MIME, String(tab.key));
      if (ev.dataTransfer) ev.dataTransfer.effectAllowed = "move";
      area.classList.add("tab-dragging");
    });
    el.addEventListener("dragend", () => {
      area.classList.remove("tab-dragging");
      clearMarks();
    });
    strip.append(el);
  }
  const fill = document.createElement("div");
  fill.className = "tab-fill";
  const more = document.createElement("button");
  more.className = "tab-menu";
  more.textContent = "▾";
  more.title = t("Open tabs, Visualiser, split");
  more.setAttribute("aria-haspopup", "menu");
  more.setAttribute("aria-label", t("Open tabs, Visualiser, split"));
  more.addEventListener("click", () => showMenuBelow(more, stripEntries(i)));
  strip.append(fill, more);
}

function tabEntries(tab: Tab): MenuEntry[] {
  const i = paneOf(tab.key);
  const p = panes[i];
  const index = p.tabs.indexOf(tab);
  const two = panes.length > 1;
  const alone = p.tabs.length === 1;
  const extra = host!.entries(tab);
  return [
    { label: t("Close"), action: () => close([tab.key]) },
    { label: t("Close Others"), action: () => close(p.tabs.filter((x) => x !== tab).map((x) => x.key)), disabled: alone },
    { label: t("Close Tabs to the Right"), action: () => close(p.tabs.slice(index + 1).map((x) => x.key)), disabled: index === p.tabs.length - 1 },
    { label: t("Close All"), action: () => close(allTabs().map((x) => x.key)) },
    "-",
    ...(two
      ? [
          { label: t("Move to Other Side"), action: () => moveTo(tab.key, 1 - i) },
          ...(tab.kind === "view" ? [{ label: t("Open on Other Side Too"), action: () => copyToOtherPane(tab.key) }] : []),
          { label: t("Join Panes"), action: join },
        ]
      : [
          { label: t("Split Right"), action: () => split(tab.key, "right"), disabled: alone && tab.kind !== "view" },
          { label: t("Split Down"), action: () => split(tab.key, "bottom"), disabled: alone && tab.kind !== "view" },
        ]),
    ...(extra.length ? (["-", ...extra] as MenuEntry[]) : []),
  ];
}

function stripEntries(i: number): MenuEntry[] {
  const p = panes[i];
  const two = panes.length > 1;
  return [
    ...(p.tabs.length ? ([{ heading: t("Open Tabs") }] as MenuEntry[]) : []),
    ...p.tabs.map((tab) => ({ label: host!.label(tab), checked: tab.key === p.selected, action: () => activate(tab.key) })),
    ...(p.tabs.length ? (["-"] as MenuEntry[]) : []),
    { label: t("Visualiser"), action: openVisualiser, checked: visualiserOpen() },
    "-",
    ...(two
      ? [
          { label: t("Side by Side"), checked: orientation === "row", action: () => setOrientation("row") },
          { label: t("Stacked"), checked: orientation === "column", action: () => setOrientation("column") },
          { label: t("Join Panes"), action: join },
        ]
      : (() => {
          const tab = selectedOf(p);
          const can = !!tab && (p.tabs.length > 1 || tab.kind === "view");
          return [
            { label: t("Split Right"), action: () => tab && split(tab.key, "right"), disabled: !can },
            { label: t("Split Down"), action: () => tab && split(tab.key, "bottom"), disabled: !can },
          ];
        })()),
    "-",
    { label: t("Close All"), action: () => close(allTabs().map((x) => x.key)), disabled: allTabs().length === 0 },
  ];
}

// ───────────────────────── drag and drop ─────────────────────────

function clearMarks() {
  area.querySelectorAll(".drop-before, .drop-after, .drop-end").forEach((e) => e.classList.remove("drop-before", "drop-after", "drop-end"));
  area.querySelectorAll(".drop-zone").forEach((e) => e.remove());
}

const dragsTab = (ev: DragEvent) => ev.dataTransfer?.types.includes(TAB_MIME) ?? false;
const dragsView = (ev: DragEvent) => ev.dataTransfer?.types.includes(VIEW_MIME) ?? false;

/** Index in a strip where a drop at this x lands, and the tab to mark. */
function stripIndex(strip: HTMLElement, x: number): { index: number; mark: HTMLElement | null; before: boolean } {
  const tabs = [...strip.querySelectorAll<HTMLElement>(".tab")];
  for (let k = 0; k < tabs.length; k++) {
    const r = tabs[k].getBoundingClientRect();
    if (x < r.left + r.width / 2) return { index: k, mark: tabs[k], before: true };
  }
  return { index: tabs.length, mark: tabs[tabs.length - 1] ?? null, before: false };
}

function stripDrop(strip: HTMLElement, i: number) {
  strip.addEventListener("dragover", (ev) => {
    if (!dragsTab(ev) && !dragsView(ev)) return;
    ev.preventDefault();
    if (ev.dataTransfer) ev.dataTransfer.dropEffect = dragsTab(ev) ? "move" : "copy";
    clearMarks();
    const { mark, before } = stripIndex(strip, ev.clientX);
    if (mark) mark.classList.add(before ? "drop-before" : "drop-after");
    else strip.classList.add("drop-end");
  });
  strip.addEventListener("dragleave", (ev) => {
    if (!strip.contains(ev.relatedTarget as Node)) clearMarks();
  });
  strip.addEventListener("drop", (ev) => {
    if (!dragsTab(ev) && !dragsView(ev)) return;
    ev.preventDefault();
    clearMarks();
    const { index } = stripIndex(strip, ev.clientX);
    if (dragsTab(ev)) moveTo(Number(ev.dataTransfer!.getData(TAB_MIME)), i, index);
    else {
      const id = host!.viewDragged(ev);
      if (id) openViewAt(id, "center", i, index);
    }
  });
}

type Side = "left" | "right" | "top" | "bottom" | "center";

/** Where in a pane body a drop lands: an outer quarter splits, the middle moves into the pane. */
function sideAt(body: HTMLElement, ev: DragEvent): Side {
  const r = body.getBoundingClientRect();
  const fx = (ev.clientX - r.left) / r.width;
  const fy = (ev.clientY - r.top) / r.height;
  const edges: [number, Side][] = [
    [fx, "left"],
    [1 - fx, "right"],
    [fy, "top"],
    [1 - fy, "bottom"],
  ];
  const [d, side] = edges.reduce((a, b) => (b[0] < a[0] ? b : a));
  return d < 0.25 ? side : "center";
}

function bodyDrop(body: HTMLElement, i: number) {
  const zone = (side: Side) => {
    let z = body.querySelector<HTMLElement>(":scope > .drop-zone");
    if (!z) {
      z = document.createElement("div");
      z.className = "drop-zone";
      body.append(z);
    }
    z.dataset.side = side;
  };
  // Capture: the canvas below has its own drop handling for elements; tabs and views are ours.
  body.addEventListener(
    "dragover",
    (ev) => {
      const tab = dragsTab(ev);
      if (!tab && !dragsView(ev)) return;
      let side = sideAt(body, ev);
      // A view from the tree dropped in the middle of a canvas is left to the canvas.
      if (!tab && side === "center") {
        body.querySelector(".drop-zone")?.remove();
        return;
      }
      if (panes.length > 1 && side !== "center") side = "center";
      ev.preventDefault();
      ev.stopPropagation();
      if (ev.dataTransfer) ev.dataTransfer.dropEffect = tab ? "move" : "copy";
      zone(side);
    },
    true,
  );
  body.addEventListener("dragleave", (ev) => {
    if (!body.contains(ev.relatedTarget as Node)) body.querySelector(".drop-zone")?.remove();
  });
  body.addEventListener(
    "drop",
    (ev) => {
      const z = body.querySelector<HTMLElement>(".drop-zone");
      if (!z) return;
      const side = z.dataset.side as Side;
      ev.preventDefault();
      ev.stopPropagation();
      clearMarks();
      if (dragsTab(ev)) {
        const key = Number(ev.dataTransfer!.getData(TAB_MIME));
        if (side === "center") {
          if (paneOf(key) !== i) moveTo(key, i);
        } else split(key, side);
      } else {
        const id = host!.viewDragged(ev);
        if (id) openViewAt(id, side, i);
      }
    },
    true,
  );
}

function initSplitter() {
  splitter.addEventListener("pointerdown", (ev) => {
    if (ev.button !== 0) return;
    ev.preventDefault();
    splitter.setPointerCapture(ev.pointerId);
    const r = area.getBoundingClientRect();
    const move = (e: PointerEvent) => {
      const f = orientation === "row" ? (e.clientX - r.left) / r.width : (e.clientY - r.top) / r.height;
      ratio = Math.min(0.85, Math.max(0.15, f));
      layout();
    };
    const up = () => {
      splitter.removeEventListener("pointermove", move);
      splitter.removeEventListener("pointerup", up);
      remember();
      host?.show();
    };
    splitter.addEventListener("pointermove", move);
    splitter.addEventListener("pointerup", up);
  });
  splitter.addEventListener("dblclick", () => {
    ratio = 0.5;
    remember();
    update();
  });
}
