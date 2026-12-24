# The native `.archimate` file format

**Short version:** an `.archimate` file is plain **EMF XMI-less XML**: `XMLResourceImpl`
serializing the `archimate.ecore` package (see metamodel.md). If the model holds images, the same
XML becomes `model.xml` inside a **ZIP** that also has an `images/` folder. There is no
hand-written serializer. The element and attribute names come from the ecore feature names plus a
few `ExtendedMetaData` renames, and EMF leaves out any value that equals its ecore default.

All paths below are relative to `sources/`.

## 1. Loader / saver chain

| Step | Code |
|---|---|
| Resource factory (registered for `*.archimate` and `*.xml`) | `archi/com.archimatetool.model/plugin.xml` → `model/util/ArchimateResourceFactory` |
| Resource class | `model/util/ArchimateResource extends XMLResourceImpl` (no overrides) |
| Load/save options | `ArchimateResourceFactory.createResource()`: `OPTION_EXTENDED_META_DATA = new ConverterExtendedMetadata()`, `OPTION_ENCODING = "UTF-8"`, `OPTION_DEFER_IDREF_RESOLUTION = true`, intrinsic ID map, `OPTION_USE_PACKAGE_NS_URI_AS_LOCATION=false`, DOCTYPE/external entities disabled |
| Legacy type/attribute renames on load | `model/util/ConverterExtendedMetadata` (table in §7) |
| File vs. zip detection | `editor/model/IArchiveManager.FACTORY.isArchiveFile(file)`: it is a zip **and** contains an entry `model.xml`. Zip URI: `archive:file:///<path>!/model.xml` (`createArchiveModelURI`; `#` escaped as `%23`) |
| Load (GUI) | `editor/model/impl/EditorModelManager.loadModel(File)` (shows dialogs) |
| Load (CLI / jArchi) | `EditorModelManager.load(File)`, used by `archi/com.archimatetool.commandline/.../providers/LoadModelFromFileProvider` |
| Post-load | `ModelCompatibility.fixCompatibility()` → `model.setDefaults()` (adds missing default folders) → attach `CommandStack` + `ArchiveManager` adapters → `archiveManager.loadImages()` |
| Save | `EditorModelManager.saveModel()`: `ModelChecker.checkAll()` (abort on error) → optional `.bak` → `model.setVersion("5.0.0")` → `ArchiveManager.saveModel()` |
| Zip/images handling | `editor/model/impl/ArchiveManager` |

(`editor/...` = `archi/com.archimatetool.editor/src/com/archimatetool/editor/...`,
`model/...` = `archi/com.archimatetool.model/src/com/archimatetool/model/...`)

## 2. XML shape

- Root element `archimate:model` (ExtendedMetaData name `model` on `ArchimateModel`).
- Namespaces: `xmlns:archimate="http://www.archimatetool.com/archimate"`,
  `xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance"`; if Canvas objects are present, also
  `xmlns:canvas="http://www.archimatetool.com/archimate/canvas"`.
- Polymorphic containment uses `xsi:type="archimate:<EClassName>"`, with these renames
  (`archimate.ecore` ExtendedMetaData):

| EClass | `xsi:type` |
|---|---|
| `DiagramModelArchimateObject` | `archimate:DiagramObject` |
| `DiagramModelArchimateConnection` | `archimate:Connection` |
| `DiagramModelGroup` | `archimate:Group` |
| `DiagramModelNote` | `archimate:Note` |
| `DiagramModelConnection` (plain line) | *no* `xsi:type` (it is the declared type of `sourceConnections`) |
| all others | the EClass name (`archimate:BusinessActor`, `archimate:ArchimateDiagramModel`, `archimate:DiagramModelReference`, `archimate:DiagramModelImage`, `archimate:SketchModel`, `archimate:SketchModelSticky`, `archimate:SketchModelActor`, `canvas:CanvasModel`, …) |

- **Element names** come from the containment features (ExtendedMetaData `name`): `folder`,
  `element` (inside a folder: concepts *and* diagrams), `child` (diagram children), `sourceConnection`,
  `bendpoint`, `bounds`, `property`, `feature`, `profile`, `entry` (in `metadata`).
  `documentation`, `purpose` and `content` are String attributes that are serialized as child elements (`kind=element`).
- **Attributes**: all scalar features plus the non-containment references, written as IDREFs
  (`source`, `target`, `archimateElement`, `archimateRelationship`, `model` (= `referencedModel`),
  `profiles`, `targetConnections`). Multi-valued refs are **space-separated ID lists**
  (`targetConnections="id1 id2"`).
