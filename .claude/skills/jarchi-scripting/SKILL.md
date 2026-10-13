---
name: jarchi-scripting
description: Write, review and debug jArchi scripts (Archi/ArchiMate JavaScript, .ajs files). Use whenever the task involves jArchi, Archi scripting, ArchiMate model automation, the jArchi API ($ / model / selection / console), or "why does my Archi script fail". Loads the project's jArchi knowledge base (jArchi-vs-JavaScript differences, Nashorn/GraalVM engine quirks, API cheatsheet) so generated scripts are correct and headless-safe.
---

# jArchi Scripting

jArchi is the JavaScript scripting plugin for **Archi** (ArchiMate tool). It runs on a JVM
JS engine (**Nashorn** or **GraalVM JS**) — **not** Node.js and **not** a browser.

## Always start by loading the knowledge base
Read these (relative to project root) before writing or fixing a script:
- `knowledge/jarchi-vs-javascript.md` — the differences from normal JS (read this first).
- `knowledge/engines-nashorn-vs-graal.md` — Nashorn vs GraalVM JS.
- `knowledge/api-cheatsheet.md` — selectors, collections, model/element/view API.
- `knowledge/headless-cli.md` — headless behaviour and quirks.
- `knowledge/patterns.md` — proven, tested snippets.
- `knowledge/error-log.md` — known failures + fixes (scan before debugging).

## Rules baked into every script
1. **No Node/browser APIs:** no npm, DOM, `fetch`, `setTimeout` (`load()`/local `require` only). Use jArchi globals
   (`$`, `model`, `console`, `selection`) and `Java.type(...)` for stdlib needs.
2. **Headless-safe:** never rely on `selection` (empty in CLI); never call `window.alert/prompt/
   confirm` or file-picker dialogs (they block headless runs).
3. **Engine-portable** unless told otherwise: avoid `for each`, `with`, and Nashorn-only builtins.
4. **Verify by running** (see the `jarchi-headless-runner` skill) and read real output before "done".
5. **Writes go to `tests/models/` sandboxes**, never the user's real models, unless asked.
6. **Specializations:** create before assigning (`createSpecialization`, not idempotent → try/catch);
   clear with `null`, not `""`.
7. **Composition traversal always carries a visited-set** (self-loops/cycles are valid ArchiMate).

## After a failure
Capture it as knowledge — see the `jarchi-knowledge-capture` skill and append to
`knowledge/error-log.md`. This is mandatory, not optional.

## For non-trivial jArchi work
Delegate to the **`jarchi-specialist`** subagent (test-oracle specialist: generates and verifies
reference `.archimate` files with real Archi for the Rust/WASM modeller), which owns this workflow end-to-end.
