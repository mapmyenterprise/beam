# Open Group ArchiMate Exchange Format (Archi's export and import)

Reference: Archi `release_5.10.0`. All paths are relative to `sources/`.
Abbreviations: `XE = archi/org.opengroup.archimate.xmlexchange/src/org/opengroup/archimate/xmlexchange`,
`XECLI = archi/org.opengroup.archimate.xmlexchange.commandline/src/com/archimatetool/xmlexchange/commandline`,
`ED = archi/com.archimatetool.editor/src/com/archimatetool/editor`,
`MODEL = archi/com.archimatetool.model/src/com/archimatetool/model`,
`JDOM = archi/com.archimatetool.jdom/jdom-2.0.6.1-sources.jar` (the XML writer, `org/jdom2/...`).
Schemas: `archi/org.opengroup.archimate.xmlexchange/xsd/archimate3_{Model,View,Diagram}.xsd`, `dc.xsd`, `xml.xsd`.
Test data: `archi/tests/org.opengroup.archimate.xmlexchange.tests/testdata/Sample1.xml` (Archi-style output),
`bendpoint.test.xml` (written by another tool, with attachments).
Related: [file-format.md §8](file-format.md), [diagram-model.md](diagram-model.md) (bounds, bendpoint math),
[rendering.md](rendering.md) (default colours, fonts). Oracle-verified facts: last section.

## 1. Document skeleton and serialisation (export)

`XMLModelExporter.exportModel` (`XE/XMLModelExporter.java:96-122`) builds a JDOM tree and writes it with
`JDOMUtils.write2XMLFile` = `new XMLOutputter(Format.getPrettyFormat())` (`archi/com.archimatetool.jdom/src/com/archimatetool/jdom/JDOMUtils.java:53-65`).

JDOM pretty format, byte level (`JDOM org/jdom2/output/Format.java:205-210`, `support/AbstractXMLOutputProcessor.java`):
- Encoding UTF-8, **no BOM**. First line `<?xml version="1.0" encoding="UTF-8"?>` then the line separator (`:584-595`).
- **Line separator CRLF** (JDOM default `LineSeparator.DEFAULT` = `"\r\n"` unless the system property
  `org.jdom2.output.LineSeparator` is set). The file **ends with `</model>` + CRLF** (`:554-556`).
- Indent: **2 spaces** per level.
- An element without content (or whose text trims to empty) is written as `<name attr="v" />`, with a
  **space before `/>`** (`:816-826, 850-858`).
- An element with only text goes on one line: `<name xml:lang="en">Text</name>`.
- `TextMode.TRIM`: **leading and trailing XML whitespace (space, TAB, CR, LF) of every text node is removed**
  (`Format.trimBoth`). Inner whitespace is kept. So documentation `"  a\n"` is exported as `a`.
- Text escaping (`Format.escapeText`, `Format.java:455-530`): `<`→`&lt;`, `>`→`&gt;`, `&`→`&amp;`,
  **`\r`→`&#xD;`**, **`\n` → the line separator (CRLF)**. A Windows `"a\r\nb"` documentation is therefore written as
  `a&#xD;` CRLF `b`.
- Attribute escaping (`Format.escapeAttribute`, `:370-420`): `<`, `>`, `&`, `"`→`&quot;`, TAB→`&#x9;`,
  LF→`&#xA;`, CR→`&#xD;`.
- With UTF-8 only **supplementary characters** (surrogate pairs, e.g. emoji) are escaped, as `&#x1f600;`
  (lowercase hex, `EscapeStrategyUTF`, `Format.java:99-104`). Everything else is written raw.
- Attribute order = insertion order (listed per element below). Namespace declarations come first: the element's
  own namespace, then the other new ones **sorted by prefix** (`org/jdom2/util/NamespaceStack.java:237-243, 354-460`).

Root element (`createRootElement`, `XMLModelExporter.java:179-212`, constants `XE/IXMLExchangeGlobals.java:22-34`):
```
<model xmlns="http://www.opengroup.org/xsd/archimate/3.0/" [xmlns:dc="http://purl.org/dc/elements/1.1/"]
       xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance"
       xsi:schemaLocation="http://www.opengroup.org/xsd/archimate/3.0/ http://www.opengroup.org/xsd/archimate/3.1/archimate3_Diagram.xsd[ http://purl.org/dc/elements/1.1/ http://www.opengroup.org/xsd/archimate/3.1/dc.xsd]"
       identifier="id-…">
```
(all on one line). The namespace URI says **3.0** and the schema location says **3.1**. `xmlns:dc` and the dc part of
`schemaLocation` appear only if metadata has at least one non-empty value (`hasMetadata`, `:132-142`). The `archimate:`
prefixed namespace is deliberately *not* declared (`:184`).

