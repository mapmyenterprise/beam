import { defineConfig } from "vite";

export default defineConfig({
  // wasm-pack's `--target web` output loads its .wasm via `new URL(..., import.meta.url)`,
  // which Vite handles natively; keep it out of dependency pre-bundling.
  optimizeDeps: { exclude: ["./src/pkg"] },
  server: { fs: { allow: [".."] } },
  // The jArchi script worker imports the WASM package (ES module with import.meta.url).
  worker: { format: "es" },
});
