// Release check, step 3 of the checklist in docs/RELEASES.md: the release build's WASM package opens
// two models written by Archi, changes each, and saves them to tests/models/, where real Archi then
// has to open them (tests/probe-release-check.ajs):
//   release-all-types.archimate  every element and relationship type (fixture notation.archimate), plain XML
//   release-images.archimate     specializations with images (fixture specializations.archimate), Archi's ZIP
// Run after `npm run build` (it builds the release WASM package):
//   node tools/release-models.mjs
import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { initSync, ArchiModel } from "../src/pkg/archimate.js";

const at = (path) => new URL(path, import.meta.url);
initSync({ module: readFileSync(at("../src/pkg/archimate_bg.wasm")) });
mkdirSync(at("../../tests/models/"), { recursive: true });

for (const [name, fixture] of [
  ["release-all-types", "notation.archimate"],
  ["release-images", "expected/specializations.archimate"],
]) {
  const model = ArchiModel.fromBytes(readFileSync(at(`../../tests/fixtures/${fixture}`)), 1n);
  const goal = model.createConcept("Goal", "Release check");
  model.rename(goal, "Release check goal");
  const bytes = model.toBytes();
  writeFileSync(at(`../../tests/models/${name}.archimate`), bytes);
  const { elements, relationships, views } = model.summary();
  const zip = bytes[0] === 0x50 && bytes[1] === 0x4b;
  console.log(
    `${name}.archimate: ${zip ? "ZIP" : "XML"}, ${elements} elements, ${relationships} relationships, ${views} views, images: ${model.imagePaths().join(", ") || "none"}`,
  );
}