- **Defaults are omitted**: `name=""`, `x=0`, `y=0`, `width=-1`, `height=-1`, `alpha=255`,
  `lineWidth=1`, `textAlignment=2`, `textPosition=0` (but **1 = middle on connections**, see metamodel.md), `type=0`, `accessType=0` (WRITE!), folder
  `type=user`, `junction type=""` (AND) and so on. A reader **must** apply the ecore defaults
  (metamodel.md §1).
- **Order**: EMF writes attributes first, then child elements, each in
  `eAllStructuralFeatures` order (supertypes first). Example: for a `DiagramObject` the attribute
  order is `id, name, font, fontColor, lineWidth, lineColor, textAlignment, fillColor, alpha,
  textPosition, archimateElement, type`. Children come in the order `bounds, feature*,
  sourceConnection*`. In the model the order is `folder*`, then `feature*`, `property*`, `purpose`,
  `metadata`, `profile*`. In a **view** (`ArchimateDiagramModel`) the order is `feature*`, `child*`,
  then `documentation`, `property*`: DiagramModelContainer comes before Documentable/Properties in
  its supertypes (oracle: `tests/fixtures/expected/properties-edits.archimate`, Main View).
  Archi does not care about order on read. We should copy it on write
  anyway so diffs against Archi stay small.
- Characters XML 1.0 does not allow (U+000B and other control characters) never reach the file: Archi filters them out
  of its text fields (`editor/ui/UIUtils.applyInvalidCharacterFilter`); Beam leaves them out when it writes.
- Encoding UTF-8, XML 1.0, 2-space indentation. Line ends are the **platform separator**
  (Archi on Windows wrote CRLF in our headless probe). Compare files semantically, not byte-for-byte.

## 3. Diagram details in the file
- `bounds` are **relative to the parent** diagram object (see diagram-model.md). A missing
  `width`/`height` means `-1`, i.e. "use the figure's default size". Since format 3.0 Archi writes
  explicit sizes (`FixDefaultSizesHandler` only patches files `< 3.0.0`), but `-1` stays legal and
  round-trips unchanged (verified).
- A connection is stored **inside its source object** as `<sourceConnection source=".." target="..">`.
  The target object lists it in `targetConnections`: an EList in **connect order** (`connect()`
  appends), which after edits is not document order (e.g. ARM after a reparent; see
  error-log 2026-10-14). Store it, don't derive it. Connections can attach to connections: a
  `sourceConnection` can sit inside another `sourceConnection`, and a connection can carry
  `targetConnections`.
- `<bendpoint startX startY endX endY/>`: offsets relative to the source and target anchors. Zero
  values are omitted (`<bendpoint startX="-180" endY="239"/>`). The math is in diagram-model.md.
- Styles are plain attributes: `fillColor="#ff0000"`, `lineColor`, `fontColor`, `alpha`,
  `lineWidth`, `textAlignment`, `textPosition`, `borderType` (Group/Note), `imagePath`,
  `imagePosition`. Extra style comes as `<feature name=".." value=".."/>` (`lineAlpha`, `gradient`,
  `lineStyle`, `iconColor`, `iconVisible`, `deriveElementLineColor`, `nameVisible`,
  `textRelativePosition`, `legend`…). A feature is only present when it differs from its default.
- `font` is an **SWT `FontData.toString()`** string, which depends on the platform, e.g.
  `1|Arial|11.0|1|WINDOWS|1|0|0|0|0|700|0|0|0|1|0|0|0|0|Arial`. For our purposes:
  version|name|height(pt)|style bits(1=bold,2=italic)|platform-specific… Unclear: how Archi treats a
  Windows font string on macOS/Linux. SWT parses the first 4 fields, so keep the string verbatim
  and parse only name/size/style.
- Connection `type` is a bitmask for *plain* (non-ArchiMate) connections: `LINE_DASHED=2`,
  `LINE_DOTTED=4`, `ARROW_FILL_TARGET=1`, `ARROW_FILL_SOURCE=8`, `ARROW_HOLLOW_TARGET=16`,
  `ARROW_HOLLOW_SOURCE=32`, `ARROW_LINE_TARGET=64`, `ARROW_LINE_SOURCE=128` (`IDiagramModelConnection`).

