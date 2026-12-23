// Line curves and line jumps (story 104) against Archi: tests/build-fixture-line-curves.ajs recorded
// what Archi's RoundedPolylineConnection draws for every connection of tests/fixtures/line-curves.archimate,
// with both preferences on and with each one alone.
//   npm run wasm && npm run test:unit
import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { initSync, ArchiModel } from "../src/pkg/archimate.js";
import { drawnLines, drawnPoints } from "../src/line-path.ts";

initSync({ module: readFileSync(new URL("../src/pkg/archimate_bg.wasm", import.meta.url)) });
const read = (path) => readFileSync(new URL(`../../tests/fixtures/${path}`, import.meta.url), "utf8");

const text = (points) => points.map((p) => p.join(",")).join(" ");
const points = (s) => s.split(" ").map((p) => p.split(",").map(Number));
const expected = read("expected/line-curves.txt")
  .trim()
  .split("\n")
  .map((l) => Object.fromEntries(l.split("|").map((f) => [f.slice(0, f.indexOf("=")), f.slice(f.indexOf("=") + 1)])));

for (const [curves, jumps] of [
  [true, true],
  [true, false],
  [false, true],
]) {
  test(`Beam draws the lines through Archi's points (curves ${curves}, jumps ${jumps})`, () => {
    const rows = expected.filter((r) => r.curves === String(curves) && r.jumps === String(jumps));
    assert.equal(rows.length, 43);
    const drawn = drawnLines(
      rows.map((r) => points(r.points)),
      { curves, jumps },
    );
    rows.forEach((r, i) => assert.equal(text(drawn[i]), r.drawn, r.case));
  });
}

test("the core routes the fixture's connections through Archi's points", () => {
  const model = ArchiModel.fromXml(read("line-curves.archimate"), 1n);
  const id = /<element xsi:type="archimate:ArchimateDiagramModel" name="Lines" id="([^"]+)"/.exec(read("line-curves.archimate"))[1];
  const routed = new Map(model.renderView(id).connections.map((c) => [c.id, text(c.points)]));
  for (const r of expected) assert.equal(routed.get(r.conn), r.points, r.case);
});

test("with both off a line keeps its points", () => {
  const line = [
    [0, 0],
    [50, 0],
    [50, 50],
  ];
  const cross = [
    [20, -20],
    [20, 20],
  ];
  const segments = drawnPoints(line, [cross], { curves: false, jumps: false });
  assert.equal(text(segments), "0,0 50,0 50,0 50,50");
});

test("a bendpoint on the line's end does not break the drawing", () => {
  const drawn = drawnPoints(
    [
      [10, 10],
      [10, 10],
      [60, 10],
    ],
    [],
    { curves: true, jumps: true },
  );
  assert.ok(drawn.flat().every(Number.isFinite));
});
