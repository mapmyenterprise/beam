// Business and application element figures, translated from Archi's
// com.archimatetool.editor/diagram/figures/elements/*Figure.java (+ *FigureDelegate.java).
//
// Coordinates: Archi computes in integer Draw2d units and GDI+ strokes odd line widths with a
// half-pixel offset, so every stroked Archi coordinate p becomes p + 0.5 here. Type 1 shapes use
// Archi's `applyLineWidthOffset` rectangle (x, y, w-1, h-1).
import { fmt, rect, rounded } from "./shapes";
import type { Box, Colors, Figure } from "./types";

type R = { x: number; y: number; w: number; h: number };
const idiv = (a: number, b: number) => Math.trunc(a / b);
/** `applyLineWidthOffset(graphics)` for line width 1. */
const lw = (b: Box): R => ({ x: b.x, y: b.y, w: b.width - 1, h: b.height - 1 });
/** Point with GDI+'s half-pixel stroke offset. */
const p = (x: number, y: number) => `${fmt(x + 0.5)},${fmt(y + 0.5)}`;

/**
 * SWT `Path.addArc(x, y, w, h, start, sweep)` (degrees, counter-clockwise on screen).
 * `join` = connect from the current point with a line (GDI+ does inside an open figure).
 */
function arc(x: number, y: number, w: number, h: number, start: number, sweep: number, join: boolean): string {
  const rx = w / 2,
    ry = h / 2,
    cx = x + rx,
    cy = y + ry;
  const at = (a: number) => p(cx + rx * Math.cos((a * Math.PI) / 180), cy - ry * Math.sin((a * Math.PI) / 180));
  const seg = (to: number) => ` A${fmt(rx)},${fmt(ry)} 0 0 ${sweep > 0 ? 0 : 1} ${at(to)}`;
  let d = `${join ? "L" : "M"}${at(start)}`;
  // Split into ≤180° pieces so the large-arc flag can stay 0.
  const n = Math.ceil(Math.abs(sweep) / 180 - 1e-9);
  for (let i = 1; i <= n; i++) d += seg(start + (sweep * i) / n);
  return d;
}

const shape = (d: string, c: Colors) => `<path d="${d}" fill="${c.fill}" stroke="${c.line}" stroke-width="1"/>`;
const line = (d: string, color: string) => `<path d="${d}" fill="none" stroke="${color}" stroke-width="1"/>`;
const oval = (x: number, y: number, w: number, h: number, f: string, s: string) =>
  `<ellipse cx="${fmt(x + w / 2 + 0.5)}" cy="${fmt(y + h / 2 + 0.5)}" rx="${fmt(w / 2)}" ry="${fmt(h / 2)}" fill="${f}" stroke="${s}" stroke-width="1"/>`;
/** Draw2d `drawRectangle(x, y, w, h)` (covers w+1 × h+1 pixels). */
const box = (x: number, y: number, w: number, h: number, f: string, s: string, rx = 0) =>
  `<rect x="${fmt(x + 0.5)}" y="${fmt(y + 0.5)}" width="${fmt(w)}" height="${fmt(h)}"${rx ? ` rx="${fmt(rx)}"` : ""} fill="${f}" stroke="${s}" stroke-width="1"/>`;
const poly = (x: number, y: number, pts: number[][]) => pts.map(([dx, dy], i) => `${i ? "L" : "M"}${p(x + dx, y + dy)}`).join(" ") + " Z";

/**
 * `AbstractTextControlContainerFigure#getFigurePositionFromTextPosition` for the default
 * text position (top) and alignment (centre).
 */
