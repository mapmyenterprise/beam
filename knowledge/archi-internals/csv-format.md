# Archi CSV export and import

Reference: Archi `release_5.10.0`. All paths are relative to `sources/`.
Abbreviations: `CSV = archi/com.archimatetool.csv/src/com/archimatetool/csv`,
`CSVCLI = archi/com.archimatetool.csv.commandline/src/com/archimatetool/csv/commandline`,
`MODEL = archi/com.archimatetool.model/src/com/archimatetool/model`,
`CCSV = archi/com.archimatetool.csv/lib/commons-csv-1.14.0-sources.jar` (Apache commons-csv, the parser).
Related: [model-importer.md](model-importer.md) (the CSV import is a ModelImporter run),
[metamodel.md](metamodel.md) (EClass names, profiles), [relationship-rules.md](relationship-rules.md).
Test data written by real Archi: `archi/tests/com.archimatetool.csv.tests/testdata/test*-*.csv`.
Everything here is read from the source. The points in §"Verified with the oracle" at the end were confirmed by real
Archi 5.10 headless (fixtures in `tests/fixtures/exchange/`, commands in its README).

## 1. Files

An export always writes **three** files into one folder, even when one has no data rows
(`fWriteEmptyFile = true`, `CSV/export/CSVExporter.java:61`; `export()` at `:69-73`):

| File | Header (`CSV/CSVConstants.java:20-32`) |
|---|---|
| `<prefix>elements.csv` | `"ID","Type","Name","Documentation","Specialization"` |
| `<prefix>relations.csv` | `"ID","Type","Name","Documentation","Source","Target","Specialization"` |
| `<prefix>properties.csv` | `"ID","Key","Value"` |

- `prefix` is free text, default `""`. A `null` prefix is ignored (`CSVExporter.java:88-92`). The
  wizard trims it (`CSV/export/ExportAsCSVPage.java:189-190`); the CLI uses it verbatim
  (`CSVCLI/ExportCSVProvider.java:96-99`). There is no separator: prefix `"my-"` gives `my-elements.csv`.
- Names are built as `prefix + "elements" + ".csv"` (`CSVExporter.java:553-563`, constants
  `CSVConstants.java:34-37`).
- Write order: elements, relations, properties (`CSVExporter.java:70-72`).

## 2. Export options

| Option | Values | Default | Source |
|---|---|---|---|
| Delimiter | `,` `;` `\t` (UI names *comma*, *semicolon*, *tab*) | `,` (pref index 0) | `CSVConstants.java:41-42`, `CSV/PreferenceInitializer.java:110` |
| Encoding | `"UTF-8"`, `"UTF-8 BOM"`, `"ANSI"` | `"UTF-8"` | `CSVConstants.java:45`, `PreferenceInitializer.java:113` |
| Strip newlines | bool | false | `PreferenceInitializer.java:112` |
| Excel compatible | bool | false | `PreferenceInitializer.java:111` |
| File prefix | string | `""` | `CSVExporter.java:46` |

CLI (`CSVCLI/ExportCSVProvider.java:37-42, 78-111`): `--csv.export <folder>`,
`--csv.exportDelimiter` (the literal two-character string `\t` → tab, `;` → semicolon, *anything else* →
comma), `--csv.exportFilenamePrefix`, `--csv.exportEncoding` (passed through verbatim),
`--csv.exportExcelCompatible`, `--csv.exportStripNewLines` (presence flags).

### Encoding and BOM
`createOutputStreamWriter` (`CSVExporter.java:565-575`):
- `"ANSI"` → `new OutputStreamWriter(stream)`, i.e. the JVM default charset. Archi 5.10 runs on
  Java 21 (`Bundle-RequiredExecutionEnvironment: JavaSE-21`) and the product sets
  `-Dfile.encoding=UTF-8` (`archi/com.archimatetool.editor.product/archi.product:26`), so **"ANSI" in
  practice writes UTF-8 without BOM**, the same bytes as `"UTF-8"`.
- Anything starting with `"UTF-8"` → UTF-8.
- Anything else (CLI only) → `Charset.forName(value)`. Java's `UTF-16` encoder writes its own BOM.
- BOM: if the encoding string **contains** `"BOM"`, the character U+FEFF is written first in each of the
  three files (`writeBOM`, `CSVExporter.java:453-457`), so UTF-8 BOM = bytes `EF BB BF`.

