// Where figures' images go (story 107) against Archi: tests/build-fixture-figure-images.ajs recorded where
// Archi draws a 48 x 24 image at each of the ten positions, on every element type in both figure types, on
// groups, notes and view references, and with wide or no outlines.
import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { imageBox } from "../src/notation/image.ts";

const rows = readFileSync(new URL("../../tests/fixtures/expected/figure-images.txt", import.meta.url), "utf8")
  .trim()
  .split("\n")
  .filter((l) => l.startsWith("image|"))
  .map((l) => Object.fromEntries(l.split("|").flatMap((f) => (f.includes("=") ? [f.split("=")] : []))));

test("images are drawn where Archi draws them", () => {
  assert.equal(rows.length, 148);
  for (const r of rows) {
    const [, , width, height] = r.bounds.split(",").map(Number);
    const node = {
      kind: r.kind.replace("DiagramModel", "").replace("ArchimateObject", "DiagramObject"),
      element_kind: r.element || null,
      figure_type: Number(r.type),
      border_type: Number(r.border),
      line_width: Number(r.width),
      // -1: the figure's default, which draws an outline.
      line_style: Math.max(0, Number(r.style)),
      x: 0,
      y: 0,
      width,
      height,
    };
    const at = [...Array(10).keys()].map((image_position) => {
      const b = imageBox({ ...node, image_position }, [48, 24]);
      return [b.x, b.y, b.width, b.height].map((v) => v + 0).join(",");
    });
    assert.equal(at.join(" "), r.at, `${r.kind} ${r.element} type ${r.type} border ${r.border} width ${r.width} style ${r.style}`);
  }
});