function figurePos(r: R, ratio: number): R {
  if (r.h * ratio <= r.w) {
    const w = Math.trunc(r.h * ratio);
    return { ...r, x: r.x + idiv(r.w - w, 2), w };
  }
  const h = Math.trunc(r.w / ratio);
  return { ...r, y: r.y + r.h - h, h };
}
/** Bounds shrunk by ceil(lineWidth / 2) = 1. */
const shrunk = (b: Box): R => ({ x: b.x + 1, y: b.y + 1, w: b.width - 2, h: b.height - 2 });
const right = (b: Box) => b.x + b.width;
/** Text area moved down (Rectangle.y += dy; height unchanged, as in Archi). */
/** `getTextControlMarginHeight() == 0` for type 1: cancel the renderer's 4-px top/bottom text margin. */
const noMarginY = (b: Box): Box => ({ ...b, y: b.y - 4, height: b.height + 8 });
const down =
  (dy: number) =>
  (b: Box): Box => ({ ...b, y: b.y + dy });

// ── figures ──

// BusinessActorFigure
const actor: Figure = {
  body0: rect,
  iconOffset: 17,
  icon: (b, c) => {
    const x = right(b) - 11,
      y = b.y + 4;
    return (
      oval(x, y, 6, 6, "none", c.icon) +
      line(
        `M${p(x + 3, y + 6)} L${p(x + 3, y + 12)} M${p(x - 1, y + 17)} L${p(x + 3, y + 12)} L${p(x + 7, y + 17)} M${p(x - 1, y + 9)} L${p(x + 7, y + 9)}`,
        c.icon,
      )
    );
  },
  body1: (b, c) => {
    const r = figurePos({ x: b.x, y: b.y, w: b.width, h: b.height }, 2 / 3);
    const d = Math.min(idiv(r.w, 2), idiv(r.h, 3));
    const cx = r.x + idiv(r.w, 2),
      cy = r.y + idiv(r.h + 1, 2);
    const top = cy - idiv(d, 2);
    return (
      shape(arc(cx - idiv(d, 2), cy - d - idiv(d, 2), d, d, 0, 360, false) + " Z", c) +
      `<path d="M${p(cx, top)} L${p(cx, top + d)} M${p(cx - d, top + 2 * d - 1)} L${p(cx, top + d)} L${p(cx + d, top + 2 * d - 1)} M${p(cx - d, cy - idiv(d, 4))} L${p(cx + d, cy - idiv(d, 4))}" fill="none" stroke="${c.line}" stroke-width="1" stroke-linecap="round"/>`
    );
  },
  text1: noMarginY,
};

// BusinessRoleFigure (type 1: CylinderFigureDelegate)
const role: Figure = {
  body0: rect,
  icon: (b, c) => {
    const x = right(b) - 18,
      y = b.y + 7;
    return line(`${arc(x, y, 5, 8, 90, 180, false)} L${p(x + 12, y + 8)} M${p(x + 2, y)} L${p(x + 12, y)}`, c.icon) + oval(x + 10, y, 5, 8, "none", c.icon);
  },
  body1: (b, c) => {
    const r = lw(b),
      e = idiv(r.w, 4),
      rx = r.x + r.w - e;
    return shape(`${arc(r.x, r.y, e, r.h, 90, 180, false)} ${arc(rx, r.y, e, r.h, 270, 180, true)} Z`, c) + line(arc(rx, r.y, e, r.h, 90, 180, false), c.line);
  },
};

// CollaborationFigure
const collaboration: Figure = {
  body0: rect,
  icon: (b, c) => {
    const x = right(b) - 18,
      y = b.y + 7;
    return oval(x + 4, y, 10, 10, "none", c.icon) + oval(x, y, 10, 10, "none", c.icon);
  },
  body1: (b, c) => {
    const r = figurePos(shrunk(b), 1.5);
    let d: number,
      x1 = r.x;
    if (r.w <= r.h) d = (r.w / 3) * 2;
    else {
      d = Math.min(r.h, (r.w / 3) * 2);
      x1 += r.w / 2 - d * 0.75;
    }
    const y = r.y + (r.h - d) / 2;
    // Both fills first, then both outlines (so each circle's outline shows through the other).
    const x2 = x1 + d / 2;
    return oval(x1, y, d, d, c.fill, "none") + oval(x2, y, d, d, c.fill, "none") + oval(x1, y, d, d, "none", c.line) + oval(x2, y, d, d, "none", c.line);
  },
};

