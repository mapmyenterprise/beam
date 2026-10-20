# jArchi oracle expectations

Written by real **Archi 5.10.0** with **jArchi 1.12.0**, engine **GraalVM JS** (js-scriptengine 24.1.2,
`Graal.versionECMAScript` = 2024, `Graal.versionGraalVM` = "snapshot"), Java 21.0.11, Windows 11, headless,
fresh/default workspace preferences. Run 2026-10-14. Nothing here is hand-edited.
Scripts: `tests/jarchi-oracle/*.ajs` (+ `lib/helper.js`). Design and findings: `knowledge/jarchi-in-beam.md` §4.

Each script was run from the repo root, one at a time, with `basic.archimate` as the current model:

```
powershell -ExecutionPolicy Bypass -File tools\run-jarchi.ps1 -Script tests\jarchi-oracle\<name>.ajs -Model tests\fixtures\basic.archimate -TimeoutSec 180
```

`run-jarchi.ps1` passes the model as `--loadModel "<abs path>"` and the script as `--script.runScript "<abs path>"`
to `Archi.exe -application com.archimatetool.commandline.app -consoleLog -nosplash`; Archi's stdout/stderr go to temp
files, are read back as Windows-1252 and re-printed under `----- STDOUT -----` / `----- STDERR -----`.

Files:
- `<name>.out.txt`: only the stdout lines starting with `OUT|`, in order, prefix kept, LF line endings.
- `<name>.archimate`: the model the script saved to `tests/models/jarchi-<name>.archimate`, copied unchanged
  (Archi writes CRLF). New ids are Archi-generated; compare with id normalisation (`knowledge/jarchi-in-beam.md` §4.1).
- `errors.full.txt`: raw stdout followed by raw stderr of `errors.ajs`, captured directly from `Archi.exe`
  (same arguments, `Start-Process -RedirectStandardOutput/-RedirectStandardError`, no wrapper). Archi's own lines end
  in CRLF (`System.out.println`), jArchi `console.log` lines end in LF (`"\n"`), so the file mixes both. The last line
  is stderr.

All files are `-text` in `.gitattributes` (byte-identical).

| Script | Saves | Note |
|---|---|---|
| `select` | no | selectors and traversal, read only |
| `create` | `create.archimate` | elements (wrong folder is corrected), sub folder, relationships, access type, view, nesting, autoNest, view folder |
| `props` | `props.archimate` | properties (dup/update/empty key/null), documentation, rename via diagram object, model purpose and property |
| `delete` | `delete.archimate` | delete cascades: concept, diagram object, group by id, view, folder with content |
| `errors` | no | error message texts of host exceptions; `exit()` caught; `console.log` with several args. Model verified unchanged (`OUT|unchanged 13 9`, same counts as `select`) |
| `style` | `style.archimate` | appearance getter defaults, setters, bounds edit, fillColor reset with `null` |
| `viewpoint` | `viewpoint.archimate` | view viewpoint getter `{id, name}` (none, set, unknown id falls back to None), `isAllowedConceptForViewpoint`, `attr("viewpoint", id)` on a collection, `JSON.stringify` of the map (`{}`); saved with `layered` on Main View, Second View untouched |
| `load-exit` | `load-exit.archimate` | `load()` into global scope, `__DIR__`, `exit()` after save (rename after save is not in the file; `OUT|not reached` absent; Archi prints `Exited` on stdout) |