## 4. Images and the archive format (`ArchiveManager`)
- Images are kept in memory as `byte[]` entries named `images/<name>` (`ByteArrayStorage`). New
  names are `"images/" + EcoreUtil.generateUUID() + ext` (`createArchiveImagePathname`), e.g.
  `images/_hd8EkcbiEfGWiMKI9BiHAg.png`. Identical bytes are de-duplicated (`addByteContentEntry`).
- `imagePath` (on `DiagramModelImage`, `Iconic` objects, `Profile`) holds that entry name.
- **Save** (`saveModel`):
  - If the model file's folder contains `.git` → "folder format": write plain XML, write images to
    a sibling `images/` folder, and delete image files there that are no longer referenced
    (`useArchiveFormat`, `saveModelWithImagesFolder`). This exists for coArchi/git.
  - Otherwise, if any referenced image is loaded (`hasImages`) → **ZIP**: entry `model.xml` (the XML
    above) plus one entry per referenced `images/...` (`saveModelToArchiveFile`).
  - Otherwise → plain XML file.
- **Load**: zip → read every `images/*` entry. Plain XML → load `images/<file>` from the sibling
  folder, but only files the model references (`loadImagesFromModelFolder`).
- Verified with the headless runner: a model with one specialization image was saved as a zip
  (`PK\3\4`) holding `model.xml` and `images/_hd8EkcbiEfGWiMKI9BiHAg.png`.

### 4.1 ZIP layout, byte level (oracle: `tests/fixtures/expected/specializations.archimate`)
Written by `java.util.zip.ZipOutputStream` with default settings (Archi 5.10.0, headless, 2026-10-14):

| # | Entry | Method | Flags | Notes |
|---|---|---|---|---|
| 0 | `model.xml` | 8 (deflate) | `0x0808` | always first; same XML (CRLF on Windows) as a plain `.archimate` |
| 1.. | `images/<_uuid>.png` | 8 (deflate) | `0x0808` | one per **referenced** image path, **bytes verbatim** (identical to the source PNG files) |

- Flags `0x0808` = bit 3 (sizes/CRC in a trailing data descriptor) + bit 11 (UTF-8 names). Version made
  by / needed = 20, no extra fields, no archive comment, external attributes 0, no directory entries
  (there is no `images/` entry, just `images/…` names).
- **Image entry order is not deterministic:** `saveImagesToArchiveFile` iterates `getImagePaths()`, a
  `HashSet` over `eAllContents()`. Two runs of the same script wrote red-then-blue and blue-then-red. Readers
  must not depend on it; a writer may use any order (Beam: `model.xml` first, then sorted or first-reference order).
- Only images whose path is referenced by some `IDiagramModelImageProvider` (profiles, diagram objects,
  DiagramModelImage) **and** loaded are written. An image added with `createImage` but never referenced
  is dropped on save; a model with no referenced, loaded image is written as plain XML (from source:
  `ArchiveManager.hasImages`/`getImagePaths`; not separately oracle-tested).
- The image entry name is `images/` + `EcoreUtil.generateUUID()` + the source file's extension
  (`_K3UbUcgGEfGnvuKfr0DiNw.png`). Names change on every run; the file's own name is not kept.
- Loading such a zip in a fresh `$.model.load` restores profile images, custom images and the
  DiagramModelImage (verified in the same build script, then rendered).

### 4.2 Profiles (specializations) and image references in `model.xml`
Diff of `basic.archimate` → `specializations.archimate` (everything else unchanged):
```xml
<element xsi:type="archimate:BusinessActor" name="Customer" id="…" profiles="id-f2a7…">
<element xsi:type="archimate:ApplicationComponent" name="Shop App" id="…" profiles="id-5b4e…">
<element xsi:type="archimate:ServingRelationship" id="…" profiles="id-14f8…" source="…" target="…"/>
<!-- Order Service figure: custom image, imageSource CUSTOM, imagePosition BOTTOM_RIGHT -->
<child xsi:type="archimate:DiagramObject" id="…" targetConnections="…" imagePath="images/_K3rn….png" imagePosition="8" archimateElement="…">
  <bounds x="640" y="300" width="120" height="55"/>
  <feature name="imageSource" value="1"/>
  <sourceConnection …/>
</child>
<!-- DiagramModelImage (palette factory defaults, moved to 700,40) -->
<child xsi:type="archimate:DiagramModelImage" id="…" imagePath="images/_K3rn….png">
  <bounds x="700" y="40" width="200" height="150"/>
</child>
…
  <property key="fixture" value="basic"/>
  <purpose>…</purpose>
  <profile name="VIP" id="id-f2a7…" conceptType="BusinessActor"/>
  <profile name="Gateway" id="id-5b4e…" imagePath="images/_K3Ub….png" conceptType="ApplicationComponent"/>
  <profile name="Owner" id="id-14f8…" conceptType="ServingRelationship"/>
</archimate:model>
```
- `<profile>` elements are the **last children of the root**, after `folder*`, `property*`, `purpose`
  (and `metadata`), in creation order. Attribute order `name, id, imagePath, conceptType`;
  `conceptType` is the EClass name (PascalCase), `imagePath` only when the profile has an image.
