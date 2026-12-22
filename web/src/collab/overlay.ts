// Presence drawn into the workbench (backlog 19.5, docs/collaboration-concept.md §4): coloured
// outlines on figures others selected, a dashed preview of what they are dragging, their named
// pointers on the same view, and a dot next to the views they have open in the model tree.
// Everything sits in its own SVG group or span, never reacts to the mouse, and is redrawn from the
// PresenceBoard whenever the canvas or the tree is drawn again.

import { t } from "../i18n";
import type { Peer } from "../generated/Peer";
import type { RenderView } from "../generated/RenderView";
import type { PresenceBoard } from "./presence";

const SVG_NS = "http://www.w3.org/2000/svg";
export const LAYER = "presence-layer";

function el<K extends keyof SVGElementTagNameMap>(tag: K, attrs: Record<string, string | number>): SVGElementTagNameMap[K] {
  const e = document.createElementNS(SVG_NS, tag);
  for (const [k, v] of Object.entries(attrs)) e.setAttribute(k, String(v));
  return e;
}

const round = (n: number) => Math.round(n * 100) / 100;

/** Screen width of a name tag: from the text length, no layout pass needed. */
const tagWidth = (peer: Peer) => Math.max(18, peer.name.length * 6.4 + 8);

/** A name tag: the peer's colour, white text, at (x, y) = its bottom-left corner, constant on screen. */
function tag(peer: Peer, x: number, y: number, scale: number): SVGGElement {
  const g = el("g", { class: "presence-tag", transform: `translate(${round(x)} ${round(y)}) scale(${round(1 / scale)})` });
  const text = el("text", { x: 4, y: -4, "font-size": 11, fill: "#fff" });
  text.textContent = peer.name;
  g.append(el("rect", { x: 0, y: -16, width: round(tagWidth(peer)), height: 16, rx: 3, fill: peer.color }), text);
  return g;
}

/**
 * Draw the presence layer into `svg` (the open view), replacing the previous one: outlines,
 * drag previews and, if `pointers`, the others' pointers.
 */
export function drawPresence(svg: SVGSVGElement, view: RenderView, board: PresenceBoard, scale: number, pointers: boolean) {
  svg.querySelector(`:scope > g.${LAYER}`)?.remove();
  const layer = el("g", { class: LAYER, "pointer-events": "none" });
  const px = (n: number) => n / scale;
  const nodes = new Map(view.nodes.map((n) => [n.id, n]));
  const connections = new Map(view.connections.map((c) => [c.id, c]));

  for (const [id, peers] of board.outlines(view)) {
    const n = nodes.get(id);
    const c = connections.get(id);
    // Tags of several people side by side above the outermost outline.
    let tagX = n ? n.x - px(3 + 3 * (peers.length - 1)) : 0;
    peers.forEach((peer, i) => {
      if (n) {
        const o = px(3 + 3 * i);
        layer.appendChild(
          el("rect", {
            class: "presence-outline",
            "data-id": id,
            "data-session": peer.session,
            x: round(n.x - o),
            y: round(n.y - o),
            width: round(n.width + 2 * o),
            height: round(n.height + 2 * o),
            rx: round(px(3)),
            fill: "none",
            stroke: peer.color,
            "stroke-width": round(px(2)),
          }),
        );
        layer.appendChild(tag(peer, tagX, n.y - px(3 + 3 * (peers.length - 1)), scale));
        tagX += px(tagWidth(peer) + 2);
      } else if (c) {
        layer.appendChild(
          el("polyline", {
            class: "presence-outline",
            "data-id": id,
            "data-session": peer.session,
            points: c.points.map(([x, y]) => `${x},${y}`).join(" "),
            fill: "none",
            stroke: peer.color,
            "stroke-width": round(px(5 + 3 * i)),
            "stroke-opacity": 0.45,
            "stroke-linecap": "round",
            "stroke-linejoin": "round",
          }),
        );
      }
    });
  }

  for (const d of board.dragging(view.id)) {
    for (const id of d.ids) {
      const n = nodes.get(id);
      if (!n) continue;
      layer.appendChild(
        el("rect", {
          class: "presence-drag",
          "data-id": id,
          "data-session": d.peer.session,
          x: n.x + d.dx,
          y: n.y + d.dy,
          width: n.width,
          height: n.height,
          fill: d.peer.color,
          "fill-opacity": 0.08,
          stroke: d.peer.color,
          "stroke-width": round(px(1.5)),
          "stroke-dasharray": `${round(px(5))} ${round(px(3))}`,
        }),
      );
    }
    const first = d.ids.map((id) => nodes.get(id)).find((n) => n);
    if (first) layer.appendChild(tag(d.peer, first.x + d.dx, first.y + d.dy - px(2), scale));
  }

  if (pointers) {
    for (const p of board.pointers(view.id)) {
      const g = el("g", { class: "presence-pointer", "data-session": p.peer.session, transform: `translate(${p.x} ${p.y}) scale(${round(1 / scale)})` });
      g.append(el("path", { d: "M0,0 L0,15 L4,11.5 L7,18 L9.5,17 L6.5,10.5 L11.5,10.5 Z", fill: p.peer.color, stroke: "#fff", "stroke-width": 1 }));
      const label = tag(p.peer, 10, 30, 1);
      g.append(label);
      layer.appendChild(g);
    }
  }
  svg.appendChild(layer);
}

/** A dot next to each view others have open in the model tree (and in search results). */
export function markViews(root: HTMLElement, views: Map<string, Peer[]>) {
  root.querySelectorAll(".presence-dots").forEach((e) => e.remove());
  for (const [view, peers] of views) {
    for (const row of root.querySelectorAll<HTMLElement>(`.item.view[data-id="${CSS.escape(view)}"]`)) {
      const dots = document.createElement("span");
      dots.className = "presence-dots";
      dots.title = t("Open by {names}", { names: peers.map((p) => p.name).join(", ") });
      for (const peer of peers) {
        const dot = document.createElement("span");
        dot.className = "presence-dot";
        dot.dataset.user = peer.user;
        dot.style.background = peer.color;
        dots.appendChild(dot);
      }
      row.appendChild(dots);
    }
  }
}
