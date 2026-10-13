// Shared drawing helpers for figures. Coordinates follow Archi: on screen at 100 % a 1-px outline
// sits inside the bounds (`applyLineWidthOffset` shrinks by 1), so outlines use x+0.5 / w-1.

import type { Box, Colors } from "./types";

export const fmt = (n: number) => (Math.round(n * 100) / 100).toString();

/** `<path>` with fill and outline. */
export function path(d: string, fill: string, stroke: string, extra = ""): string {
  return `<path d="${d}" fill="${fill}" stroke="${stroke}" stroke-width="1"${extra ? " " + extra : ""}/>`;
}

/** Stroke-only `<path>` for icon glyphs (Archi icons: line width 1, antialiased). */
export function stroke(d: string, color: string, width = 1): string {
  return `<path d="${d}" fill="none" stroke="${color}" stroke-width="${width}" stroke-linecap="round" stroke-linejoin="round"/>`;
}

/** Filled `<path>` for solid glyph parts. */
export function fill(d: string, color: string): string {
  return `<path d="${d}" fill="${color}" stroke="none"/>`;
}

/** Outline geometry: inset half a pixel so a 1-px stroke stays inside the bounds. */
export function inner(b: Box): Box {
  return { x: b.x + 0.5, y: b.y + 0.5, width: b.width - 1, height: b.height - 1 };
}

/** `RectangleFigureDelegate`. */
export function rect(b: Box, c: Colors): string {
  const r = inner(b);
  return `<rect x="${fmt(r.x)}" y="${fmt(r.y)}" width="${fmt(r.width)}" height="${fmt(r.height)}" fill="${c.fill}" stroke="${c.line}" stroke-width="1"/>`;
}

/** `RoundedRectangleFigureDelegate`: arc 20×20 (radius 10). */
export function rounded(b: Box, c: Colors, arc = 20): string {
  const r = inner(b);
  const rad = Math.min(arc / 2, r.width / 2, r.height / 2);
  return `<rect x="${fmt(r.x)}" y="${fmt(r.y)}" width="${fmt(r.width)}" height="${fmt(r.height)}" rx="${fmt(rad)}" ry="${fmt(rad)}" fill="${c.fill}" stroke="${c.line}" stroke-width="1"/>`;
}

/** `AbstractMotivationFigure#createFigurePath`: rectangle with corners cut by INSET = 10. */
export function octagon(b: Box, c: Colors, inset = 10): string {
  const r = inner(b);
  const { x, y } = r;
  const x2 = x + r.width;
  const y2 = y + r.height;
  const d = `M${fmt(x + inset)},${fmt(y)} L${fmt(x2 - inset)},${fmt(y)} L${fmt(x2)},${fmt(y + inset)} L${fmt(x2)},${fmt(y2 - inset)} L${fmt(x2 - inset)},${fmt(y2)} L${fmt(x + inset)},${fmt(y2)} L${fmt(x)},${fmt(y2 - inset)} L${fmt(x)},${fmt(y + inset)} Z`;
  return path(d, c.fill, c.line);
}

/** Ellipse outline/fill helper. */
export function ellipse(cx: number, cy: number, rx: number, ry: number, fillColor: string, strokeColor: string): string {
  return `<ellipse cx="${fmt(cx)}" cy="${fmt(cy)}" rx="${fmt(rx)}" ry="${fmt(ry)}" fill="${fillColor}" stroke="${strokeColor}" stroke-width="1"/>`;
}

// ── colours (ColorFactory) ──

function rgb(hex: string): [number, number, number] {
  const h = hex.replace("#", "");
  return [parseInt(h.slice(0, 2), 16), parseInt(h.slice(2, 4), 16), parseInt(h.slice(4, 6), 16)];
}

function hex([r, g, b]: number[]): string {
  return "#" + [r, g, b].map((v) => Math.max(0, Math.min(255, v)).toString(16).padStart(2, "0")).join("");
}

/** Java `(int)(c * f)` with float precision, per channel. */
function scale(color: string, f: number): string {
  if (!/^#[0-9a-f]{6}$/i.test(color)) return color;
  return hex(rgb(color).map((v) => Math.trunc(Math.fround(v * Math.fround(f)))));
}

/** `ColorFactory.getDerivedLineColor`: fill × 0.7f. */
export const derivedLine = (fillColor: string) => scale(fillColor, 0.7);
/** `ColorFactory.getDarkerColor`: fill × 0.9f. */
export const darker = (fillColor: string) => scale(fillColor, 0.9);
