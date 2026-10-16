# E4 · Scripting and automation

**Goal:** jArchi scripts run in Beam with the same result as in Archi, so existing scripts keep
working; later, extensions (plugins) build on the same runtime.

## Open

### 64 · jArchi API, priority B · F · P3 · [ ]
- Notes and groups, specializations, re-pointing relationship ends from scripts, fonts, bendpoints.
  Each with an oracle script in `tests/jarchi-oracle/` run in real Archi (jarchi-specialist).

### 36 · Plugins / extensions · F · P3 · [?]
- How others extend Beam (new exporters, validators, panels, notations), building on the jArchi
  runtime (9) and the versioned formats (34). Raised 2026-10-14; undecided. To decide together with
  the public API (65), since an extension and an API client need the same command layer.

## Done

| # | Story | Proof |
|---|---|---|
| 9 | jArchi scripts in the browser against the open model (`$()`, `model`, `console`, `.prop()`, create/delete elements, relationships, views; `view.viewpoint`, `labelExpression`) | `scripts.spec.ts`: the oracle scripts in `tests/jarchi-oracle/` give the same output and saved model as real Archi. Open part: 64 |
| 10 | Script console: open or paste a script, run, see console output, undo the whole run as one step | `scripts.spec.ts` |

Note: a script run returns the whole model as XML today; that hides the details of the run from
history and sync (50). The images it used to lose are kept since bug 44 was fixed.
