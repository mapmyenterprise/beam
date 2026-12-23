// Element palette (right side), grouped by layer like Archi's palette. Each entry shows the
// element's Archi icon; click it to arm the create tool, or drag it onto the view.

import { t } from "./i18n";
import { darker, defaultFill, derivedLine, figureFor, type Colors } from "./notation";
import { hideHintTooltip, hintFor, showHintTooltip } from "./hints/hints";

export const PALETTE_MIME = "application/x-beam-new-element";

const SVG_NS = "http://www.w3.org/2000/svg";

export const FOLDER_LABEL: Record<string, string> = {
  view: "View",
  strategy: "Strategy",
  business: "Business",
  application: "Application",
  technology: "Technology & Physical",
  motivation: "Motivation",
  implementation_migration: "Implementation & Migration",
  other: "Other",
};

/** A type's name for people: "Business Actor", "Assignment", "Course of Action" (Archi's spelling). */
export const label = (kind: string) => (kind === "CourseOfAction" ? "Course of Action" : kind.replace(/Relationship$/, "").replace(/([a-z])([A-Z])/g, "$1 $2"));

/**
 * 20×20 icon: the figure's corner icon on its layer colour, cropped to the icon's own bounds
 * (measured after insertion, so `fitIcons` must run once the palette is in the document).
 * Types without a corner icon show their notation shape.
 */
export function elementIcon(kind: string): SVGSVGElement {
  // Notes and groups are not ArchiMate elements: their own default fills.
  const fill = kind === "Group" || kind === "Note" ? defaultFill(null, kind) : defaultFill(kind, "DiagramObject");
  const colors: Colors = { fill, line: derivedLine(fill), darker: darker(fill), icon: "#000000" };
  const fig = figureFor(kind);
  const svg = document.createElementNS(SVG_NS, "svg");
  svg.setAttribute("class", "icon");
  svg.setAttribute("width", "20");
  svg.setAttribute("height", "20");
  if (kind === "Junction") {
    svg.setAttribute("viewBox", "0 0 20 20");
    svg.innerHTML = `<circle cx="10" cy="10" r="5" fill="#000"/>`;
    return svg;
  }
  if (kind === "Legend") {
    // A list of coloured entries.
    svg.setAttribute("viewBox", "0 0 20 20");
    const rows = ["#ffffb5", "#b5ffff", "#c9e7b7"].map(
      (c, i) => `<rect x="4.5" y="${4.5 + i * 4}" width="3" height="3" fill="${c}"/><path d="M9.5,${6 + i * 4} h6"/>`,
    );
    svg.innerHTML = `<g stroke="#5c5c5c"><rect x="1.5" y="1.5" width="17" height="17" rx="2" fill="#ffffff"/>${rows.join("")}</g>`;
    return svg;
  }
  const b = { x: 0, y: 0, width: 60, height: 40 };
  svg.innerHTML = fig.icon ? `<g class="fig">${fig.icon(b, colors)}</g>` : `<g class="fig">${(fig.body1 ?? fig.body0)(b, colors)}</g>`;
  svg.dataset.fill = fill;
  svg.dataset.hasIcon = fig.icon ? "1" : "";
  svg.dataset.kind = kind;
  return svg;
}

/** Drawing bounds of each type's icon: every row of a type draws the same icon, measured once. */
const iconBounds = new Map<string, { x: number; y: number; width: number; height: number }>();

/**
 * Crop each icon's viewBox to its drawing; icons sit on a tile in their layer colour.
 *
 * Measures first, then writes: a measurement after a write makes the browser lay the page out
 * again, so measuring and writing row by row made refreshing a tree of thousands of rows take
 * seconds (backlog 91). Bounds are cached per type; icons not rendered yet (in a closed folder)
 * measure as empty and are not cached.
 */