// InterfaceFigure
const iface: Figure = {
  body0: rect,
  iconOffset: 22,
  icon: (b, c) => {
    const x = right(b) - 14,
      y = b.y + 6;
    return oval(x, y, 10, 10, "none", c.icon) + line(`M${p(x, y + 5)} L${p(x - 7, y + 5)}`, c.icon);
  },
  body1: (b, c) => {
    const r = figurePos(shrunk(b), 1);
    return oval(r.x, r.y, r.w, r.h, c.fill, c.line);
  },
  text1: noMarginY,
};

// ProcessFigure (type 1: ProcessFigureDelegate)
const process: Figure = {
  body0: (b, c) => rounded(b, c),
  icon: (b, c) =>
    line(
      poly(right(b) - 18, b.y + 10, [
        [0, 0],
        [8, 0],
        [8, -3],
        [14, 2],
        [8, 7],
        [8, 4],
        [0, 4],
      ]),
      c.icon,
    ),
  body1: (b, c) => {
    const r = lw(b),
      x1 = r.x + r.w * 0.7,
      y1 = r.y + idiv(r.h, 5),
      y2 = r.y + r.h - idiv(r.h, 5);
    return shape(
      `M${p(r.x, y1)} L${p(x1, y1)} L${p(x1, r.y + 0.5)} L${p(r.x + r.w, r.y + r.h / 2)} L${p(x1, r.y + r.h - 0.5)} L${p(x1, y2)} L${p(r.x, y2)} Z`,
      c,
    );
  },
  text1: (b) => ({ ...b, y: b.y + idiv(b.height, 5) }),
};

// FunctionFigure
const func: Figure = {
  body0: (b, c) => rounded(b, c),
  icon: (b, c) =>
    line(
      poly(right(b) - 16, b.y + 19, [
        [0, 0],
        [0, -9],
        [6, -14],
        [12, -9],
        [12, 0],
        [6, -6],
      ]),
      c.icon,
    ),
  body1: (b, c) => {
    const r = lw(b),
      y1 = r.y + idiv(r.h, 5),
      y2 = r.y + r.h - idiv(r.h, 5),
      mx = r.x + idiv(r.w, 2);
    return shape(`M${p(r.x, r.y + r.h)} L${p(r.x, y1)} L${p(mx, r.y)} L${p(r.x + r.w, y1)} L${p(r.x + r.w, r.y + r.h)} L${p(mx, y2)} Z`, c);
  },
};

// InteractionFigure
const interaction: Figure = {
  body0: (b, c) => rounded(b, c),
  icon: (b, c) => {
    const x = right(b) - 12,
      y = b.y + 5;
    return (
      line(`${arc(x - 5, y, 10, 12, 90, 180, false)} L${p(x, y - 0.5)}`, c.icon) +
      line(`${arc(x - 2, y, 10, 12, -90, 180, false)} L${p(x + 3, y + 12.5)}`, c.icon)
    );
  },
  body1: (b, c) => {
    const r = figurePos(shrunk(b), 1 / 0.86);
    const F = 0.86,
      GAP = 1 - F;
    let d: number,
      x1 = r.x,
      x2: number;
    if (r.w <= r.h) {
      d = r.w * F;
      x2 = r.x + r.w;
    } else {
      d = Math.min(r.h, r.w * 0.85);
      x1 = Math.trunc(x1 + ((r.w - d) / 2 - (d * GAP) / 2));
      x2 = Math.trunc(x1 + d + d * GAP);
    }
    const y = r.y + (r.h - d) / 2;
    return shape(`${arc(x1, y, d, d, 90, 180, false)} Z ${arc(x2 - d, y, d, d, 270, 180, false)} Z`, c);
  },
  text1: noMarginY,
};

