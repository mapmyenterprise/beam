# Import/export oracle fixtures

Everything here was written by real **Archi 5.10.0** (Windows), headless, through Archi's own
command-line providers (`com.archimatetool.commandline.app`). Nothing is hand-edited except the
input CSVs in `csv-update/`, `csv-broken-type/` and `csv-broken-relation/`.
Format and merge findings: `knowledge/archi-internals/import-export.md`.

All commands were run from the repo root. `ARCHI` stands for:

```
"C:\Program Files\Archi\Archi.exe" -application com.archimatetool.commandline.app -consoleLog -nosplash
```

(Start it via PowerShell `Start-Process -ArgumentList "<one string>"` with every path in `"..."`,
see `knowledge/headless-cli.md`.) Providers run in **priority order** (load/create, import,
script, export, save), not in command-line order.

Inputs: `tests/fixtures/basic.archimate`, `tests/fixtures/expected/properties-edits.archimate`,
`tests/fixtures/notation.archimate`.

## 1. CSV export (default options: delimiter `,`, encoding `UTF-8` without BOM, no prefix)

| Output | Command |
|---|---|
| `basic-csv/` | `ARCHI --loadModel "tests\fixtures\basic.archimate" --csv.export "tests\fixtures\exchange\basic-csv"` |
| `properties-edits-csv/` | `ARCHI --loadModel "tests\fixtures\expected\properties-edits.archimate" --csv.export "tests\fixtures\exchange\properties-edits-csv"` |
| `notation-csv/` | `ARCHI --loadModel "tests\fixtures\notation.archimate" --csv.export "tests\fixtures\exchange\notation-csv"` |
| `basic-csv-variant/` | `ARCHI --loadModel "tests\fixtures\basic.archimate" --csv.export "tests\fixtures\exchange\basic-csv-variant" --csv.exportDelimiter ";" --csv.exportEncoding "UTF-8 BOM" --csv.exportFilenamePrefix "basic-" --csv.exportStripNewLines` |

Each folder holds `elements.csv`, `relations.csv`, `properties.csv` (with the prefix:
`basic-elements.csv` and so on). Other options: `--csv.exportEncoding ANSI` (platform default
charset) and `--csv.exportExcelCompatible`; neither is used here.

## 2. CSV import

| Output | Command |
|---|---|
| `csv-import-new.archimate` | `ARCHI --createEmptyModel --csv.import "tests\fixtures\exchange\basic-csv\elements.csv" --saveModel "tests\fixtures\exchange\csv-import-new.archimate"` |
| `csv-import-into-basic.archimate` | `ARCHI --loadModel "tests\fixtures\basic.archimate" --csv.import "tests\fixtures\exchange\csv-update\elements.csv" --saveModel "tests\fixtures\exchange\csv-import-into-basic.archimate"` |

`--csv.import` takes **one** of the three files; Archi finds the siblings by swapping the
`elements`/`relations`/`properties` suffix (prefix kept). `csv-update/` (hand-written, CRLF) does this:
- updates Customer (`id-50a1…`): name "Customer (updated)", documentation "Updated by CSV import."
- updates the relation "performs" (`id-04b1…`, same ends): name "performs (updated)"
- adds ApplicationComponent `id-csv-billing-app` "Billing App" with specialization "Internal App"
- adds ServingRelationship `id-csv-billing-serves` "bills": Billing App -> Place Order
- properties: Shop App `owner` Team A -> Team B (existing key updated in place), Customer
  `region=EU` (appended), Billing App `tier=gold`

Broken inputs (no fixture written; the model saved afterwards is byte-identical to the input):

| Input | Command | Archi's message (stderr, stack trace follows) |
|---|---|---|
| `csv-broken-type/elements.csv` (type `FooBarElement`) | `ARCHI --loadModel "tests\fixtures\basic.archimate" --csv.import "tests\fixtures\exchange\csv-broken-type\elements.csv" --saveModel "tests\models\csv-broken-out.archimate"` | `com.archimatetool.csv.CSVParseException: Type should be of ArchiMate element type` |
| `csv-broken-relation/relations.csv` (Composition Node -> ApplicationComponent) | same with `csv-broken-relation\relations.csv` | `com.archimatetool.csv.CSVParseException: Invalid relationship: id-csv-bad-rel` |

A missing CSV path only logs `[CSV] <path> does not exist.` to stderr.

## 3. Open Exchange Format export

| Output | Command |
|---|---|
| `basic.xml` | `ARCHI --loadModel "tests\fixtures\basic.archimate" --xmlexchange.export "tests\fixtures\exchange\basic.xml"` |
| `basic-folders.xml` | same plus `--xmlexchange.exportFolders` (writes `<organizations>`) |
| `properties-edits.xml`, `properties-edits-folders.xml` | same with `tests\fixtures\expected\properties-edits.archimate` |
| `notation.xml`, `notation-folders.xml` | same with `tests\fixtures\notation.archimate` |
| `merge-source.xml`, `merge-source-folders.xml` | same with `tests\fixtures\exchange\merge-source.archimate` (the only input with user sub-folders) |

Namespace `http://www.opengroup.org/xsd/archimate/3.0/`, schemaLocation
`http://www.opengroup.org/xsd/archimate/3.1/archimate3_Diagram.xsd`. The provider validates the
file against the XSD after writing ("Validated!"). The other option, `--xmlexchange.exportLang <code>`, adds
`xml:lang` and is not used here.

## 4. Open Exchange Format import

`ARCHI --xmlexchange.import "tests\fixtures\exchange\<name>.xml" --saveModel "tests\fixtures\exchange\<name>-oef-import.archimate"`
for `<name>` in `basic`, `basic-folders`, `properties-edits`, `properties-edits-folders`, `notation`,
`notation-folders`, `merge-source`, `merge-source-folders`. The importer validates against the XSD
first, then creates a **new** model (no `--loadModel` needed).

## 5. Model import (merge)

`merge-source.archimate` is built by `tests/build-fixture-merge-source.ajs`
(`tools/run-jarchi.ps1 -Script tests/build-fixture-merge-source.ajs`, no `-Model`). The header of that script lists the edits.
Re-running it gives new ids to the new objects, so regenerate everything in this section afterwards.

| Output | Command |
|---|---|
| `merge-into-basic.archimate` | `ARCHI --loadModel "tests\fixtures\basic.archimate" --importModel "tests\fixtures\exchange\merge-source.archimate" --saveModel "tests\fixtures\exchange\merge-into-basic.archimate"` |
| `merge-into-basic-update.archimate` | same plus `--importModel.update` |
| `merge-into-basic-updateall.archimate` | same plus `--importModel.updateAll` (implies update; also model name/purpose/doc/properties and top-level folders) |
| `merge-notation-into-basic.archimate` | `ARCHI --loadModel "tests\fixtures\basic.archimate" --importModel "tests\fixtures\notation.archimate" --saveModel "tests\fixtures\exchange\merge-notation-into-basic.archimate"` |
| `merge-images-into-basic.archimate` (ZIP) | `tools/run-jarchi.ps1 -Script tests/build-fixture-merge-images.ajs`: `expected/specializations.archimate` into `basic.archimate` with update, by Archi's `ModelImporter` |

**Non-deterministic:** with `update`/`updateAll`, the order of `sourceConnection` children and of
`targetConnections` in re-imported views changes from run to run (Archi uses a `Hashtable`). Compare
those per diagram object as **sets**.