## 2. Options

| Option | GUI default | CLI | Effect |
|---|---|---|---|
| Organisation (folders) | **on** (`XE/PreferenceInitializer.java:218`) | `--xmlexchange.exportFolders` flag, default **off** (`XECLI/ExportXMLProvider.java:39, 69`) | write `<organizations>` |
| Language code | last used, else `Locale.getDefault().getLanguage()`, else `en` (`XE/wizard/ExportToXMLPage.java:148-158`) | `--xmlexchange.exportLang <code>`, default **none** (`ExportXMLProvider.java:40, 72`) | `xml:lang` on texts |
| Metadata (Dublin Core) | wizard page (`XE/wizard/ExportToXMLPageMetadata.java:55-71`) | not available | `<metadata>` |
| Include XSD | off | – | copies the 3 XSDs next to the file |
| Validate after export | on | – | runs `XMLValidator` |

When the language code is `null` (CLI without `--xmlexchange.exportLang`), **no `xml:lang` attribute is written
anywhere** (`writeElementTextWithLanguageCode`, `:1149-1155`).

## 3. Model content, in document order (`writeModel`, `:217-251`)

1. `identifier` attribute = `checkID(model)`.
2. `<name>`: **always** written, even when empty (`<name xml:lang="en" />`).
3. `<documentation>` = model **purpose**, only if non-empty.
4. `<properties>` of the model (§6).
5. `<metadata>` (§7).
6. `<elements>` (omitted if empty).
7. `<relationships>` (omitted if empty).
8. `<organizations>` (if the option is on and not empty).
9. `<propertyDefinitions>` (omitted if there are no property keys).
10. `<views><diagrams>…` (omitted only if the model has **no diagram models at all**. A model with only sketch or
    canvas views gets an empty `<views><diagrams /></views>`).

`writeTextToElement(text, parent, name, mandatory)` (`:1133-1147`): `null` → `""`. The element is written if
`mandatory` or the text is non-empty (`hasSomeText` = `!isEmpty()`, so `" "` counts). It carries `xml:lang` when a
language is set.

### Identifiers (`checkID`, `:1174-1187`)
IDs are written **verbatim**, except: if the **first character is a digit** (`Character.isDigit`, Unicode digits too)
the prefix `"id-"` (`UUIDFactory.PREFIX`) is prepended. A `null` ID gets a fresh `id-<32 hex>`. This is applied
consistently to every `identifier`, `identifierRef`, `elementRef`, `relationshipRef`, `source`, `target` and `ref`,
so references stay consistent. Other invalid NCName characters are **not** fixed. The import keeps the
prefixed ID (no reverse mapping), so an ID like `1234` comes back as `id-1234`.

## 4. Elements and relationships

### Type mapping (`XE/XMLTypeMapper.java:26-158`)
Elements use the EClass name as the type (`BusinessActor`, `ApplicationComponent`, …, `Grouping`, `Location`), with one exception:
Junction → **`AndJunction`** or **`OrJunction`** (`type == "or"` → `OrJunction`, anything else → `AndJunction`, `:141-149`).
Relationships drop the `Relationship` suffix: `Assignment, Access, Association, Composition, Aggregation, Serving,
Triggering, Flow, Realization, Specialization, Influence` (`:104-114`).

### `<elements>` (`writeModelElements`, `:290-351`)
Folders in fixed order: Strategy, Business, Application, Technology, Motivation, Implementation & Migration, Other.
Inside each one: the folder's own elements in list order, then sub-folders recursively (`getElements`, `:356-368`).
**No sorting** (unlike CSV).
```
<element identifier="ID" xsi:type="BusinessActor">
  <name xml:lang="en">Name</name>                <!-- mandatory, may be <name xml:lang="en" /> -->
  <documentation xml:lang="en">…</documentation> <!-- optional -->
  <properties>…</properties>                     <!-- optional -->
</element>
```
Attribute order: `identifier`, `xsi:type`.

### `<relationships>` (`writeModelRelationship`, `:375-471`)
The Relations folder, same traversal. Attribute order: `identifier`, `source`, `target`, `xsi:type`, then the type-specific one:
- Influence: `modifier="<strength>"` only if the strength is non-empty.
- Access: **always** `accessType=`: `Write` (0 and any unknown value), `Read` (1), `Access` (2), `ReadWrite` (3)
  (`:434-453`; constants `MODEL/IAccessRelationship.java:27-30`). Writing it always matters because the XSD
  default (`Access`) differs from Archi's default (write).
