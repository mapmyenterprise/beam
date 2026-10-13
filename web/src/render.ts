// SVG rendering of a RenderView produced by the Rust core.
// Colours/line styles approximate Archi's defaults; see knowledge/archi-internals/rendering.md.

export interface RenderNode {
  id: string;
  kind: string;
  element_kind: string | null;
  element_id: string | null;
  name: string;
  x: number;
  y: number;
  width: number;
  height: number;
  depth: number;
  fill_color: string | null;
}

export interface RenderConnection {
  id: string;
  kind: string;
  relationship_kind: string | null;
  relationship_id: string | null;
  name: string;
  points: [number, number][];
}

export interface RenderView {
  id: string;
  name: string;
  nodes: RenderNode[];
  connections: RenderConnection[];
}

const SVG_NS = "http://www.w3.org/2000/svg";

const LAYER_FILL: [RegExp, string][] = [
  [/^(Capability|ValueStream|Resource|CourseOfAction)$/, "#f5deaa"],
  [/^(Business|Contract$|Representation$|Product$)/, "#ffffb5"],
  [/^(Application|DataObject$)/, "#b5ffff"],
  [/^(Technology|Node$|Device$|SystemSoftware$|CommunicationNetwork$|Path$|Artifact$|Equipment$|Facility$|DistributionNetwork$|Material$)/, "#c9e7b7"],
  [/^(Stakeholder|Driver|Assessment|Goal|Outcome|Principle|Requirement|Constraint|Meaning|Value)$/, "#ccccff"],
  [/^(WorkPackage|ImplementationEvent)$/, "#ffe0e0"],
  [/^(Deliverable|Plateau|Gap)$/, "#e0ffe0"],
  [/^Location$/, "#fbb875"],
];

function defaultFill(n: RenderNode): string {
  if (n.kind === "Group") return "#d2d7d7";
  if (n.kind === "Note") return "#ffffff";
  const k = n.element_kind ?? "";
  if (k === "Grouping") return "none";
  return LAYER_FILL.find(([re]) => re.test(k))?.[1] ?? "#ffffff";
}

interface LineStyle {
  dash?: string;
  start?: string;
  end?: string;
}

const LINE_STYLE: Record<string, LineStyle> = {
  CompositionRelationship: { start: "diamond-filled" },
  AggregationRelationship: { start: "diamond-hollow" },
  AssignmentRelationship: { start: "dot", end: "arrow-filled" },
  RealizationRelationship: { dash: "4 3", end: "triangle-hollow" },
  ServingRelationship: { end: "arrow-open" },
  AccessRelationship: { dash: "2 2", end: "arrow-open-small" },
  InfluenceRelationship: { dash: "6 3", end: "arrow-open" },
  TriggeringRelationship: { end: "arrow-filled" },
  FlowRelationship: { dash: "6 3", end: "arrow-filled" },
  SpecializationRelationship: { end: "triangle-hollow" },
  AssociationRelationship: {},
};

function el<K extends keyof SVGElementTagNameMap>(tag: K, attrs: Record<string, string | number>): SVGElementTagNameMap[K] {
  const e = document.createElementNS(SVG_NS, tag);
  for (const [k, v] of Object.entries(attrs)) e.setAttribute(k, String(v));
  return e;
}

function markers(): SVGDefsElement {
  const defs = el("defs", {});
  const add = (id: string, path: string, fill: string, refX: number, w = 12, h = 10) => {
    const m = el("marker", { id, viewBox: `0 0 ${w} ${h}`, refX, refY: h / 2, markerWidth: w, markerHeight: h, orient: "auto-start-reverse", markerUnits: "userSpaceOnUse" });
    m.appendChild(el("path", { d: path, fill, stroke: "#000" }));
    defs.appendChild(m);
  };
  add("diamond-filled", "M0,5 L6,1 L12,5 L6,9 Z", "#000", 0);
  add("diamond-hollow", "M0,5 L6,1 L12,5 L6,9 Z", "#fff", 0);
  add("dot", "M1,5 a4,4 0 1,0 8,0 a4,4 0 1,0 -8,0", "#000", 1);
  add("arrow-filled", "M0,0 L12,5 L0,10 Z", "#000", 12);
  add("arrow-open", "M0,0 L12,5 L0,10", "none", 12);
  add("arrow-open-small", "M0,1 L8,5 L0,9", "none", 8);
  add("triangle-hollow", "M0,0 L12,5 L0,10 Z", "#fff", 12);
  return defs;
}

