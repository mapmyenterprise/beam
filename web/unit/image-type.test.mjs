// What counts as an image of a model (story 75): the bytes decide, not the name.
//   npm run test:unit
import { test } from "node:test";
import assert from "node:assert/strict";
import { imageDataUrl, imageType, imageUrl } from "../src/image-type.ts";

const bytes = (text) => Uint8Array.from(text, (c) => c.charCodeAt(0));

test("raster images by their first bytes", () => {
  const all = {
    "image/png": "\x89PNG\r\n\x1a\n",
    "image/jpeg": "\xff\xd8\xff\xe0",
    "image/gif": "GIF89a",
    "image/bmp": "BM....",
    "image/x-icon": "\0\0\x01\0",
    "image/webp": "RIFF\x01\x02\x03\x04WEBP",
    "image/tiff": "II*\0",
  };
  for (const [type, start] of Object.entries(all)) assert.equal(imageType(bytes(start + "rest")), type);
});

test("SVG with what may stand before it, and nothing else that is text", () => {
  for (const start of [
    "<svg/>",
    "﻿<svg xmlns='x'>",
    `<?xml version="1.0"?>\n<!-- a > b -->\n<!DOCTYPE svg PUBLIC "-//W3C//DTD SVG 1.1//EN" "x.dtd">\n<svg>`,
    `<!DOCTYPE svg [ <!ENTITY a "b"> ]><svg>`,
  ])
    assert.equal(imageType(new TextEncoder().encode(start)), "image/svg+xml", start);
  for (const other of ["", "<!doctype html><script>1</script>", "<html><svg></svg></html>", "<!-- <svg> --><html>", "<svgx>", "text <svg>", "PK\x03\x04"])
    assert.equal(imageType(bytes(other)), undefined, other);
  // Endless beginnings are answered at once.
  const start = performance.now();
  imageType(bytes("<!DOCTYPE " + "<!---->".repeat(5000)));
  imageType(bytes("<?" + " <?a?>".repeat(5000)));
  assert.ok(performance.now() - start < 500);
});

test("an SVG gets an address without origin, what is no image none", () => {
  assert.equal(imageUrl(bytes("<svg/>")), "data:image/svg+xml;base64,PHN2Zy8+");
  const png = imageUrl(bytes("\x89PNG\r\n\x1a\n"));
  assert.match(png, /^blob:/);
  URL.revokeObjectURL(png);
  assert.equal(imageUrl(bytes("<html>")), undefined);
  assert.equal(imageDataUrl(bytes("<html>")), undefined);
});