## 3. Row format (byte level)

- **Line separator is CRLF** (`CSVConstants.java:39`). It is written *before* each data row, never after
  the last one: **files do not end with a newline** (`CSVExporter.java:120, 151, 181, 209`). An empty
  relations or properties file is just the header line without CRLF.
- **Every field is quoted** with `"`, including the header and empty values (`""`).
  Header fields are written raw between quotes (`createHeader`, `:293-307`).
- Data fields go through `normalise` and then `surroundWithQuotes`:

`normalise(s)` (`CSVExporter.java:464-481`), applied to name, documentation, specialization, property key and
value, model name and purpose. It is **not** applied to IDs and type names:
1. `null` → `""`.
2. If *strip newlines*: regex `(\r\n|\r|\n)` → one space.
3. Every TAB → one space (always, even without the option).
4. Every `"` → `""`.
Without *strip newlines*, CR/LF stay raw inside the quoted field (multi-line records; see test data
`test1-elements.csv`, where documentation spans lines).

`surroundWithQuotes(s)` (`CSVExporter.java:483-503`), only different when *Excel compatible* is on:
- if `s` starts with `" "` or `"0"` → `"=""` + s + `"""`, i.e. the field becomes `"=""0123"""` (an Excel formula
  that yields the text). This is checked **first**.
- else if `s` starts with `=`, `+`, `-` or `@` (CSV injection guard) → a leading space is added: `" =SUM()"`.
- else `"` + s + `"`.
This also applies to ID columns (an ID such as `0815` becomes `"=""0815"""`).

### elements.csv
Row 1 after the header is **always the model row** (`createModelRow`, `:312-334`):
`"<model id>","ArchimateModel","<normalised name>","<normalised purpose>",""`. The type literal is
`ARCHIMATE_MODEL_TYPE = "ArchimateModel"` (`CSVConstants.java:17`). The specialization column is the literal `""`
(not routed through `surroundWithQuotes`).

Then elements (`writeModelAndElements`, `:109-136`), folder by folder, in this fixed order:
Strategy, Business, Application, Technology, Motivation, Implementation & Migration, Other.
For each top-level folder:
1. Collect concepts (`getConcepts`, `:508-526`): the folder's own `elements` first, then each sub-folder
   recursively (depth-first). Only `IArchimateConcept`s; only `IArchimateElement`s are written (junctions
   included; they live in *Other*).
2. Sort (`sort`, `:532-551`) with `Collections.sort` (a **stable** merge sort):
   - same EClass → compare `name.toLowerCase().trim()` with `String.compareTo` (UTF-16 code unit order,
     default-locale lowercasing);
   - different EClass → compare `eClass.getName().toLowerCase()`.
   Ties keep the collected order. Sorting happens **per top-level folder**: all Business elements sort
   among themselves, sub-folders are flattened. The folder structure itself isn't exported.

Element row (`createElementRow`, `:339-367`): `ID, Type, Name, Documentation, Specialization`.
- Type = `eClass().getName()`, e.g. `BusinessActor`, `Junction`, `ApplicationComponent`.
- Specialization = name of the **primary** profile (first in `profiles`), or `""`.
- Junction AND/OR is **not** a column. It goes to properties.csv (see below).

### relations.csv
All concepts under the Relations folder, collected and sorted the same way (`writeRelationships`, `:160-187`).
Row (`createRelationshipRow`, `:372-420`): `ID, Type, Name, Documentation, Source, Target, Specialization`.
- Type = EClass name, e.g. `AssignmentRelationship`, `AccessRelationship`, `InfluenceRelationship`.
- Source/Target = the ID of the source/target concept (may be a relationship ID for relation-on-relation),
  written through `surroundWithQuotes` (so Excel mode can rewrite them too). A missing end gives the literal `""`.
- Access type, influence strength and association direction aren't columns. They go to properties.csv.

### properties.csv
`writeProperties` (`:192-230`):
1. Model properties first: one row `"<model id>","<key>","<value>"` per `model.properties` entry, in list order.
2. Then `model.eAllContents()` in containment order. For every `IArchimateConcept`: its user properties
   in list order, then its **special property** (`writeSpecialProperties`, `:232-267`).