- Association: `isDirected="true"` only when directed.
Children: `<name>` **optional** (omitted when empty, unlike elements and views), `<documentation>`, `<properties>`.
The relationship type check is `eClass() ==` (exact class).

## 5. Organizations (`writeOrganizations`, `:475-526`)
```
<organizations>
  <item>                                    <!-- one per non-empty top-level folder, model.getFolders() order -->
    <label xml:lang="en">Business</label>   <!-- folder name, optional (omitted if empty) -->
    <documentation …>…</documentation>      <!-- optional -->
    <item> …sub-folder, recursively… </item> <!-- sub-folders first -->
    <item identifierRef="ID" />             <!-- then the folder's elements in list order -->
  </item>
</organizations>
```
- A top-level folder is skipped if it has neither elements nor sub-folders. **Empty sub-folders are written.**
- Sketch and canvas views are skipped as item refs (`:513-516`). Every other `IIdentifier` in `folder.elements`
  (concepts, ArchiMate views) gets an item ref.
- Folder IDs and folder properties are **not** exported. Folder type is implied by the label only.

## 6. Properties and property definitions (`:530-627`)
- `getAllUniquePropertyKeysForModel` (`:556-577`) walks `model.eAllContents()` (the whole tree including diagrams; see
  [model-importer.md §2](model-importer.md) for the containment order) and assigns `propid-1`, `propid-2`, … to
  each **new key, in discovery order**. Keys are kept in a **`TreeMap` (sorted by key, Java `String` order)**, so
  `<propertyDefinitions>` is written **in key order while the ids follow discovery order**
  (`propid-3` may come first).
- If any concept has a primary profile, the key `"Specialization"` is (re)mapped to the fixed id
  **`specialization`**. A user property literally named `Specialization` then shares that definition.
- Keys used only on objects whose properties are never exported (folders, groups, notes, connections) still get a
  definition, which then goes unused.
- An empty key `""` gets a definition too (`name != null`), but `writeProperties` skips empty keys, so the
  definition is orphaned.
- Definition: `<propertyDefinition identifier="propid-N" type="string"><name>KEY</name></propertyDefinition>`.
  The `<name>` here has **no `xml:lang`** (`:545-547`).
- Per object (`writeProperties`, `:585-612`): `<properties>` holds one
  `<property propertyDefinitionRef="propid-N"><value xml:lang="en">VALUE</value></property>` per property
  with a non-empty key, in list order, then for concepts with a primary profile
  `<property propertyDefinitionRef="specialization"><value …>PROFILE NAME</value></property>`. `<properties>` is
  omitted when it would be empty.
- Objects whose properties are exported: the model, elements, relationships, views. **Not exported:** folder properties,
  diagram object/connection properties, group properties.

## 7. Metadata (`writeMetadata`, `:258-283`)
```
<metadata>
  <schema>Dublin Core</schema>
  <schemaversion>1.1</schemaversion>
  <dc:title>…</dc:title> …   <!-- order: title, creator, subject, description, publisher, contributor, date,
                                type, format, identifier, source, language, relation, coverage, rights; empty ones skipped -->
</metadata>
```
No `xml:lang` on these. The values come from the wizard only and are not stored in the model.

## 8. Views (`writeViews`, `:639-696`)
Only `IArchimateDiagramModel`s are written, in `model.getDiagramModels()` order = `viewsFolder.eAllContents()`
(`MODEL/impl/ArchimateModel.java:417-432`). Because `Folder.folders` precedes `Folder.elements` in the ecore, **views in
sub-folders come before the views directly in the Views folder** (oracle: `merge-source.xml` writes the "Merge Views"
sub-folder's view first). `<elements>`, `<relationships>` and `<organizations>` items do the opposite (own objects first,
then sub-folders; `getElements`, `writeFolder`). Sketch and canvas views are dropped.
```
<view identifier="ID" xsi:type="Diagram" [viewpoint="Layered"]>
  <name …>…</name>                  <!-- mandatory -->
  <documentation …>…</documentation>
  <properties>…</properties>
  <node …/> …                       <!-- top-level children in order -->
  <connection …/> …
</view>
```
Viewpoint: Archi ID → exchange name through `ViewPointsMapping` (`XMLTypeMapper.java:161-193`), e.g. `layered`→`Layered`,
`capability`→`Capability Map`, `resource`→`Resource Map`, `implementation_deployment`→`Implementation and Deployment`.
An unmapped viewpoint ID (any Archi viewpoint missing from the table) gives no attribute. `""` gives no attribute.