- `profiles` on a concept is an IDREF list (space-separated; jArchi only ever sets one, the
  "primary" profile = first entry). On a **relationship** it comes **before** `source`/`target`
  (`ArchimateConcept.profiles` precedes `ArchimateRelationship.source/target` in feature order).
- On a `DiagramObject`, `imagePath` and `imagePosition` sit between `targetConnections`/style
  attributes and `archimateElement`; `imageSource` is a `<feature>` after `<bounds>`, before
  `sourceConnection`. Default values are omitted: a figure that uses its profile's image (Shop App,
  `imageSource` 0 = PROFILE) gets **no** attribute at all; `imagePosition` 2 (TOP_RIGHT) is omitted.
- A figure keeps its own `imagePath` independent of `imageSource`; with source PROFILE it is ignored
  for drawing but still saved (and still forces ZIP format).
- The DiagramModelImage from Archi's palette factory has no `name`, no `textAlignment`
  (provider default = CENTER = EMF default), no `borderColor` (null = no border), size 200×150.
- Without images (`tests/fixtures/expected/specializations-noimages.archimate`, VIP + Owner only)
  the file is plain XML, identical in shape apart from the missing `imagePath` attributes.
- **The image bytes are not in `model.xml`.** A model rebuilt from XML (Beam: a jArchi script's
  result) has `imagePath` references but no bytes;
  Save then finds no referenced image and writes plain XML, losing them (Beam bug 44). Any path that
  replaces a model with one read from XML must carry the image store over (`Editor::replace_with`).

## 5. Version attribute and compatibility handling
`model.version` is set to `ModelVersion.VERSION` (`"5.0.0"`) on every save. On load
(`editor/model/compatibility/ModelCompatibility`):
1. `checkErrors()`: these count as **catastrophic**: `PackageNotFoundException` (unknown
   namespace), `ClassNotFoundException` (unknown `xsi:type`), `UnresolvedReferenceException`
   (dangling IDREF), and SAX parse errors.
2. `getAcceptableExceptions()`: `FeatureNotFoundException` (unknown attribute/element). The GUI asks
   the user. The CLI `load()` silently continues, and the unknown data is **dropped**.
3. `isLaterModelVersion()`: the GUI warns when the file version is above 5.0.0. The CLI does not check.
4. `fixCompatibility()` runs every handler registered on the extension point
   (`editor/model/compatibility/handlers/`):

| Handler | Applies when | Does |
|---|---|---|
| `FixDefaultSizesHandler` | version < 3.0.0 | replaces `-1` sizes with the provider default size (or the children's extent); images are skipped |
| `Archimate2To3Handler` | version < 4.0.0 | `setDefaults`. Merges the "Connectors" folder into Other and "Derived Relations" into Relations, renames "Technology" to "Technology & Physical", moves Location to Other and Meaning/Value to Motivation |
| `OutlineOpacityHandler` | version == 4.0.1 or 4.4.0 | `lineAlpha := alpha` |
| `DefaultTextAlignmentHandler` | version < 4.4.0 | Group objects (and Grouping elements) with CENTER alignment become LEFT |
| `Archimate32Handler` | version < 5.0.0 | toggles `type ^= 1` on diagram objects of Grouping, BusinessObject, Contract, Representation, Product, DataObject, Meaning, Value, Deliverable, ApplicationComponent, Artifact, Device, Node (the default figure changed) |

5. `ModelChecker` only runs on **save**. It does **not** validate relationship rules. A file with an
   invalid relationship (e.g. Triggering BusinessObject→BusinessActor, in
   `tests/models/broken-test.archimate`) loads and saves without complaint. What it does reject:
   empty IDs, relationships without source/target, dangling diagram refs, a connection whose
   ends do not match its relationship's ends, concepts in the wrong top folder, non-concepts in
   folders, profile misuse, and diagram-reference count mismatches (`editor/model/ModelChecker.java`).
   It can be switched off with `-noModelCheck`.

### 5a. Ids that are there twice or missing (verified, 2026-12-24)

Checked with real Archi 5.10 (`tests/probe-duplicate-ids.ajs`, 15 damaged copies of the basic fixture).

- **Loading** uses EMF's intrinsic id map (`ArchimateResourceFactory`: `setIntrinsicIDToEObjectMap`, and
  `OPTION_DEFER_IDREF_RESOLUTION`, so references are resolved when the whole file is read). Each object with an id
  replaces the one before in that map: **a reference leads to the last object in the file that has the id**, over all
  kinds of objects and all views. Both objects stay in the model, with the same id. Archi says nothing.
