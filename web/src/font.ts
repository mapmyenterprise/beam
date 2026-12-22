// Fonts of figures and connections as Archi stores them (backlog 90e): the `font` attribute is an
// SWT `FontData` string, `1|<name>|<height pt>|<style>|<platform>|…`; style bits 1 bold, 2 italic.
// Archi on Windows writes the LOGFONT part too (tests/fixtures/expected/appearance.archimate):
// `1|Arial|14.0|1|WINDOWS|1|0|0|0|0|700|0|0|0|1|0|0|0|0|Arial` (lfWeight 700 for bold, lfItalic 1).
// No attribute = the default view font, Segoe UI 9 pt on Windows (FontFactory), 12 px at 96 DPI.

export interface FontSpec {
  name: string;
  /** Height in points. */
  size: number;
  bold: boolean;
  italic: boolean;
}

export const DEFAULT_FONT: FontSpec = { name: "Segoe UI", size: 9, bold: false, italic: false };

/** Fonts offered in the inspector besides the current one (common on Windows, macOS and Linux). */
export const FONT_NAMES = [
  "Segoe UI",
  "Arial",
  "Calibri",
  "Cambria",
  "Consolas",
  "Courier New",
  "Georgia",
  "Helvetica",
  "Tahoma",
  "Times New Roman",
  "Trebuchet MS",
  "Verdana",
];

/** Read a stored `FontData` string; anything unreadable is the default font (as SWT falls back). */
export function parseFont(data: string | null | undefined): FontSpec {
  const parts = (data ?? "").split("|");
  if (parts.length < 4 || parts[0] !== "1" || !parts[1]) return { ...DEFAULT_FONT };
  const size = Number.parseFloat(parts[2]);
  const style = Number.parseInt(parts[3], 10);
  if (!Number.isFinite(size) || size <= 0 || !Number.isFinite(style)) return { ...DEFAULT_FONT };
  return { name: parts[1], size, bold: (style & 1) !== 0, italic: (style & 2) !== 0 };
}

export function isDefaultFont(f: FontSpec): boolean {
  return f.name === DEFAULT_FONT.name && f.size === DEFAULT_FONT.size && !f.bold && !f.italic;
}

/** Java's `Float.toString` for the sizes a font dialog offers: 14 -> "14.0", 10.5 -> "10.5". */
function javaFloat(n: number): string {
  return Number.isInteger(n) ? `${n}.0` : String(n);
}

/**
 * The string Archi on Windows stores for a font (`FontData(name, height, style).toString()`), or
 * `null` for the default font, which Archi does not store (`FontCompoundCommand`).
 */
export function fontData(f: FontSpec): string | null {
  if (isDefaultFont(f)) return null;
  const style = (f.bold ? 1 : 0) | (f.italic ? 2 : 0);
  const logfont = [1, 0, 0, 0, 0, f.bold ? 700 : 0, f.italic ? 1 : 0, 0, 0, 1, 0, 0, 0, 0];
  return [1, f.name, javaFloat(f.size), style, "WINDOWS", ...logfont, f.name].join("|");
}

/** Pixels at 96 DPI (Archi's 9 pt = 12 px). */
export function fontPx(f: FontSpec): number {
  return (f.size * 96) / 72;
}

/** CSS `font` shorthand for drawing and measuring. */
export function cssFont(f: FontSpec): string {
  const fallback = /mono|courier|consolas/i.test(f.name) ? "monospace" : "system-ui, sans-serif";
  return `${f.italic ? "italic " : ""}${f.bold ? "bold " : ""}${Math.round(fontPx(f) * 100) / 100}px "${f.name}", ${fallback}`;
}

/** Text line height in px: 16 for the default 12 px Segoe UI, in proportion for other sizes. */
export function lineHeight(f: FontSpec): number {
  return Math.round((fontPx(f) * 4) / 3);
}
