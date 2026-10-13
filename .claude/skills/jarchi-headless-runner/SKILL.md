---
name: jarchi-headless-runner
description: Run and test jArchi scripts headlessly by launching Archi in command-line mode. Use when asked to run/execute/test a jArchi or .ajs script, validate that an Archi script works, reproduce a jArchi error, or check console output without opening the Archi GUI.
---

# jArchi Headless Runner

Launch Archi's command-line application to run a jArchi script without the GUI and capture
its console output and exit code.

## Use the wrapper script
```powershell
.\tools\run-jarchi.ps1 -Script .\tests\<name>.ajs [-Model .\tests\models\<model>.archimate] [-TimeoutSec 120]
```
Run it through the Bash tool, e.g.:
```
powershell -ExecutionPolicy Bypass -File "tools\run-jarchi.ps1" -Script "tests\probe-model-info.ajs" -Model "tests\models\broken-test.archimate"
```
It prints STDOUT, STDERR and the exit code. Paths and the Archi.exe location come from
`tools/archi-config.json`.

## What it runs under the hood
```
Archi.exe -application com.archimatetool.commandline.app -consoleLog -nosplash \
          [--loadModel <model>] --script.runScript <script>
```

## Interpreting results
- **Exit 0 + expected log output** → success.
- **TIMEOUT (process killed)** → the script almost certainly called a **blocking GUI dialog**
  (`window.prompt/alert/confirm`, file picker) or waited on input. Fix the script to be
  headless-safe — do **not** just raise the timeout.
- **Java/JS stack trace in STDERR** → read it, map it to an engine/jArchi quirk, fix, and
  **record it** (see `jarchi-knowledge-capture`).
- **`model is undefined`** → pass `-Model` (the CLI only sets `model` after `--loadModel`).
- **Exit 0 but no completion marker** → likely a swallowed `StackOverflowError` (e.g. unguarded
  recursion over composition self-loops). Always log and check a `=== done ===` marker.

## Safety
- Run write/save scripts only against sandbox models in `tests/models/`.
- If the Archi GUI is open, a workspace lock can block the CLI — close it or use a separate data dir.

Details and quirks: `knowledge/headless-cli.md` and `knowledge/engines-nashorn-vs-graal.md`.
