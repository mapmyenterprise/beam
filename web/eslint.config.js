// Lint rules for the web UI and the UI tests (backlog 78), type-aware: each file is checked with
// its TypeScript project (`tsconfig.json` for src, `e2e/tsconfig.json` for the tests).
import tseslint from "typescript-eslint";

export default tseslint.config(
  { ignores: ["dist/**", "src/pkg/**", "src/generated/**", "test-results/**", "playwright-report/**", "node_modules/**"] },
  {
    files: ["**/*.ts"],
    extends: [tseslint.configs.recommendedTypeChecked],
    languageOptions: {
      parserOptions: { projectService: { allowDefaultProject: ["playwright.config.ts", "vite.config.ts"] }, tsconfigRootDir: import.meta.dirname },
    },
    rules: {
      "@typescript-eslint/no-floating-promises": "error",
      // Async DOM event listeners are fine: a failure reaches the console like a synchronous one.
      // Promise-returning functions in places typed `() => void` are still reported.
      "@typescript-eslint/no-misused-promises": ["error", { checksVoidReturn: { arguments: false } }],
    },
  },
  {
    // Untyped by nature: script values in the jArchi runtime, and what tests read from the page.
    // Elsewhere the core's data has types generated from Rust (backlog 51).
    files: ["src/jarchi/runtime.ts", "e2e/**/*.ts", "bench/**/*.ts"],
    rules: {
      "@typescript-eslint/no-unsafe-argument": "off",
      "@typescript-eslint/no-unsafe-assignment": "off",
      "@typescript-eslint/no-unsafe-call": "off",
      "@typescript-eslint/no-unsafe-member-access": "off",
      "@typescript-eslint/no-unsafe-return": "off",
    },
  },
  {
    // The jArchi runtime reproduces JavaScript's own conversions of script values (`String(x)`,
    // template strings), works on untyped script objects and throws a sentinel to stop a script.
    files: ["src/jarchi/runtime.ts"],
    rules: {
      "@typescript-eslint/no-explicit-any": "off",
      "@typescript-eslint/no-base-to-string": "off",
      "@typescript-eslint/restrict-template-expressions": "off",
      "@typescript-eslint/only-throw-error": "off",
    },
  },
  {
    // Tests stub browser APIs that are async by contract.
    files: ["e2e/**/*.ts"],
    rules: { "@typescript-eslint/require-await": "off" },
  },
  {
    // Every spec runs under the Content Security Policy: `test` comes from e2e/test.ts.
    files: ["e2e/**/*.ts"],
    ignores: ["e2e/test.ts"],
    rules: { "no-restricted-imports": ["error", { paths: [{ name: "@playwright/test", message: "Import from ./test." }] }] },
  },
);
