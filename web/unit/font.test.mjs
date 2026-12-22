// Fonts as Archi stores them (backlog 90e): the strings Beam writes are the ones real Archi wrote in
// tests/fixtures/expected/appearance.archimate (tests/build-fixture-appearance.ajs).
//   npm run test:unit
import { test } from "node:test";
import assert from "node:assert/strict";
import { DEFAULT_FONT, cssFont, fontData, lineHeight, parseFont } from "../src/font.ts";

const ARCHI = {
  arialBold14: "1|Arial|14.0|1|WINDOWS|1|0|0|0|0|700|0|0|0|1|0|0|0|0|Arial",
  segoeItalic11: "1|Segoe UI|11.0|2|WINDOWS|1|0|0|0|0|0|1|0|0|1|0|0|0|0|Segoe UI",
  segoeBoldItalic9: "1|Segoe UI|9.0|3|WINDOWS|1|0|0|0|0|700|1|0|0|1|0|0|0|0|Segoe UI",
  courier10: "1|Courier New|10.0|0|WINDOWS|1|0|0|0|0|0|0|0|0|1|0|0|0|0|Courier New",
};

test("reads Archi's font strings", () => {
  assert.deepEqual(parseFont(ARCHI.arialBold14), { name: "Arial", size: 14, bold: true, italic: false });
  assert.deepEqual(parseFont(ARCHI.segoeItalic11), { name: "Segoe UI", size: 11, bold: false, italic: true });
  assert.deepEqual(parseFont(ARCHI.segoeBoldItalic9), { name: "Segoe UI", size: 9, bold: true, italic: true });
  // Other platforms' strings and the short form SWT reads everywhere.
  assert.deepEqual(parseFont("1|Sans|10.0|0|GTK|1|"), { name: "Sans", size: 10, bold: false, italic: false });
  assert.deepEqual(parseFont("1|Lucida Grande|12.0|2|COCOA|1|LucidaGrande-Italic"), { name: "Lucida Grande", size: 12, bold: false, italic: true });
  // No font or garbage: the default view font.
  assert.deepEqual(parseFont(null), DEFAULT_FONT);
  assert.deepEqual(parseFont("Arial 12"), DEFAULT_FONT);
});

test("writes what Archi writes on Windows; the default font is not stored", () => {
  for (const s of Object.values(ARCHI)) assert.equal(fontData(parseFont(s)), s);
  assert.equal(fontData(DEFAULT_FONT), null);
  assert.equal(fontData({ ...DEFAULT_FONT, size: 10.5 }), "1|Segoe UI|10.5|0|WINDOWS|1|0|0|0|0|0|0|0|0|1|0|0|0|0|Segoe UI");
});

test("draws at 96 DPI: 9 pt = 12 px with 16 px lines", () => {
  assert.equal(cssFont(DEFAULT_FONT), '12px "Segoe UI", system-ui, sans-serif');
  assert.equal(lineHeight(DEFAULT_FONT), 16);
  assert.equal(cssFont(parseFont(ARCHI.arialBold14)), 'bold 18.67px "Arial", system-ui, sans-serif');
  assert.equal(cssFont(parseFont(ARCHI.courier10)), '13.33px "Courier New", monospace');
});