### 8.1 Negative-space offset (`XE/XMLExchangeUtils.java:47-74`)
Per view, `offset = (min(0, …), min(0, …))` over (a) the **top-level** children's `bounds.x/y` and (b) the absolute
bendpoint positions of every connection anywhere in those children's subtrees. Nested children aren't checked, so
a nested child can still end up negative. Every node `x/y` and bendpoint is written as `value - offset`
(the offset is ≤ 0, so negative layouts are shifted right/down).

### 8.2 Nodes (`writeNode`, `:712-851`)
Bounds are **absolute** (`DiagramModelUtils.getAbsoluteBounds` = the sum of ancestor x/y, `ED/model/DiagramModelUtils.java:384-397`).
`w`/`h` are the **raw stored values, so `-1` is written as `-1`** (no default-size resolution).

| Archi object | Element and attribute order | Children |
|---|---|---|
| ArchiMate object | `<node identifier elementRef xsi:type="Element" x y w h>` | `<style>`, then nested nodes |
| Group | `<node identifier x y w h xsi:type="Container">` (**bounds before type**) | `<label>` (opt.), `<documentation>` (opt.), `<style>`, nested nodes |
| Note | `<node identifier xsi:type="Label" x y w h>` | `<label>` = note content (opt.), `<style>` |
| Diagram reference | `<node identifier xsi:type="Label" x y w h>` | `<label>` = ref name (opt.), `<style>`, `<viewRef ref="VIEWID" />` only if the target is an ArchiMate view |

Images, sketch objects and anything else are **silently skipped**, together with their children (`writeNode` has no
else branch). Connections attached to a skipped object are still written and point at a missing node.

### 8.3 Style (`writeNodeStyle`, `:856-893`; helpers `:1015-1127`)
`<style>` is **always** written for nodes and connections:
- `<fillColor r g b a />` (nodes): RGB = `fillColor` attribute, else `ColorFactory.getDefaultFillColor(dmo)` (user pref →
  product default → UI provider default; see rendering.md §3.1). **Default colours are written explicitly.**
  `a = Math.round(alpha / 255f * 100)` (0..100, so 255 → 100).
- `<lineColor r g b [a] />`: `lineColor` attribute, else `ColorFactory.getDefaultLineColor` (pref → provider default:
  **(92,92,92)** for nodes, black for junctions and connections). It is **not** the derived (fill × 0.7) colour that
  Archi draws by default. Nodes get `a` from `lineAlpha`. Connections get no `a`.
- `<font name size [style]>` + `<color r g b />`: font = the `font` attribute parsed as SWT `FontData`, else
  `FontFactory.getDefaultUserViewFontData()` (Windows: `Segoe UI`, 9). `size` = `FontData.getHeight()` (int pt).
  `style` = `bold`, `italic` or `bold italic`, omitted when normal. `<color>` is **always** written, black `0 0 0` when
  `fontColor` is unset. So `<font>` is always present.
- Connections (`writeConnectionStyle`, `:991-1008`): `<style [lineWidth="N"]>` (only if `lineWidth != 1`),
  `<lineColor r g b />`, `<font …>`. Nodes **never** export `lineWidth`.
Child order inside `<style>`: fillColor, lineColor, font. RGB attribute order: `r g b a`.

### 8.4 Connections (`writeConnections`, `:900-986`)
Walk `view.eAllContents()`. Order = containment pre-order: for each object, **its source connections (each followed
by connections whose source is that connection)**, then its bounds, then its children. So the connections of a parent come before
those of its nested children.
- `DiagramModelArchimateConnection`: skipped if it is a **nested connection**, i.e. both ends are ArchiMate objects and one
  is the **direct** child of the other (`isNestedConnection`, `:920-927`). Otherwise
  `<connection identifier relationshipRef xsi:type="Relationship" source target>`.
- Other connections (plain lines, including note/group connections): `<connection identifier xsi:type="Line" source target>`.
- Children: `<style>`, then `<bendpoint x y />` per bendpoint. Bendpoints are written only if neither end is a
  connection (`:968-986`). Absolute position per `DiagramModelUtils.getAbsoluteBendpointPositions`
  (`ED/model/DiagramModelUtils.java:427-466`; see diagram-model.md for the formula; it uses **int `width/2`**, double
  weights and a truncating `(int)` cast), minus the view offset. No `sourceAttachment` or `targetAttachment` is written.
