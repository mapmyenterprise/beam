# jArchi Headless / CLI

Wie Archi-Skripte ohne GUI laufen — die Basis für automatisiertes Testen.

## Befehl
```
Archi.exe -application com.archimatetool.commandline.app -consoleLog -nosplash \
          [--loadModel "C:\pfad\modell.archimate"] \
          --script.runScript "C:\pfad\skript.ajs"
```
Bequemer Wrapper: [../tools/run-jarchi.ps1](../tools/run-jarchi.ps1)
```powershell
.\tools\run-jarchi.ps1 -Script .\tests\probe-model-info.ajs -Model .\tests\models\broken-test.archimate
```

## Flags
| Flag | Zweck |
|---|---|
| `-application com.archimatetool.commandline.app` | startet die CLI-App statt der GUI |
| `-consoleLog` | leitet `console.log` nach stdout (sonst unsichtbar) |
| `-nosplash` | kein Splash-Screen |
| `--loadModel <pfad>` | Modell vor dem Skript laden → `model` ist gesetzt |
| `--script.runScript <pfad>` | das auszuführende jArchi-Skript |

Mehrere `--loadModel` / mehrere Befehle sind verkettbar; Reihenfolge auf der Kommandozeile zählt.

## Headless-Eigenheiten (Quirks)
1. **`selection` ist leer.** Keine UI-Auswahl vorhanden. Skripte dürfen nicht von `selection` abhängen → über `$(...)`/`model` gehen.
2. **GUI-Dialoge blockieren.** `window.alert/prompt/confirm`, `promptOpenFile()` u. a. warten auf einen Nutzer, der nie kommt → der Runner killt nach Timeout. Headless-safe schreiben (Parameter/Properties statt Dialoge).
   ⚠️ **Das gilt auch für selbstgebaute SWT-Dialoge — und `Display.getCurrent()` schützt NICHT davor:**
   headless liefert es ein **echtes Display**, nicht `null` (bestätigt 2026-09-07). Ein Guard
   `if (!Display.getCurrent())` greift also nie. Zuverlässig ist
   `PlatformUI.isWorkbenchRunning()` (headless `false`), ersatzweise
   `System.getProperty("eclipse.application")` (= `com.archimatetool.commandline.app`) oder
   `typeof shell === "undefined"`. Siehe error-log 2026-09-07.