Containment order of `eAllContents` (from `archimate.ecore`): the model's `folders` in file order. For each
`Folder`, its features are visited in EMF feature order: `features`, then **sub-folders (recursively)**, then
`properties`, then **`elements`**. So in properties.csv the concepts of sub-folders come **before** the
direct elements of the parent folder. The CSV isn't sorted here. The order is the model tree order and
differs from the elements.csv order.

Special properties (one row each, written right after the concept's own properties):

| Concept | Row | When |
|---|---|---|
| `InfluenceRelationship` | `"id","Influence_Strength","<strength>"` | only if strength is non-empty (`:234-240`) |
| `AccessRelationship` | `"id","Access_Type","<Write\|Read\|Access\|ReadWrite>"` | **always**, index = `accessType` 0..3 (`ACCESS_TYPES`, `CSVConstants.java:52-53`) |
| `AssociationRelationship` | `"id","Directed","true"` or `"false"` | **always** (`:249-253`) |
| `Junction` | `"id","Junction_Type","And"` or `"Or"` | **always**. `type == ""` → `And`, anything else → `Or` (`:256-266`) |

The junction constants are `AND_JUNCTION_TYPE = ""` (the default) and `OR_JUNCTION_TYPE = "or"`
(`MODEL/IJunction.java:27-28`). Any value other than `""` (even an unknown one) exports as `Or`.

Keys and values go through `normalise`. A property with `null` key/value gives `""`.

## 4. Import

Entry point `CSVImporter.doImport(File)` (`CSV/importer/CSVImporter.java:94-118`). The CSV import **always
imports into an existing, open model**. There's no "new model from CSV": the GUI handler needs an
active model (`CSV/importer/CSVImportHandler.java:30-36`). The CLI imports into `CommandLineState.getModel()`
and fails if no model was loaded or created first (`CSVCLI/ImportCSVProvider.java:50-53`).

### 4.1 Algorithm
1. `copyModel()` (`:120-139`): `newModel = EcoreUtil.copy(targetModel)` (same IDs everywhere), an archive
   manager is attached, the Diagrams folder of the **copy** is emptied (sub-folders and views), then
   `objectLookup` maps id → object for every `IArchimateModelObject` in the copy (folders, concepts, profiles;
   **not** the model itself, and no views because they were just cleared).
2. The chosen file can be any of the three. Its siblings are derived by name (`getMatchingFile`, `:550-570`):
   the file name without extension must **end with** `elements`, `relations` or `properties`
   (`:521-542`). The **last** occurrence of that word in the full path is replaced by the other word. The handler rejects
   any other file name with `CSVImportHandler_1` (*"File should contain element, relations, or properties
   information"*, `CSVImportHandler.java:48-51`).
3. Import in fixed order, each only if the file exists: elements → relations → properties (`:99-112`).
4. Run `ModelImporter` with `setUpdateAll(true)` (therefore `update = true`) from `newModel` into
   `targetModel` (`:115-117`). This creates **one undoable command**. Nothing is ever deleted. See
   [model-importer.md](model-importer.md).

### 4.2 Parsing (`getRecords`, `:488-515`)
- Reader: `BOMInputStream` (strips a UTF-8 BOM if present) → `InputStreamReader(…, "UTF-8")`. **Input is
  always decoded as UTF-8**, whatever encoding was used to export.
- Format: `CSVFormat.Builder.create()` = delimiter `,`, quote `"`, record separator CRLF,
  `ignoreEmptyLines = true`, duplicate headers allowed (`CCSV org/apache/commons/csv/CSVFormat.java:211-219`),
  plus `commentMarker '#'` and the trial delimiter. No trimming, no escape character, and surrounding spaces
  are significant for unquoted fields.
- **Delimiter detection by trial**: parse with `,`; if that throws a `CSVException` whose message contains
  `"Invalid character between encapsulated token and delimiter"`, retry with `;`, then with TAB. Any other
  exception aborts immediately. If all three fail, the last exception is thrown. This only works when fields
  are **quoted**: an unquoted `ID;Type;…` file parses "successfully" with `,` as one column per row and
  then fails the header check.
- Lexer rules (`CCSV org/apache/commons/csv/Lexer.java`): `""` inside quotes = one `"`. CR, LF and CRLF all end a record.
  Newlines inside quotes are kept raw. Whitespace between a closing quote and the delimiter is ignored. Other
  characters there are an error. Empty lines are skipped. A line **starting with `#`** (outside quotes) is a
  comment and is skipped; it doesn't count as a record.

### 4.3 elements file (`importElements`, `:149-182`)
- No records → `CSVImporter_1` *"No element records in file."*
- Record 1 must be the header: `isHeaderRecord` (`:594-607`) requires `recordNumber == 1` and, for each field
  **present in the record**, a case-insensitive match with `ID,Type,Name,Documentation,Specialization`.
  A shorter header (e.g. the pre-specialization 4-column header) passes. A longer one throws
  `ArrayIndexOutOfBoundsException`. Failure → `CSVImporter_13` *"Incorrect Header in Elements file"*.
- Each following record must have exactly the header's field count, else `CSVImporter_2`
  *"Incorrect record size - {0}"* with `{0}` = `CSVRecord.toString()` =
  `CSVRecord [comment='null', recordNumber=N, values=[…]]` (`CCSV CSVRecord.java:356-359`).
- `Type == "ArchimateModel"` (column 2, exact case) → **model record** (`parseModelRecord`, `:194-212`), allowed
  anywhere and any number of times: a non-empty ID is registered in `objectLookup` as an alias for the model (so
  properties.csv can address the model by that ID; **the model's own ID is never changed**). Name and purpose are set
  **verbatim** (not normalised), and an empty column sets them to `""`.
- Otherwise an element (`createElementFromRecord`, `:217-256`):
  - Empty ID → a new `UUIDFactory.createID` = `"id-" + 32 hex` (`MODEL/util/UUIDFactory.java:34-37`).
    A non-empty ID must match `^[a-zA-Z0-9._-]+$`, else `CSVImporter_12` *"Invalid character found in ID: "* + id
    (`:613-617`).
  - Type: `IArchimatePackage.getEClassifier(type)`, an **exact, case-sensitive EClass name**. It must be an
    `ArchimateElement` subtype (Junction included), else `CSVImporter_3` *"Type should be of ArchiMate element type"*.
  - Lookup by ID (`findObjectInModel`, `:622-639`): found and `eClass.isInstance(obj)` → **update** that element;
    found but another class → `CSVImporter_9` *"Found concept with same id but different class: "* + id (so **a type can't
    be changed** through CSV, and an ID that belongs to a folder or profile also errors); not found → **create**,
    add to `newModel.getDefaultFolderForObject` (the **top-level** folder for the type), register.
  - Name = `normalise` (CR, LF, CRLF and TAB → one space each, `:578-587`). Documentation is set **verbatim**.
  - Specialization (column 5 if present) non-empty → `setProfileForNewConcept` (`:685-699`): find a profile by
    name (**case-insensitive**) and concept type (`MODEL/util/ArchimateModelUtils.java:549-558`), else create
    a profile (`name`, `conceptType` = EClass name), then `concept.getProfiles().add(profile)`.
    This also runs for **existing** concepts, and it *appends*. If the concept already had a different
    profile, it now has two, and the old one stays primary. An empty column never removes a profile.
  - Duplicate rows with the same ID: the later row overwrites the earlier one, with no error.

### 4.4 relations file (`importRelations`, `:266-306`)
- Header check as above against the 7 relation columns → `CSVImporter_14` *"Incorrect Header in Relations file"*.
  An **empty** relations file throws `IndexOutOfBoundsException` (`records.get(0)` without a check).
- Record size check → `CSVImporter_2`.
- Per record (`createRelationFromRecord`, `:311-367`): ID rules as for elements. The type must be an
  `ArchimateRelationship` EClass name, else `CSVImporter_4` *"Type should be of ArchiMate relationship type: "* + id.
  - Found with source or target `null` → it was created earlier **in this same file** → `CSVImporter_0`
    *"Duplicate relation declared with Id: "* + id.
  - Not found, **or found but the source or target ID differs** → a **new** relationship object with that ID
    goes into the top-level Relations folder of the copy, is registered in `newRelations` and `objectLookup`, and
    later gets connected. The old object with the same ID **stays in the copy**. See the ModelImporter section in
    [model-importer.md](model-importer.md) §6 for what happens then (the target relationship is reused and
    re-ended, moved to the top-level Relations folder, and its attributes are overwritten from the new object,
    so access type etc. revert to defaults unless properties.csv sets them).
  - Found with unchanged ends → update in place.
  - Name `normalise`d, documentation verbatim, specialization (column 7) as for elements.
- Second pass over `newRelations` (a `HashMap`, so iteration order is unspecified but harmless). For each new relation:
  `findReferencedConcept` for source and target (`:644-658`): unknown ID (including empty) → `CSVImporter_10`
  *"Could not find concept: "* + id; found but not a concept (e.g. a folder) → `CSVImporter_11`
  *"Type should be of ArchiMate concept type: "* + id. Then
  `ArchimateModelUtils.isValidRelationship(src, tgt, rel)` must hold, else `CSVImporter_5` *"Invalid relationship: "* + id
  (only checked for new and re-ended relations). Then `relation.connect(source, target)`.
  Ends may be elements or relationships created by the same import.

### 4.5 properties file (`importProperties`, `:377-399`)
- Every record must have exactly 3 fields, else `CSVImporter_2`. This is checked **before** the header test,
  and here the `{0}` placeholder is **not bound**, so the message is literally *"Incorrect record size - {0}"*.
- The header is optional: record 1 is skipped if it matches `ID,Key,Value` case-insensitively.
- Per row (`createPropertyFromRecord`, `:408-474`):
  - Empty ID → `CSVImporter_6` *"ID not found"*. Invalid characters → `CSVImporter_12`.
  - Target = `findObjectInModel(id, IProperties)`: any object in `objectLookup` that has properties
    (concepts, **folders**, and the model via the model-row alias). Not found → `CSVImporter_7`
    *"Could not locate concept from Property id: "* + id. Found but not `IProperties` (e.g. a profile) → `CSVImporter_9`.
  - Key and value are `normalise`d (newlines and tabs → spaces).
  - Special keys (each one consumes the row and creates no property):
    - `Influence_Strength` on an influence relationship → `setStrength(value)`.
    - `Access_Type` on an access relationship → `setAccessType(ACCESS_TYPES.indexOf(value))`. Exact case. An
      unknown value gives **-1**, which is stored as is.
    - **Association quirk:** the test is `"Directed".endsWith(key)` (`:439`), not `equals`. On an association, **any
      key that is a suffix of "Directed"** (`Directed`, `ed`, `d`, and also the **empty key**) is taken as the
      direction flag: `directed = "true".equalsIgnoreCase(value)`.
    - `Junction_Type` on a junction → `"And"` (exact case) → `""` (AND), anything else (`"and"`, `"Or"`, `"x"`) → `"or"`.
  - Otherwise: if the object **already has** a property with this key (`getProperty`, `:672-680`, first match,
    case-sensitive), its **value is overwritten**. Otherwise a new property is queued for this object.
    The queue is checked only against existing properties, so duplicate keys in the CSV for a *new* key all
    get added, in file order. Duplicate keys for an *existing* key all overwrite the **first** existing
    property, leaving the second existing one untouched. Round trip: a concept with `k=a, k=b` exported and
    re-imported becomes `k=b, k=b`.
  - After all rows, queued properties are appended to their owners (`:394-398`). The map is a `HashMap`, so
    the order across owners is unspecified, but within one owner it follows file order.
- Properties can't be deleted through CSV. ModelImporter replaces the target's property list with the copy's,
  and the copy still holds all old properties. The one exception is a **re-ended relationship** (§4.4): its
  replacement object starts without properties, so the target relationship ends up with only the properties.csv
  rows for its ID.

### 4.6 Error reporting
Errors are thrown as `CSVParseException` / `ImportException` / `IOException`. The GUI shows `ex.getMessage()`
in an error dialog titled *"Import CSV"* (`CSVImportHandler.java:58-60`). The import is all-or-nothing:
the copy is discarded and nothing reaches the target. Unchecked exceptions (empty relations file, an
over-long header) are not caught by the handler. The CSV import runs **no** `ModelChecker` and shows **no**
status dialog.

## 5. What a byte-identical Rust exporter needs
1. Three files, prefix + fixed names, BOM U+FEFF only for "UTF-8 BOM", UTF-8 for everything else.
2. Header line, then `CRLF + row` per row. No trailing newline.
3. Every field quoted. `normalise` → `surroundWithQuotes` order as in §3. The model row's last field and empty
   source/target are the literal `""`.
4. elements: model row, then 7 top-level folders in fixed order, each flattened (own elements, then sub-folders)
   and stably sorted by (lowercased EClass name, lowercased trimmed name).
5. relations: the Relations folder flattened and sorted the same way.
6. properties: model properties, then a pre-order walk with **sub-folders before elements** and each concept's
   properties followed by its special row.
7. Lowercasing: Java `toLowerCase()` with the default locale. Use Unicode lowercase and compare as UTF-16 code
   units (not as Rust `str` byte order) to match `String.compareTo` for non-BMP text.

## 6. Beam's table export (beyond Archi)
Archi only exports the whole model as these three files. Beam builds them from a table view of the model
(`crates/archimate-core/src/tables.rs`); Archi's export is that view with Archi's columns, so the oracle above
still covers it byte for byte (`exchange_csv.rs`). What Beam adds:
- **More columns** after Archi's, so Archi's columns stay a prefix: elements `Folder` (path such as
  `Business/Actors`), `Views` (how many views show it); relations also `Source Name/Type`, `Target Name/Type`,
  `Access Type`, `Directed`, `Strength`; properties `Owner Type`, `Owner Name`. Archi's importer accepts a
  shorter header than its own but throws on a longer one (§4.2), so only Archi's columns re-import.
- **More tables**: `views`, `view_objects` (absolute bounds, `-1` sizes resolved to 120 x 55 as drawn, parent,
  element or referenced view), `view_connections`, `folders` (parent, path). properties.csv also gets the
  properties of views and folders, but only when those tables are exported, in the same eAllContents order.
- **Scope**: folder, element, relationship and view ids. A folder brings everything in it, a view the concepts it
  shows; optionally the relationships whose both ends are exported. The folders table keeps the folders above
  everything exported. A partial export has **no model row** (an Archi import would set the target model's
  name and purpose from it, §4.3).
- **Formats**: CSV in Archi's byte format (numbers unquoted by the Excel option), one ZIP, or an `.xlsx` workbook
  (`xlsx.rs`: inline strings, bold frozen header row, auto filter, numbers as numbers, cells cut at 32 767
  characters, XML-illegal control characters dropped). Encoding "Windows-1252" is real ANSI (`?` for missing
  characters, as Java's encoder); Archi 5.10's own "ANSI" writes UTF-8 (§2).

## Verified with the oracle (2026-10-14, Archi 5.10.0, CLI providers)
Fixtures: `tests/fixtures/exchange/{basic,properties-edits,notation}-csv/`, `basic-csv-variant/`, `csv-import-*.archimate`.
- Default export: UTF-8 **without BOM**, every field quoted, CRLF **between** records, **no trailing newline**.
  A multi-line documentation keeps a raw **LF** inside the quoted field (the in-memory value; Archi normalised the
  CRLF of the `.archimate` file on load). So one file mixes CRLF record ends with LF inside fields: keep the
  fixtures `-text` in git.
- `"UTF-8 BOM"` writes `EF BB BF` at the start of each file; `;` delimiter and the `basic-` prefix work. Re-import sniffs both,
  and any one of the three files finds its siblings by suffix swap.
- Row 2 of elements.csv is the model (`ArchimateModel`, name, **purpose** in the Documentation column).
- Special rows seen: `Junction_Type=And` (also for the default AND junction), `Access_Type=Write` (also for the default),
  `Directed=true|false` for every association, `Influence_Strength` **only when set** (an influence named `+` without strength has no row).
- Duplicate keys and the empty key are exported as separate rows in list order (`properties-edits-csv/properties.csv`).
- Import into an empty model (`--createEmptyModel`): concepts keep their CSV ids, elements land in top-level folders in CSV
  row order; the model **keeps its own new id** (the CSV model id only serves as a lookup key for properties); name,
  purpose and model properties are taken from the CSV.
- Import into an existing model: existing id → name and documentation overwritten (an empty Documentation cell would clear it);
  existing property key → value updated in place; new key → appended; new element → appended at the end of its
  top-level folder; new profile `<profile>` appended after `<purpose>`; a relation with the same id and same ends is updated in place.
- Errors are atomic: `Type should be of ArchiMate element type`, `Invalid relationship: <id>` (as `CSVParseException`, stack trace
  on stderr), and the target model is left byte-identical.