- Connection name, documentation, properties, text position and router type are **not** exported.

## 9. What the export loses
Folder IDs, folder properties, profile images and profiles other than the primary name, model `features`, view
`connectionRouterType`, sketch and canvas views, images, legends (exported as plain Label notes), figure types,
gradients, text alignment and position, label expressions, icon settings, border types, node line widths,
connection labels and properties, Archi `metadata` features, all diagram object properties, and the distinction
between "default colour" and "explicit colour".

## 10. Import (`XE/XMLModelImporter.java`)

Entry points: GUI `XMLExchangeImportHandler` (`XE/XMLExchangeImportHandler.java:41-78`) and CLI
`--xmlexchange.import <file>` (`XECLI/ImportXMLProvider.java:52-88`). Both first run **XSD validation**
(`XE/XMLValidator.java:40-67`) against the bundled `archimate3_Diagram.xsd` + `dc.xsd` (local copies; `xml.xsd` and the
included Model/View XSDs are resolved locally). SAX errors are fatal, except messages containing
*"The matching wildcard is strict, but no declaration can be found"* (unknown extension metadata).
Then `createArchiMateModel(file)` always builds a **new model**: GUI → `IEditorModelManager.openModel`, CLI → becomes
the current model with a fresh command stack. There is **no import into an existing model**. To merge, combine it with
the Model Importer ([model-importer.md](model-importer.md)).

Parsing uses `JDOMUtils.readXMLFile` (DTDs disallowed, external entities off; `JDOMUtils.java:108-137`). Children are
matched by **local name in the 3.0 namespace** (`ARCHIMATE3_NAMESPACE`), so a file in another namespace finds nothing
and fails with *"No Elements found"*.

### 10.1 Order (`createArchiMateModel`, `:96-137`)
1. `IArchimateFactory.createArchimateModel()` + `setDefaults()` (default top-level folders with their default names,
   e.g. `Business`, `Technology & Physical`, `Views`).
2. `<propertyDefinitions>`: `identifier → <name>` (raw text, first or locale match; the `type` is ignored).
3. Root: `identifier` → model ID (else the generated one stays). `<name>` (normalised) → name. `<documentation>` (raw) → purpose.
   Model properties.
4. `<elements>` (**required**, else `XMLModelImporter_0` *"No Elements found"*, `:228-230`).
5. `<relationships>` (optional).
6. `<views><diagrams>` (optional).
7. **All** `<organizations>` blocks, last (`:132-134`). Folders are created *after* everything else and objects are moved.

### 10.2 Text selection (`getChildElementText`, `:1107-1124`)
Among the children with that name, the first one whose `xml:lang` equals the **JVM default locale language** wins.
Otherwise the first child. `normalise = true` uses JDOM `getTextNormalize()` (trim + collapse internal whitespace runs to one
space); `false` uses the raw `getText()`.
- normalised: model/element/relationship/view `name`, property `value`, group `label`, folder `label` and folder
  `documentation` (in organizations).
- raw: all other `documentation`, note `label` (note text), property definition `name`.
So **multi-line property values are collapsed to one line on import**.

### 10.3 Concepts
- Element (`parseArchiMateElements`, `:227-270`): no `xsi:type` → skipped silently. Unknown type → `XMLModelImporter_1`
  *"Element for type: {0} not found."*. A **relationship type inside `<elements>` causes a `ClassCastException`**
  (the cast happens before any check). `identifier` → ID (if absent, the generated `id-…` stays). The element goes into
  `getDefaultFolderForObject` (Junction → Other). `AndJunction` → type `""`, `OrJunction` → `"or"` (`XMLTypeMapper.java:121-139`).
