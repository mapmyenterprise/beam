import { readFileSync } from "node:fs";
import { defineConfig } from "vite";

// One version for the project (CHANGELOG.md): the app shows the one in package.json.
const { version } = JSON.parse(readFileSync(new URL("./package.json", import.meta.url), "utf8")) as { version: string };

export default defineConfig({
  define: { __BEAM_VERSION__: JSON.stringify(version) },
  // Relative asset URLs: the release ZIP (beam-web-X.Y.Z.zip) runs from any folder of a static web server.
  base: "./",
  // wasm-pack's `--target web` output loads its .wasm via `new URL(..., import.meta.url)`,
  // which Vite handles natively; keep it out of dependency pre-bundling.
  optimizeDeps: { exclude: ["./src/pkg"] },
  server: { fs: { allow: [".."] } },
  // Workers are one classic script each: Chromium starts no module worker in a frame without origin,
  // where jArchi scripts run (src/jarchi/sandbox.ts).
  worker: { format: "iife" },
});