// EventFigure
const event: Figure = {
  body0: (b, c) => rounded(b, c),
  iconOffset: 22,
  icon: (b, c) => {
    const x = right(b) - 20,
      y = b.y + 6;
    return line(
      `${arc(x - 4, y, 8, 9, 270, 180, false)} ${arc(x + 8, y, 8, 9, 270, 180, false)} M${p(x, y)} L${p(x + 12, y)} M${p(x, y + 9)} L${p(x + 12, y + 9)}`,
      c.icon,
    );
  },
  body1: (b, c) => {
    const r = lw(b),
      ind = Math.min(idiv(r.h, 3), idiv(r.w, 3)),
      cy = r.y + idiv(r.h, 2) - 1,
      ax = r.x + r.w - ind;
    return shape(
      `M${p(r.x + 0.5, r.y)} L${p(r.x + ind, cy)} L${p(r.x + 0.5, r.y + r.h)} L${p(ax, r.y + r.h)} ${arc(ax - ind, r.y, ind * 2, r.h, -90, 180, true)} Z`,
      c,
    );
  },
};

// ServiceFigure (type 1: ServiceFigureDelegate)
const service: Figure = {
  body0: (b, c) => rounded(b, c),
  iconOffset: 22,
  icon: (b, c) => box(right(b) - 20, b.y + 7, 16, 9, "none", c.icon, 4),
  body1: (b, c) => {
    const r = lw(b),
      aw = Math.min(b.height, idiv(b.width * 8, 10));
    return `<rect x="${fmt(r.x + 0.5)}" y="${fmt(r.y + 0.5)}" width="${fmt(r.w)}" height="${fmt(r.h)}" rx="${fmt(aw / 2)}" ry="${fmt(b.height / 2)}" fill="${c.fill}" stroke="${c.line}" stroke-width="1"/>`;
  },
};

// ObjectFigure (type 1: ObjectFigureDelegate, TOP_MARGIN = 12)
const objectBody1 = (b: Box, c: Colors) => {
  const r = lw(b);
  return box(r.x, r.y, r.w, r.h, c.fill, c.line) + line(`M${p(r.x, r.y + 12)} L${p(r.x + r.w, r.y + 12)}`, c.line);
};
const object: Figure = {
  body0: rect,
  icon: (b, c) => {
    const x = right(b) - 17,
      y = b.y + 6;
    return box(x, y, 13, 10, "none", c.icon) + line(`M${p(x, y + 3)} L${p(x + 13, y + 3)}`, c.icon);
  },
  body1: objectBody1,
  text1: down(12 - 4),
};

// ContractFigure (extends ObjectFigure)
const contract: Figure = {
  ...object,
  icon: (b, c) => {
    const x = right(b) - 17,
      y = b.y + 6;
    return box(x, y, 13, 10, "none", c.icon) + line(`M${p(x, y + 3)} L${p(x + 13, y + 3)} M${p(x, y + 7)} L${p(x + 13, y + 7)}`, c.icon);
  },
  body1: (b, c) => {
    const yb = b.y + b.height - 12;
    return objectBody1(b, c) + line(`M${p(b.x, yb)} L${p(right(b) - 0.5, yb)}`, c.line);
  },
};

/** `DeliverableFigure.getFigurePath(curveHeight, rect, inset)`. */
function wave(curve: number, r: R, inset: number): string {
  const bottom = r.y + r.h,
    rt = r.x + r.w,
    cy = bottom - curve,
    q = idiv(r.w, 4);
  return `M${p(r.x + inset, r.y + inset)} L${p(r.x + inset, cy - 1)} Q${p(r.x + q, bottom + curve - inset)} ${p(r.x + idiv(r.w, 2) + 1, cy)} Q${p(rt - q, cy - curve - 1)} ${p(rt - inset, cy)} L${p(rt - inset, r.y + inset)} Z`;
}