- Relationship (`:274-395`): unknown type → `IOException` `XMLModelImporter_2` *"Relation for type: {0} not found."*. It goes into
  the Relations folder. `accessType`: `Access`→2, `Read`→1, `ReadWrite`→3, **any other value (incl. `Write`) → 0**.
  If the attribute is absent, Archi's default 0 (**Write**) stays, although the **XSD default is `Access`**
  (`xsd/archimate3_Model.xsd:1122`; the JDOM parse doesn't apply schema defaults). Files from other tools that
  omit `accessType` therefore come in as *write* access. `modifier` → strength
  (verbatim). `isDirected`: `"true"` case-insensitive → directed.
  Ends are resolved in a second pass against all elements and relationships (relation-on-relation works):
  *"Source Concept not found for id: "* / *"Target Concept not found for id: "* (`XMLModelImporter_3/_4`).
  **No `isValidRelationship` check**: invalid ArchiMate relationships are imported as they are. Duplicate IDs aren't detected
  (the later one wins in the lookup).
- Properties (`addProperties`, `:183-223`): unknown `propertyDefinitionRef` → the property is **dropped silently**. The ref
  `specialization` (exact) on a concept → profile lookup by (name case-insensitive, EClass name), created if missing
  (fresh ID), and added if not already present. On the model or a view, the `specialization` ref is a normal property
  named after its definition.

### 10.4 Views (`parseViews`, `:569-629`)
Each `<view>` becomes an `ArchimateDiagramModel` (the view's `xsi:type` is **not** checked) in the Views folder. `viewpoint` → reverse lookup
of the name table; an unknown name → `""`. Name, documentation and properties are read as above.

Nodes (`addNodes`, `:633-736`):
- has `elementRef` → must resolve to an **element** (`XMLModelImporter_5` *"Element not found for id: "*) →
  `ArchimateDiagramModelFactory.createDiagramModelArchimateObject` (`ED/diagram/ArchimateDiagramModelFactory.java:49-70`:
  figure type from prefs, provider text position and alignment, user default colours, gradient pref). Without user
  preferences only **Grouping** differs from the EMF defaults: `GroupingUIProvider.getDefaultTextAlignment` = LEFT, so every
  imported Grouping node gets `textAlignment="1"` (oracle: `notation-oef-import.archimate`). Group and Note nodes get
  `textAlignment="1"` the same way (`GroupUIProvider`, `NoteUIProvider`); `textPosition` stays at the default (top).
- else `xsi:type="Container"` **or any child `<node>`** → Group (factory defaults; name defaults to `"Group"` when
  there is no `<label>`; label normalised; documentation raw).
- else `Label` with `<viewRef>` → `DiagramModelReference` (created bare; label ignored). The reference is resolved after all views;
  an unknown ref → `XMLModelParserException` *"View not found for reference: "* (`XMLModelImporter_15`).
- else → Note (`<label>` raw → content).
- `identifier` is set **verbatim, even if missing (null ID)**. Bounds (`getNodeBounds`, `:741-758`): all four of `x y w h`
  are required (`XMLModelImporter_6` *"Co-ordinate value not found"*), parsed with `Integer.valueOf` (a decimal like `10.5`
  throws `NumberFormatException`). They are converted to parent-relative coordinates by subtracting every ancestor's x/y
  (`DiagramModelUtils.getRelativeBounds`, `:406-420`). There is no shift back from the export offset (§8.1), so imported
  diagrams start at ≥ 0.
- Style (`addNodeStyle`, `:763-782`), only if `<style>` is present: `fillColor`/`lineColor` → `#rrggbb` (lowercase hex,
  `ColorFactory.convertRGBToString`); a missing element → `null` (default). Fill and line alpha: `a` → `Math.round(a*255f/100)`,
  missing → 255. A colour element missing r, g or b → *"RGB value not found"*. Every colour present in the file (and Archi's own
  export writes all of them) becomes an **explicit** attribute. Re-importing an Archi export therefore pins default colours.
- Font (`addFont`, `:1031-1065`): starts from the default view FontData; `name`, `size` (`Double.valueOf(..).intValue()`) and
  `style` (contains `bold` / `italic`) are applied, and `font` = `FontData.toString()` (platform string such as
  `1|Segoe UI|9.0|0|WINDOWS|1|…`); `<color>` → `fontColor` `#rrggbb`. Any `<font>` element makes the font explicit.

Connections (`addConnections`, `:786-884`), two passes per view:
- `relationshipRef` must resolve to a relationship (`XMLModelImporter_7` *"Relationship not found for id: "*) → an ArchiMate
  connection (factory defaults); else a plain `DiagramModelConnection`.
- Source and target resolve against the nodes and connections of **all views read so far** (the lookup is global):
  *"Source concept not found for id: "* / *"Target concept not found for id: "* (`_9`, `_10`). ArchiMate connections need ArchiMate
  components at both ends (`_11`, `_12`; another ArchiMate *connection* counts). Plain connections between two ArchiMate
  components, or to and from connections, are **silently dropped**.
- `connection.connect(src, tgt)` on an ArchiMate connection calls `reconnect()`, which **sets the relationship's source and target
  to the nodes' concepts** (`MODEL/impl/DiagramModelArchimateConnection.java:90-101`). A connection whose nodes don't match
  the relationship ends silently rewires the relationship.
- Bendpoints (`addBendpoints`, `:959-999`; skipped for connection ends): each `<bendpoint x y>` (absolute) →
  `createBendPointFromAbsolutePosition` (`ED/model/DiagramModelUtils.java:476-498`: `start = p - (srcAbs.x + srcAbs.w/2, …)`,
  `end = p - (tgtAbs.x + tgtAbs.w/2, …)`, int arithmetic). `sourceAttachment`/`targetAttachment` become **extra bendpoints**:
  with no bendpoints and both attachments → one bendpoint at the integer midpoint `src + (tgt-src)/2` (Java truncating
  division). Otherwise source attachment → the midpoint between it and the first bendpoint, prepended. Target attachment →
  the midpoint between it and the last bendpoint, appended. A missing x or y → *"Bendpoint co-ordinate value not found"*.
- Style (`addConnectionStyle`, `:1004-1027`): `lineWidth` clamped (`<0`→1, `>3`→3, **0 is kept**), lineColor (no alpha), font.
- **Implicit nested connections** (`addNestedConnections`, `:891-925`), run after each view (over all views, idempotent):
  for every ArchiMate node and each **direct** ArchiMate child, every relationship parent→child and child→parent (in the
  element's `sourceRelationships` order) that has no connection yet gets a **new** connection (fresh `id-…`, factory defaults).
  This restores the connections that the export hid (§8.4), but also adds connections that never existed in the source model.
  The order of `getSourceRelationships()` is dynamic: `ArchimateRelationship.setSource` removes the relationship from the old
  source's list and appends it to the new one, **even when the source is unchanged** (`MODEL/impl/ArchimateRelationship.java:99-112`).
  Every `connect` of an ArchiMate connection (explicit or implicit) calls `reconnect` → `setSource`, so a relationship moves to
  the end of its source's list each time one of its connections is created. That list order decides the order of the implicit
  connections when a parent and child are related more than once.

### 10.5 Organizations (`parseItem`, `:399-565`)
For each `<item>` (depth-first, document order):
- **Object item**: has a non-empty `identifierRef`, **no child items**, and the ref resolves to a concept or view. Its target folder is
  `getSubFolder(parentItem, getDefaultFolderForObject(object))` and the object is moved there (`folder.getElements().add`,
  appended; already in that list → no-op). An object can never leave its type's top-level folder: an Application
  Component listed under a *Business* item lands in the Application folder.
- Anything else is a **folder item**: `getSubFolder(item, topLevelFolderInHierarchy(item))`.
- `getSubFolder` walks the item ancestry from the top (the first `<item>` below `<organizations>`) down:
  - A top-level item whose normalised `<label>` **exactly equals a top-level folder name in the new model** (the default names,
    case-sensitive) is mapped to that folder, and that folder's documentation is set (`""` if absent; `""` is the EMF default
    and is not saved). Folder documentation in organizations is read **normalised** (`getSubFolder` passes `true`), unlike
    element documentation.
  - Every other level → `createSubFolder(folder, label, documentation)`: reuses an existing child folder with the **same name**
    (so same-named sibling folders are **merged**), else creates one (fresh ID, the name and documentation `""` if absent).
  - If no ancestor maps to a top-level folder (e.g. a tool that labels it "Business Layer"), a folder item creates nothing.
    For object items, the hierarchy is applied **under the object's default top-level folder**, so the top item's label becomes a
    sub-folder (e.g. `Business/Business Layer/…`).
- An unresolvable `identifierRef` (dangling, or a skipped sketch view) without child items is treated as a folder with an empty label.
  Below a mapped top-level item this creates an **empty-named sub-folder**.
- Objects not mentioned in any organization stay in their default top-level folder in document order.

### 10.6 What the import changes compared to the source model
New random IDs for folders, profiles and implicit nested connections. Digit-leading IDs carry the `id-` prefix. Default colours and fonts
become explicit. Text is trimmed (export) and names/property values are whitespace-normalised. Missing views (sketch/canvas)
leave connections dangling (an import error). Images vanish. Folder properties are gone. Profiles are matched by name.

### 10.7 Error surface
`XMLModelParserException` (message *"Error occurred in XML Model Parsing."* by default) and `IOException` with the messages
above (`XE/messages.properties`). The GUI shows *"Error Importing"* + `" "` + message (`XMLExchangeImportHandler.java:71-77`).
Runtime exceptions (`ClassCastException`, `NumberFormatException`) are not caught by the GUI handler.

## 11. Notes for a Rust implementation
- Writer: build the tree in this exact order. Emit CRLF, 2-space indent, `" />"`, TRIM text, escape `\r`→`&#xD;` and
  supplementary characters → `&#x…;`. Never emit `xml:lang` when no language is set (CLI default).
- Property definitions: collect keys in model containment pre-order (`eAllContents`, including diagrams), number them, then
  emit **sorted by key** using UTF-16 code-unit order.
- Defaults that appear in the output (fill per type, line (92,92,92) or black, font Segoe UI 9, font colour black) must
  come from the same tables as rendering.md, **not** from the derived line colour.
- Reader: XSD-validate (or at least check the structure), then apply the rules of §10 in the order of §10.1. Remember the global
  node lookup across views, the reconnect side effect and the implicit nested connections.

## Verified with the oracle (2026-10-14, Archi 5.10.0, CLI providers)
Fixtures: `tests/fixtures/exchange/*.xml` and `*-oef-import.archimate` (commands in that folder's README).
- Namespace `http://www.opengroup.org/xsd/archimate/3.0/`, schemaLocation `…/3.1/archimate3_Diagram.xsd`, UTF-8 without BOM,
  CRLF everywhere (including inside multi-line text), 2-space indent, `" />"`. The CLI validates against the XSD after export
  and before import.
- `propid-N` follows first-encounter order (elements, then relations, views, model properties last: in basic `fixture` is
  `propid-3`), and `<propertyDefinitions>` are sorted by name, case-sensitive (`owner` and `Owner` are distinct definitions).
- **Empty key:** a definition with `<name />` is written, but the property itself is dropped. This is the only concept-level loss in
  `properties-edits` (`<property value="x"/>` is gone after re-import). Duplicate keys and empty values survive.
- A specialization is exported as the property `Specialization` (definition id `specialization`) and comes back as a profile with a
  **new** profile id.
- Element order = folder order. Junction → `AndJunction`, Note → `Label`, Group → `Container`, nested nodes and bendpoints use
  absolute coordinates.
- Re-import (concepts): every concept, relationship, view, diagram object and connection keeps its id; top-level and user
  folders get **new ids**. Without `--xmlexchange.exportFolders`, user sub-folders are lost and their contents land in the
  top-level folder. With it, sub-folders come back (empty top-level folders are not listed in `<organizations>`).
- Re-import (views): every node and connection gets **explicit** `font="1|Segoe UI|9.0|0|WINDOWS|…"`, `fontColor`,
  `lineColor`, `fillColor` (defaults materialised). The alternate figure (`type="1"`) is lost. Nested connections are not exported and come back
  as implicit ones with a **random** id. Bendpoints are re-derived from one absolute point: exported point = start-derived point
  weighted with end-derived point, `w = (i+1)/(n+1)`; on import `start = p - srcCentre`, `end = p - tgtCentre`. Example: basic
  `startX=200 endX=-40 endY=30` → `startX=306 startY=-5 endX=-254 endY=38`. This is deterministic but not identical.

## Status in Beam (2026-10-14)
`crates/archimate-core/src/oef.rs`: `export_oef(&Model, &OefExportOptions { folders, lang }) -> String` and
`import_oef(&str, &mut IdGen) -> Result<Model, OefError>`. Tests: `crates/archimate-core/tests/exchange_oef.rs`.
- Export is **byte-identical** to all 8 Archi exports (`basic`, `properties-edits`, `notation`, `merge-source`, each with and
  without `-folders`). Defaults are those of Archi on Windows without user preferences (Segoe UI 9, rendering.md §3.1 fills,
  line (92,92,92)/black).
- Import matches all 8 `*-oef-import.archimate` (XML tree compared with attribute order ignored; folder, profile and implicit
  nested-connection ids are random in Archi and are compared by order of first appearance). Nothing in the import was
  nondeterministic for these inputs.
- Deliberate differences: no XSD validation. A root that is not `{…/3.0/}model` is rejected with the Xerces text Archi's
  validator reports (`cvc-elt.1.a: Cannot find the declaration of element 'archimate:model'.`); other schema violations are
  not detected. `xml:lang` selection on import prefers `en` (Archi uses the JVM locale). A relationship type inside
  `<elements>` (Archi: `ClassCastException`) is reported as an error with a matching message. `Character.isDigit` in
  `checkID` is approximated by ASCII digits.