- **A reference to an id nobody has** ends the opening: "Cannot open '…'. This model is incompatible. Unresolved
  reference 'id-…'". So a file in which an id was *overwritten* or lost usually does not open; one in which an object
  was *copied*, or a folder or view (nothing refers to them) has another's id, does.
- **A reference that leads to the wrong kind** (a relationship with the id of an element) also ends it: "Value '…' is not legal".
- **No `id` attribute:** the object keeps the new random id its constructor made (`UUIDFactory.createID`). Saving writes it.
- **`id=""`** stays empty. The GUI does not save such a model (`ModelChecker`: "No identifier set on '…'").
- **`ModelChecker` does not look for ids that are there twice**: the GUI and jArchi save such a file as it is.
- A view that is there twice as a whole ends up with the connections of the first copy tied to the figures of the second.

Beam (`crates/archimate-core/src/ids.rs`, story 159) repairs such files when it reads them: the last object keeps the id, as
Archi's references go there; but a reference stays in its view and goes to an object of a kind it can mean, and a connection
starts at the figure it is written in. What Beam writes then has every id once. References to an id nobody has stay
as they are (Beam lists such relationships under "Problems"), and Archi still refuses such a file (story 166).

## 6. Minimal valid document (verified)
This file loads in Archi 5.x via the headless runner (`--loadModel`). Archi adds the 6 missing
default folders on load:
```xml
<?xml version="1.0" encoding="UTF-8"?>
<archimate:model xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance"
    xmlns:archimate="http://www.archimatetool.com/archimate" name="Minimal" id="m-1" version="5.0.0">
  <folder name="Business" id="f-bus" type="business">
    <element xsi:type="archimate:BusinessActor" name="Customer" id="e-actor"/>
    <element xsi:type="archimate:BusinessRole" name="Insurant" id="e-role"/>
  </folder>
  <folder name="Relations" id="f-rel" type="relations">
    <element xsi:type="archimate:AssignmentRelationship" id="r-1" source="e-actor" target="e-role"/>
  </folder>
  <folder name="Views" id="f-views" type="diagrams">
    <element xsi:type="archimate:ArchimateDiagramModel" name="Default View" id="v-1">
      <child xsi:type="archimate:DiagramObject" id="d-actor" archimateElement="e-actor">
        <bounds x="24" y="24" width="120" height="55"/>
        <sourceConnection xsi:type="archimate:Connection" id="c-1" source="d-actor"
            target="d-role" archimateRelationship="r-1"/>
      </child>
      <child xsi:type="archimate:DiagramObject" id="d-role" targetConnections="c-1"
          archimateElement="e-role">
        <bounds x="240" y="24"/>   <!-- width/height -1 = default size -->
      </child>
    </element>
  </folder>
</archimate:model>
```
Other constructs, all taken from a file Archi itself wrote in our headless probe:
```xml
<element xsi:type="archimate:BusinessActor" name="Actor A" id="id-fed1…" profiles="id-8d62…">
  <documentation>Doc of A</documentation>
  <property key="k1" value="v1"/>
</element>
<element xsi:type="archimate:Junction" id="…" type="or"/>
<element xsi:type="archimate:AccessRelationship" name="reads" id="…" source="…" target="…" accessType="1"/>
<element xsi:type="archimate:InfluenceRelationship" id="…" source="…" target="…" strength="++"/>
<element xsi:type="archimate:AssociationRelationship" id="…" source="…" target="…" directed="true"/>
<element xsi:type="archimate:ArchimateDiagramModel" name="View 1" id="…" viewpoint="organization">
  <child xsi:type="archimate:Group" id="…" name="Group G" textAlignment="1">
    <bounds x="10" y="10" width="400" height="300"/>
    <child xsi:type="archimate:DiagramObject" id="…" font="1|Arial|11.0|1|WINDOWS|…" fontColor="#0000ff"
           lineColor="#00ff00" textAlignment="1" fillColor="#ff0000" alpha="200" textPosition="1"
           archimateElement="…">
      <bounds x="20" y="40" width="120" height="55"/>
      <feature name="lineAlpha" value="100"/>
      <feature name="gradient" value="0"/>
      <sourceConnection xsi:type="archimate:Connection" id="…" lineWidth="2" lineColor="#123456"
           textPosition="0" source="…" target="…" archimateRelationship="…">
        <bendpoint startX="10" startY="20" endX="-30" endY="-40"/>
      </sourceConnection>
    </child>
  </child>
  <child xsi:type="archimate:DiagramObject" id="…" archimateElement="…" type="1">…</child>
  <child xsi:type="archimate:Note" id="…" textAlignment="1">
    <bounds x="700" y="10" width="185" height="80"/>
    <sourceConnection id="…" source="…" target="…"/>          <!-- plain connection -->
    <content>A note</content>
  </child>
  <child xsi:type="archimate:DiagramModelReference" id="…" model="<diagram id>">…</child>
</element>
…
<property key="modelKey" value="modelVal"/>   <!-- model-level, after the folders -->
<purpose>Purpose text</purpose>
<profile name="Kunde" id="id-8d62…" imagePath="images/_hd8EkcbiEfGWiMKI9BiHAg.png" conceptType="BusinessActor"/>
```