// RepresentationFigure (extends DeliverableFigure: icon origin, offset 21)
const representation: Figure = {
  body0: rect,
  iconOffset: 21,
  icon: (b, c) => {
    const x = right(b) - 18,
      y = b.y + 6;
    return line(wave(1.5, { x, y, w: 14, h: 10 }, 0.5) + ` M${p(x, y + 3)} L${p(x + 14, y + 3)}`, c.icon);
  },
  body1: (b, c) => {
    const r = lw(b);
    return shape(wave(6, r, 0), c) + line(`M${p(r.x, r.y + 12)} L${p(r.x + r.w, r.y + 12)}`, c.line);
  },
  text1: down(12 - 4 - 1),
};

// ProductFigure
const product: Figure = {
  body0: rect,
  icon: (b, c) => {
    const x = right(b) - 17,
      y = b.y + 6;
    return box(x, y, 13, 10, "none", c.icon) + box(x, y, 6, 3, "none", c.icon);
  },
  body1: (b, c) => {
    const r = lw(b),
      mx = r.x + idiv(r.w, 2);
    return box(r.x, r.y, r.w, r.h, c.fill, c.line) + line(`M${p(r.x, r.y + 12)} L${p(mx, r.y + 12)} L${p(mx, r.y)}`, c.line);
  },
  text1: down(12 - 4 - 1),
};

// ApplicationComponentFigure (INDENT = 10, nubs filled with the darker colour)
const component: Figure = {
  body0: rect,
  icon: (b, c) => {
    const x = right(b) - 14,
      y = b.y + 19;
    return (
      line(
        `M${p(x, y)} L${p(x, y - 4)} M${p(x, y - 6)} L${p(x, y - 8)} M${p(x, y - 11)} L${p(x, y - 13)} L${p(x + 10, y - 13)} L${p(x + 10, y)} L${p(x - 0.5, y)}`,
        c.icon,
      ) +
      box(x - 3, y - 11, 6, 2.5, "none", c.icon) +
      box(x - 3, y - 6, 6, 2.5, "none", c.icon)
    );
  },
  body1: (b, c) => {
    const r = lw(b),
      x = r.x + 10;
    return (
      box(x, r.y, r.w - 10, r.h, c.fill, "none") +
      line(
        `M${p(x, r.y + 10)} L${p(x, r.y)} L${p(r.x + r.w, r.y)} L${p(r.x + r.w, r.y + r.h)} L${p(x, r.y + r.h)} L${p(x, r.y + 43)} M${p(x, r.y + 23)} L${p(x, r.y + 30)}`,
        c.line,
      ) +
      box(r.x, r.y + 10, 20, 13, c.darker, c.line) +
      box(r.x, r.y + 30, 20, 13, c.darker, c.line)
    );
  },
  text1: (b) => ({ ...b, x: b.x + 18, width: b.width - 18 }),
};

/** Figure classes Archi shares across the Business, Application, Technology (and Implementation) layers. */
export const shared = { service, process, func, interaction, event, iface, collaboration };

export const business: Record<string, Figure> = {
  BusinessActor: actor,
  BusinessRole: role,
  BusinessCollaboration: collaboration,
  BusinessInterface: iface,
  BusinessProcess: process,
  BusinessFunction: func,
  BusinessInteraction: interaction,
  BusinessEvent: event,
  BusinessService: service,
  BusinessObject: object,
  Contract: contract,
  Representation: representation,
  Product: product,
  ApplicationComponent: component,
  ApplicationCollaboration: collaboration,
  ApplicationInterface: iface,
  ApplicationFunction: func,
  ApplicationInteraction: interaction,
  ApplicationProcess: process,
  ApplicationEvent: event,
  ApplicationService: service,
  DataObject: object,
};
