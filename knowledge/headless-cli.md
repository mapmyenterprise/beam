# jArchi Headless / CLI

How Archi scripts run without the GUI. This is the basis for automated testing.

## Befehl
```
Archi.exe -application com.archimatetool.commandline.app -consoleLog -nosplash \
          [--loadModel "C:\path\model.archimate"] \
          --script.runScript "C:\path\script.ajs"
```
Convenient wrapper: [../tools/run-jarchi.ps1](../tools/run-jarchi.ps1)
```powershell
.\tools\run-jarchi.ps1 -Script .\tests\probe-model-info.ajs -Model .\tests\models\broken-test.archimate
```

## Flags
| Flag | Purpose |
|---|---|
| `-application com.archimatetool.commandline.app` | starts the CLI app instead of the GUI |
| `-consoleLog` | sends `console.log` to stdout (otherwise invisible) |
| `-nosplash` | no splash screen |
| `--loadModel <path>` | load a model before the script, so `model` is set |
| `--script.runScript <path>` | the jArchi script to run |

Several `--loadModel` options and several commands can be chained; the order on the command line counts.

## Headless quirks
1. **`selection` is empty.** There is no UI selection. Scripts must not depend on `selection`; use `$(...)`/`model` instead.
2. **GUI dialogs block.** `window.alert/prompt/confirm`, `promptOpenFile()` and others wait for a user who never comes, so the runner kills the process after the timeout. Write headless-safe scripts (parameters/properties instead of dialogs).
   ⚠️ **This also applies to self-built SWT dialogs, and `Display.getCurrent()` does NOT protect against them:**
   headless it returns a **real Display**, not `null` (confirmed 2026-09-07). A guard
   `if (!Display.getCurrent())` therefore never triggers. `PlatformUI.isWorkbenchRunning()`
   (headless `false`) is reliable; alternatives are
   `System.getProperty("eclipse.application")` (= `com.archimatetool.commandline.app`) or
   `typeof shell === "undefined"`. See error-log 2026-09-07.