## 7. Legacy names accepted on read (`ConverterExtendedMetadata`)
`UsedByRelationship→ServingRelationship`, `CommunicationPath→Path`, `Network→CommunicationNetwork`,
`InfrastructureInterface/Function/Service→TechnologyInterface/Function/Service`,
`RealisationRelationship`/`SpecialisationRelationship` (British spelling) → `-z-`,
`DiagramModel→ArchimateDiagramModel`, `AndJunction`/`OrJunction→Junction`,
`BusinessActivity→BusinessProcess`; attribute `relationship` on a `Connection` →
`archimateRelationship`. Unclear from source: a legacy native `OrJunction` seems to lose its OR
type, because only the class is mapped. The old namespace `http://www.bolton.ac.uk/archimate` is
also registered (`model/plugin.xml`).

## 8. Second format: Open Group Exchange Format
`archi/org.opengroup.archimate.xmlexchange` imports and exports the standard
**ArchiMate Model Exchange File Format** (namespace `http://www.opengroup.org/xsd/archimate/3.0/`,
schemas in `xsd/archimate3_{Model,View,Diagram}.xsd`). It is written with JDOM, not EMF
(`XMLModelExporter`, `XMLModelImporter`, type mapping in `XMLTypeMapper`, validation in
`XMLValidator`). Differences that matter for us:
- It uses **absolute** node bounds and absolute bendpoint coordinates
  (`writeAbsoluteBounds`, `DiagramModelUtils.getAbsoluteBendpointPositions`). Nodes are offset
  when coordinates are negative.
- Properties go through `propertyDefinitions`. Folders become `organizations/item`.
- IDs that start with a digit get the prefix `id-` (`XMLModelExporter.checkID`).
- The CLI wrapper is `org.opengroup.archimate.xmlexchange.commandline`.
- The full byte-level spec is in [open-exchange-format.md](open-exchange-format.md).
This is a good **second oracle**: it is standardised and the layout is absolute. It is lossy for
Archi-specific styling, though.

## 9. Recommendations for the Rust reader/writer
- Parse with a streaming XML reader (`quick-xml`). Resolve IDREFs in a second pass, as Archi does
  (`DEFER_IDREF_RESOLUTION`). Treat a dangling ref as a hard error, the way Archi does.
- Apply ecore defaults for missing attributes. Omit defaults on write.
- Keep IDs verbatim. Generate new ones as `id-` + 32 hex characters.
- After loading, add the missing default folders with the same names and order as `setDefaults`.
- Write `version="5.0.0"`. Zip only when images are referenced (zip crate; entry `model.xml` first,
  deflate, image bytes unchanged; see §4.1).
- Port the five compatibility handlers only if we need to load models older than 5.0.0.
  Otherwise reject them, or open them in Archi once and re-save.
