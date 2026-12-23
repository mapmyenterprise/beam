// Element hints: what each element / relationship type is and how to use it, as in Archi's
// "Hints" view. Texts from Archi's com.archimatetool.help (MIT licence, see
// LICENSE-archi-hints.txt), extracted with tools/extract-hints.mjs.

import { t } from "../i18n";
import data from "./hints.json";

export interface Hint {
  title: string;
  summary: string;
  /** Sanitized HTML: p, b, i, h2, ul, li only. */
  html: string;
}

const HINTS = data as Record<string, Hint>;

/** Beam's kinds (element/relationship types, diagram object kinds, `view`, `folder`, `model`) → Archi's class names. */
const ALIASES: Record<string, string> = {
  Note: "DiagramModelNote",
  Group: "DiagramModelGroup",
  Legend: "DiagramModelLegend",
  view: "ArchimateDiagramModel",
  folder: "Folder",
  model: "ArchimateModel",
  "": "DiagramModelConnection",
};

export function hintFor(kind: string | null | undefined): Hint | undefined {
  if (kind === null || kind === undefined) return undefined;
  return HINTS[ALIASES[kind] ?? kind];
}

export const HINTS_CREDIT = t("Text from Archi's hints (MIT licence, © Phillip Beauvoir, Jean-Baptiste Sarrodie, The Open Group).");

/** Show a hint in the Hints panel. */
export function renderHint(host: HTMLElement, hint: Hint | undefined) {
  host.replaceChildren();
  if (!hint) {
    const p = document.createElement("p");
    p.className = "hint";
    p.textContent = t("Select an object or point at a palette entry to see what it is and how to use it.");
    host.appendChild(p);
    return;
  }
  const h = document.createElement("h3");
  h.textContent = hint.title;
  const body = document.createElement("div");
  body.className = "hint-body";
  body.innerHTML = hint.html; // sanitized at extraction time (tools/extract-hints.mjs)
  const credit = document.createElement("p");
  credit.className = "credit";
  credit.textContent = HINTS_CREDIT;
  host.append(h, body, credit);
}

let tip: HTMLElement | null = null;
let timer = 0;

/** Tooltip with the hint's title and summary next to `anchor`, after a short delay. */
export function showHintTooltip(anchor: HTMLElement, hint: Hint | undefined) {
  hideHintTooltip();
  if (!hint) return;
  timer = window.setTimeout(() => {
    tip = document.createElement("div");
    tip.className = "hint-tooltip";
    tip.setAttribute("role", "tooltip");
    const b = document.createElement("b");
    b.textContent = hint.title;
    const p = document.createElement("p");
    p.textContent = hint.summary;
    tip.append(b, p);
    document.body.appendChild(tip);
    const r = anchor.getBoundingClientRect();
    const t = tip.getBoundingClientRect();
    // Left of the palette, vertically at the entry; kept inside the window.
    tip.style.left = `${Math.max(4, r.left - t.width - 8)}px`;
    tip.style.top = `${Math.min(window.innerHeight - t.height - 4, Math.max(4, r.top))}px`;
  }, 350);
}

export function hideHintTooltip() {
  clearTimeout(timer);
  tip?.remove();
  tip = null;
}