/** Word-wrap a label into lines that fit `width` (rough char-width estimate). */
function wrap(text: string, width: number): string[] {
  const maxChars = Math.max(4, Math.floor(width / 6.5));
  const lines: string[] = [];
  for (const para of text.split(/\r?\n/)) {
    let line = "";
    for (const word of para.split(/\s+/)) {
      if (line && (line + " " + word).length > maxChars) {
        lines.push(line);
        line = word;
      } else {
        line = line ? line + " " + word : word;
      }
    }
    lines.push(line);
  }
  return lines;
}

export function renderSvg(
  view: RenderView,
  onSelect?: (n: RenderNode) => void,
  invalidRelationships: Set<string> = new Set(),
): SVGSVGElement {
  const maxX = Math.max(400, ...view.nodes.map((n) => n.x + n.width)) + 40;
  const maxY = Math.max(300, ...view.nodes.map((n) => n.y + n.height)) + 40;
  const svg = el("svg", { width: maxX, height: maxY, viewBox: `0 0 ${maxX} ${maxY}` });
  svg.appendChild(markers());

  const nodes = [...view.nodes].sort((a, b) => a.depth - b.depth);
  for (const n of nodes) {
    const g = el("g", { class: "node", "data-id": n.id });
    if (n.element_kind === "Junction") {
      g.appendChild(el("circle", { cx: n.x + n.width / 2, cy: n.y + n.height / 2, r: n.width / 2, fill: "#000" }));
    } else {
      g.appendChild(el("rect", { x: n.x, y: n.y, width: n.width, height: n.height, fill: n.fill_color ?? defaultFill(n), rx: n.kind === "Note" ? 0 : 2 }));
      // Containers (have children drawn on top) put the label at the top; leaf figures centre it.
      const top = n.kind === "Group" || nodes.some((c) => c.depth > n.depth && c.x >= n.x && c.y >= n.y && c.x + c.width <= n.x + n.width && c.y + c.height <= n.y + n.height);
      const lines = wrap(n.name, n.width - 8);
      const lineH = 15;
      const y0 = top || n.kind === "Note" ? n.y + 16 : n.y + n.height / 2 - ((lines.length - 1) * lineH) / 2 + 4;
      lines.forEach((line, i) => {
        const t = el("text", { x: n.kind === "Note" ? n.x + 6 : n.x + n.width / 2, y: y0 + i * lineH, "text-anchor": n.kind === "Note" ? "start" : "middle" });
        t.textContent = line;
        g.appendChild(t);
      });
    }
    if (onSelect) g.addEventListener("click", () => onSelect(n));
    svg.appendChild(g);
  }

  for (const c of view.connections) {
    const style = LINE_STYLE[c.relationship_kind ?? ""] ?? {};
    const invalid = c.relationship_id !== null && invalidRelationships.has(c.relationship_id);
    const attrs: Record<string, string> = { class: invalid ? "conn invalid" : "conn", points: c.points.map((p) => p.join(",")).join(" ") };
    if (style.dash) attrs["stroke-dasharray"] = style.dash;
    if (style.start) attrs["marker-start"] = `url(#${style.start})`;
    if (style.end) attrs["marker-end"] = `url(#${style.end})`;
    if (invalid) {
      const line = el("polyline", attrs);
      const title = el("title", {});
      title.textContent = `Invalid relationship: ${c.relationship_kind}`;
      line.appendChild(title);
      svg.appendChild(line);
    } else {
      svg.appendChild(el("polyline", attrs));
    }
    if (c.name) {
      const mid = c.points[Math.floor(c.points.length / 2) - (c.points.length % 2 === 0 ? 1 : 0)];
      const next = c.points[Math.min(c.points.indexOf(mid) + 1, c.points.length - 1)];
      const t = el("text", { x: (mid[0] + next[0]) / 2, y: (mid[1] + next[1]) / 2 - 4, "text-anchor": "middle" });
      t.textContent = c.name;
      svg.appendChild(t);
    }
  }
  return svg;
}