3. **Engine-Default kann abweichen** von der GUI → siehe [engines-nashorn-vs-graal.md](engines-nashorn-vs-graal.md).
4. **`console.show()/hide()`** sind headless No-ops; nur `console.log/error` erzeugen Ausgabe (mit `-consoleLog`).
5. **Single-Instance-Lock:** Läuft die Archi-GUI parallel, kann der CLI-Start kollidieren (Workspace-Lock). GUI schließen — **oder** (bestätigt 2026-09-04, funktioniert bei laufender GUI) einen eigenen Workspace per `-data` mitgeben. `tools/run-jarchi.ps1` kennt dafür keinen Parameter, deshalb Archi direkt starten; jArchi kommt aus `%APPDATA%\Archi\dropins` und wird trotz fremdem Workspace geladen:
   ```powershell
   $args = '-data "<temp>\ws" -application com.archimatetool.commandline.app -consoleLog -nosplash ' +
           '--loadModel "<modell>.archimate" --script.runScript "<skript>.ajs"'
   $p = Start-Process "C:\Program Files\Archi\Archi.exe" -ArgumentList $args `
        -RedirectStandardOutput $out -RedirectStandardError $err -PassThru -NoNewWindow
   $p.WaitForExit(300000)
   ```
   Ausgabe wie im Runner mit `Get-Content -Encoding Default` lesen (Windows-1252, s. u.).
6. **Exit-Code:** Eine geworfene Exception soll den Lauf fehlschlagen lassen — der Runner gibt den Exit-Code zurück; bei Timeout = Fehler.
7. **Speichern ist explizit.** Headless wird nichts automatisch gespeichert; `model.save()` bzw. Zielpfad bewusst setzen — und nur gegen **Sandbox-Modelle** in `tests/models/`.

## ⚠️ Pfade mit Leerzeichen (bestätigt 2026-06-16)
Archis Eclipse-CLI-Parser **zerlegt unquotierte Pfade am Leerzeichen** → Fehler wie
`Could not load model: C:\Users\Peter` und `Script Provider not found for file: C:\Users\Peter`.
Auslöser war hier der „Proton Drive"-Pfad. Zusätzlich quotet **PowerShell 5.1 `Start-Process
-ArgumentList @(array)` die Array-Elemente NICHT**. Lösung im Runner: EIN Argument-String mit
expliziten `"..."` um jeden Pfad. (Im `run-jarchi.ps1` bereits umgesetzt.) → [error-log.md](error-log.md).

Weiter: Archis Launcher liefert oft **ExitCode `null`** trotz Erfolg → im Runner als 0 behandelt.
Skriptfehler erscheinen teils nur in **STDERR** trotz Exit 0 → STDERR immer mitlesen.

**Encoding (bestätigt 2026-06-16):** jArchis CLI-Konsolenausgabe wird in der **System-Codepage
(Windows-1252)** geschrieben, NICHT UTF-8 — Umlaute (`console.log("Präfix")`) erscheinen sonst als
`Pr�fix`. Runner liest die Ausgabe daher als `Default` (ANSI) und gibt sie via
`[Console]::OutputEncoding = UTF8` wieder als UTF-8 aus. → [error-log.md](error-log.md).

## Headless-safe Skript-Skelett
```js
// Erkennen, ob ein Modell geladen wurde (CLI) – sonst sauberer Abbruch.
if (!model) {
    console.error("Kein Modell geladen. Mit --loadModel starten.");
} else {
    console.log("Modell: " + model.name + " | Elemente: " + $("element").size());
    // ... eigentliche Logik, ohne window.*-Dialoge ...
}
```

## Selbst erzeugte Modelle: globale `$()`-Selektoren funktionieren **nicht**
Verifiziert 2026-09-21, jArchi 1.12.0 / GraalVM. Läuft ein Skript **ohne** `--loadModel` und legt sein
Modell selbst an (`$.model.create(...)` — z. B. `tests/build-*.ajs`), gibt es kein *current model*.
Jeder globale Selektor fliegt:

```
FAIL $("element").size()   -> ArchiScriptException: Could not get the currently selected model.
FAIL $("#" + id).size()    -> ArchiScriptException: Could not get the currently selected model.
OK   m.find("element")     -> 2
OK   m.find("#" + id)      -> 1
OK   $(view).children()    -> 1
OK   $(el).rels()          -> 1
```

**Regel:** in selbst-erzeugenden Skripten ausschließlich **modell-skopiert** (`m.find(...)`) oder
**objekt-skopiert** (`$(obj).rels()`, `$(view).children()`) selektieren. Bare `$("element")` ist nur
korrekt, wenn das Skript **mit** `-Model` läuft.

Zusatz: `$(m).find("element")` liefert auch die **Diagramm-Objekte** mit (Doppelzählung bei Views),
`m.find("element")` nicht — siehe [api-cheatsheet.md](api-cheatsheet.md) und
[error-log.md](error-log.md).

## Import/Export-Provider der Archi-CLI (ohne jArchi) — verifiziert 2026-10-14, Archi 5.10.0
Quelle der Optionsnamen: `sources/archi/*commandline*/src/**/*Provider.java`. Beispiele und alle
Kommandos: [../tests/fixtures/exchange/README.md](../tests/fixtures/exchange/README.md).

| Option | Provider (Priorität) | Zweck |
|---|---|---|
| `--createEmptyModel [template]` | Core (8) | leeres Modell als aktuelles Modell |
| `--loadModel <file>` | Core (10) | Modell laden |
| `--csv.import <x-elements.csv>` | CSV (20) | CSV in das aktuelle Modell; Geschwisterdateien per Suffix |
| `--xmlexchange.import <file.xml>` | XML Exchange (20) | OEF-Datei → **neues** aktuelles Modell (vorher XSD-Validierung) |
| `--importModel <file>` `[--importModel.update]` `[--importModel.updateAll]` | Model Import (20) | Merge in das aktuelle Modell |
| `--script.runScript <ajs>` | jArchi (30) | Skript |
| `--csv.export <dir>` `[--csv.exportDelimiter ","\|";"\|"\t"]` `[--csv.exportEncoding "UTF-8"\|"UTF-8 BOM"\|"ANSI"]` `[--csv.exportFilenamePrefix p]` `[--csv.exportExcelCompatible]` `[--csv.exportStripNewLines]` | CSV (40) | CSV-Export |
| `--xmlexchange.export <file.xml>` `[--xmlexchange.exportFolders]` `[--xmlexchange.exportLang en]` | XML Exchange (40) | OEF-Export + XSD-Validierung |
| `--saveModel <file>` | Core (50) | aktuelles Modell speichern |
| `--abortOnException` | Core | nach der ersten Provider-Exception abbrechen (Exit -1) |

Eigenheiten:
1. **Reihenfolge = Priorität, nicht Kommandozeile** (`CentralScrutinizer.runProviders` sortiert). Import → Skript → Export →
   Save läuft also immer in dieser Reihenfolge, egal wie die Optionen notiert sind. Jeder Provider läuft höchstens einmal.
2. **Fehler brechen nicht ab:** Eine Provider-Exception wird nur als Stacktrace nach stderr geschrieben, die
   folgenden Provider laufen weiter. `--saveModel` speichert dann das unveränderte Modell, der Exit-Code bleibt `null`/0.
   Ein fehlender Eingabepfad wird sogar nur als `[CSV] <pfad> does not exist.` geloggt. Erfolg also an der stdout-Zeile
   (`CSV Imported!`, `XML Imported!`, `Model Imported!`, `Validated!`) prüfen, oder `--abortOnException` setzen.
3. Relative Pfade gelten relativ zum Arbeitsverzeichnis des gestarteten Prozesses (bei `Start-Process` = aktuelles
   PowerShell-Verzeichnis). In jedem Fall alle Pfade in `"..."` setzen.
4. `--importModel` gibt **keine** Statusmeldungen (added/synchronized) aus, nur `[Model Import] Model Imported!`.
5. `tools/run-jarchi.ps1` kennt nur `-Script`/`-Model`. Für reine Provider-Läufe Archi direkt per `Start-Process` mit EINEM
   Argument-String starten (Muster in Quirk 5 oben).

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