export function fitIcons(...roots: ParentNode[]) {
  const found = roots.flatMap((root) => [...root.querySelectorAll<SVGSVGElement>("svg.icon[data-fill]")]);
  const icons = found.flatMap((svg) => {
    const g = svg.querySelector<SVGGElement>("g.fig");
    if (!g) return [];
    const kind = svg.dataset.kind ?? "";
    let bb = iconBounds.get(kind);
    if (!bb) {
      try {
        const r = g.getBBox();
        bb = { x: r.x, y: r.y, width: r.width, height: r.height };
      } catch {
        return [];
      }
      if (kind && (bb.width || bb.height)) iconBounds.set(kind, bb);
    }
    return [{ svg, g, bb }];
  });
  for (const { svg, g, bb } of icons) {
    const pad = svg.dataset.hasIcon ? 3 : 0.5;
    const size = Math.max(bb.width, bb.height) + 2 * pad;
    const x = bb.x + bb.width / 2 - size / 2;
    const y = bb.y + bb.height / 2 - size / 2;
    svg.setAttribute("viewBox", `${x} ${y} ${size} ${size}`);
    if (svg.dataset.hasIcon) {
      const bg = document.createElementNS(SVG_NS, "rect");
      Object.entries({
        x,
        y,
        width: size,
        height: size,
        rx: size / 6,
        fill: svg.dataset.fill!,
        stroke: derivedLine(svg.dataset.fill!),
        "stroke-width": size / 20,
      }).forEach(([k, v]) => bg.setAttribute(k, String(v)));
      svg.insertBefore(bg, g);
    }
    delete svg.dataset.fill;
  }
}

export interface PaletteHandlers {
  /**
   * Entry clicked: arm the create tool for this type. `sticky`: Shift+click or a double-click keeps
   * it after it created something (Archi's palette mouse listener, `PROPERTY_UNLOAD_WHEN_FINISHED`).
   */
  pick(kind: string, sticky: boolean): void;
  /** Pointer on an entry (Archi updates the Hints view on palette hover). */
  hover?(kind: string): void;
}

export function buildPalette(host: HTMLElement, types: { kind: string; folder: string }[], h: PaletteHandlers) {
  host.replaceChildren();
  const title = document.createElement("div");
  title.className = "palette-title";
  title.textContent = t("Palette");
  title.title = t("Click an entry, then the view. Shift+click or double-click keeps it active until Esc.");
  host.appendChild(title);
  for (const [folder, name] of Object.entries(FOLDER_LABEL)) {
    const group = document.createElement("details");
    group.className = "palette-group";
    group.open = true;
    const s = document.createElement("summary");
    s.textContent = name;
    group.appendChild(s);
    const grid = document.createElement("div");
    grid.className = "palette-items";
    for (const t of types.filter((t) => t.folder === folder)) {
      const b = document.createElement("button");
      b.className = "palette-item";
      b.dataset.kind = t.kind;
      b.setAttribute("aria-description", hintFor(t.kind)?.summary ?? label(t.kind));
      b.addEventListener("mouseenter", () => {
        showHintTooltip(b, hintFor(t.kind));
        h.hover?.(t.kind);
      });
      b.addEventListener("mouseleave", hideHintTooltip);
      b.addEventListener("pointerdown", hideHintTooltip);
      b.draggable = true;
      const name = document.createElement("span");
      name.textContent = label(t.kind);
      b.append(elementIcon(t.kind), name);
      b.addEventListener("click", (ev) => h.pick(t.kind, ev.shiftKey || ev.detail > 1));
      b.addEventListener("dragstart", (e) => {
        e.dataTransfer?.setData(PALETTE_MIME, t.kind);
        if (e.dataTransfer) e.dataTransfer.effectAllowed = "copy";
      });
      grid.appendChild(b);
    }
    group.appendChild(grid);
    host.appendChild(group);
  }
  fitIcons(host);
}

/**
 * Show only the types the open view's viewpoint allows; a group with nothing left disappears
 * (Archi's `ArchimateDiagramEditorPalette.createArchimateElementGroup`).
 */
export function filterPalette(host: HTMLElement, allowed: (kind: string) => boolean) {
  host.querySelectorAll<HTMLDetailsElement>(".palette-group").forEach((group) => {
    let any = false;
    group.querySelectorAll<HTMLElement>(".palette-item").forEach((b) => {
      const ok = allowed(b.dataset.kind!);
      b.hidden = !ok;
      any ||= ok;
    });
    group.hidden = !any;
  });
}

/** Highlight the armed type (or none); `sticky` marks a tool that stays active. */
export function markPalette(host: HTMLElement, kind: string | null, sticky = false) {
  host.querySelectorAll<HTMLElement>(".palette-item").forEach((b) => {
    b.classList.toggle("active", b.dataset.kind === kind);
    b.classList.toggle("sticky", sticky && b.dataset.kind === kind);
  });
}