3. **The engine default can differ** from the GUI; see [engines-nashorn-vs-graal.md](engines-nashorn-vs-graal.md).
4. **`console.show()/hide()`** are headless no-ops; only `console.log/error` produce output (with `-consoleLog`).
5. **Single-instance lock:** If the Archi GUI runs at the same time, the CLI start can collide (workspace lock). Close the GUI, **or** (confirmed 2026-09-04, works while the GUI is running) pass a separate workspace with `-data`. `tools/run-jarchi.ps1` has no parameter for this, so start Archi directly; jArchi is loaded from `%APPDATA%\Archi\dropins` even with a different workspace:
   ```powershell
   $args = '-data "<temp>\ws" -application com.archimatetool.commandline.app -consoleLog -nosplash ' +
           '--loadModel "<model>.archimate" --script.runScript "<script>.ajs"'
   $p = Start-Process "C:\Program Files\Archi\Archi.exe" -ArgumentList $args `
        -RedirectStandardOutput $out -RedirectStandardError $err -PassThru -NoNewWindow
   $p.WaitForExit(300000)
   ```
   Read the output as the runner does, with `Get-Content -Encoding Default` (Windows-1252, see below).
6. **Exit code:** A thrown exception should make the run fail. The runner returns the exit code; a timeout counts as an error.
7. **Saving is explicit.** Nothing is saved automatically headless; call `model.save()` or set the target path deliberately, and only against **sandbox models** in `tests/models/`.

## ⚠️ Paths with spaces (confirmed 2026-06-16)
Archi's Eclipse CLI parser **splits unquoted paths at the space**, giving errors like
`Could not load model: C:\Users\Peter` and `Script Provider not found for file: C:\Users\Peter`.
The trigger here was the "Proton Drive" path. In addition, **PowerShell 5.1 `Start-Process
-ArgumentList @(array)` does NOT quote the array elements**. Solution in the runner: ONE argument string with
explicit `"..."` around every path. (Already implemented in `run-jarchi.ps1`.) → [error-log.md](error-log.md).

Also: Archi's launcher often returns **exit code `null`** despite success, which the runner treats as 0.
Script errors sometimes appear only in **STDERR** despite exit 0, so always read STDERR too.

**Encoding (confirmed 2026-06-16):** jArchi's CLI console output is written in the **system code page
(Windows-1252)**, NOT UTF-8. Umlauts (`console.log("Präfix")`) otherwise appear as
`Pr�fix`. The runner therefore reads the output as `Default` (ANSI) and writes it out again as UTF-8 via
`[Console]::OutputEncoding = UTF8`. → [error-log.md](error-log.md).

## Headless-safe script skeleton
```js
// Detect whether a model was loaded (CLI); otherwise abort cleanly.
if (!model) {
    console.error("Kein Modell geladen. Mit --loadModel starten.");
} else {
    console.log("Modell: " + model.name + " | Elemente: " + $("element").size());
    // ... the actual logic, without window.* dialogs ...
}
```

## Self-created models: global `$()` selectors do **not** work
Verified 2026-09-21, jArchi 1.12.0 / GraalVM. If a script runs **without** `--loadModel` and creates its
own model (`$.model.create(...)`, e.g. `tests/build-*.ajs`), there is no *current model*.
Every global selector throws:

```
FAIL $("element").size()   -> ArchiScriptException: Could not get the currently selected model.
FAIL $("#" + id).size()    -> ArchiScriptException: Could not get the currently selected model.
OK   m.find("element")     -> 2
OK   m.find("#" + id)      -> 1
OK   $(view).children()    -> 1
OK   $(el).rels()          -> 1
```

**Rule:** in scripts that create their own model, select only **model-scoped** (`m.find(...)`) or
**object-scoped** (`$(obj).rels()`, `$(view).children()`). A bare `$("element")` is only
correct when the script runs **with** `-Model`.

Addition: `$(m).find("element")` also returns the **diagram objects** (double counting with views),
`m.find("element")` does not. See [api-cheatsheet.md](api-cheatsheet.md) and
[error-log.md](error-log.md).

## Import/export providers of the Archi CLI (without jArchi), verified 2026-10-14, Archi 5.10.0
Source of the option names: `sources/archi/*commandline*/src/**/*Provider.java`. Examples and all
commands: [../tests/fixtures/exchange/README.md](../tests/fixtures/exchange/README.md).

| Option | Provider (priority) | Purpose |
|---|---|---|
| `--createEmptyModel [template]` | Core (8) | empty model as the current model |
| `--loadModel <file>` | Core (10) | load a model |
| `--csv.import <x-elements.csv>` | CSV (20) | CSV into the current model; sibling files by suffix |
| `--xmlexchange.import <file.xml>` | XML Exchange (20) | OEF file to a **new** current model (XSD validation first) |
| `--importModel <file>` `[--importModel.update]` `[--importModel.updateAll]` | Model Import (20) | merge into the current model |
| `--script.runScript <ajs>` | jArchi (30) | script |
| `--csv.export <dir>` `[--csv.exportDelimiter ","\|";"\|"\t"]` `[--csv.exportEncoding "UTF-8"\|"UTF-8 BOM"\|"ANSI"]` `[--csv.exportFilenamePrefix p]` `[--csv.exportExcelCompatible]` `[--csv.exportStripNewLines]` | CSV (40) | CSV export |
| `--xmlexchange.export <file.xml>` `[--xmlexchange.exportFolders]` `[--xmlexchange.exportLang en]` | XML Exchange (40) | OEF export + XSD validation |
| `--saveModel <file>` | Core (50) | save the current model |
| `--abortOnException` | Core | abort after the first provider exception (exit -1) |

Quirks:
1. **Order = priority, not command line** (`CentralScrutinizer.runProviders` sorts). Import → script → export →
   save therefore always runs in this order, however the options are written. Each provider runs at most once.
2. **Errors do not abort:** A provider exception is only written as a stack trace to stderr; the
   following providers keep running. `--saveModel` then saves the unchanged model, and the exit code stays `null`/0.
   A missing input path is even logged only as `[CSV] <path> does not exist.` So check success on the stdout line
   (`CSV Imported!`, `XML Imported!`, `Model Imported!`, `Validated!`), or set `--abortOnException`.
3. Relative paths are relative to the working directory of the started process (with `Start-Process` = the current
   PowerShell directory). In every case put all paths in `"..."`.
4. `--importModel` prints **no** status messages (added/synchronized), only `[Model Import] Model Imported!`.
5. `tools/run-jarchi.ps1` only knows `-Script`/`-Model`. For provider-only runs start Archi directly with `Start-Process` and ONE
   argument string (pattern in quirk 5 above).

## Linux

Verified 2026-10-23 with Archi 5.10.0 and jArchi 1.12.0 (error-log 2026-10-23).

- Archi: the `Archi-Linux64-5.10.0.tgz` unpacked to `~/.local/opt/Archi`; the binary is `~/.local/opt/Archi/Archi`
  (it has its own JRE in `jre/`). Run it directly for headless work, not a desktop wrapper that sets GUI variables.
- jArchi: unpack the `.archiplugin` (a ZIP) into `~/.archi/dropins`, leaving out the `archi-plugin` marker entry:
  `unzip jArchi_1.12.0.archiplugin -x archi-plugin -d ~/.archi/dropins`. This is what *Manage Plug-ins* does.
- Create `~/Documents/Archi/scripts` before the first headless run, otherwise every script fails with
  `Invalid CommonJS root folder`.
- Wrapper: `tools/run-jarchi.sh -s script.ajs [-m model.archimate] [-t seconds]` (Archi path: `$ARCHI_BIN`
  or `archiLinux` in `tools/archi-config.json`; creates the scripts folder; exit 124 on timeout; warns
  when the output shows an error, since Archi exits 0 when a script throws). Plain command:
  ```sh
  timeout 180 ~/.local/opt/Archi/Archi -application com.archimatetool.commandline.app -consoleLog -nosplash \
      [--loadModel model.archimate] --script.runScript script.ajs
  ```
  stdout works directly on Linux (no temp-file redirect needed). Ignore the line
  `WARNING: Using incubator modules: jdk.incubator.vector`.
- `timeout` also ends the JVM: the launcher `Archi` starts `jre/bin/java` as a child, and after a
  timeout on a hanging script (`while (true) {}`) no headless process was left (2026-10-23).
- A headless run worked while the Archi GUI was open (2026-10-23, probe and fixture script);
  close the GUI anyway if a run hangs or reports a locked workspace (point 5 above).
- Saved models are LF, not CRLF (see error-log 2026-10-23).
