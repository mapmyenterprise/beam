# Archi EMF metamodel (`com.archimatetool.model`)

Source of truth: `archi/com.archimatetool.model/model/archimate.ecore` (475 lines, EMF Ecore),
generator config `archimate.genmodel`. Generated Java interfaces live in
`archi/com.archimatetool.model/src/com/archimatetool/model/I*.java`, implementations in
`.../model/impl/*.java` (hand-edited methods are marked `@generated NOT`).

- Package: `name="model" nsURI="http://www.archimatetool.com/archimate" nsPrefix="archimate"`
  (`archimate.ecore` line 3). `plugin.xml` additionally registers the legacy URI
  `http://www.bolton.ac.uk/archimate` for the same package (old files still load).
- Model version constant: `ModelVersion.VERSION = "5.0.0"` (`model/ModelVersion.java`). This is the
  **file-format** version, not the Archi product version (5.10.0).
- The Canvas plugin has its own package (`archi/com.archimatetool.canvas/model/canvas.ecore`,
  nsURI `http://www.archimatetool.com/archimate/canvas`) that extends `DiagramModel` etc.

## 1. Mix-in interfaces ("abstract interface" EClasses)

Archi composes almost everything from small interface EClasses. Attributes in **bold** have a
non-null default in the ecore (`defaultValueLiteral`), which matters because EMF does **not**
serialize a value equal to its default.
Oracle-confirmed (`tests/fixtures/expected/properties-edits.archimate`, 2026-10-14): `name=""` is
omitted (no `name` attribute), `documentation=""` writes no `<documentation>` child, a property
with value `""` is `<property key="Priority"/>`, one with key `""` is `<property value="x"/>`.
A reader must therefore treat a missing `key`/`value`/`name` as `""`.

| EClass | Features (type, default) | Notes |
|---|---|---|
| `Identifier` | `id: String` (`iD="true"`) | EMF intrinsic ID, used for all XML IDREFs |
| `Nameable` | **`name: String = ""`** | |
| `Documentable` | **`documentation: String = ""`** | serialized as child element |
| `TextContent` | **`content: String = ""`** | Notes/Stickies, child element |
| `Properties` | `properties: Property[*]` (containment, XML name `property`) | ordered, duplicates allowed |
| `Property` | **`key = ""`**, **`value = ""`** | user key/value |
| `Features` | `features: Feature[*]` (containment, XML name `feature`) | internal, sparse "extra attributes" |
| `Feature` | **`name = ""`**, **`value = ""`** | `FeaturesEList.putString(name,value,default)` *removes* the entry when value == default (`impl/FeaturesEList.java`) |
| `Profiles` | `profiles: Profile[*]` (non-containment ref) | serialized as IDREF list attribute |
| `FolderContainer` | `folders: Folder[*]` (containment, XML `folder`) | |
| `Adapter` | ops `getAdapter/setAdapter` | runtime only (CommandStack, ArchiveManager are attached this way) |
| `Cloneable` | op `getCopy()` | copies get a fresh ID (`impl/ArchimateConcept.getCopy`) |
| `LineObject` | **`lineWidth: int = 1`**, `lineColor: String` | |
| `FontAttribute` | `font: String`, `fontColor: String` | font = SWT `FontData.toString()` |
| `TextAlignment` | **`textAlignment: int = 2`** | LEFT=1, CENTER=2, RIGHT=4 (`ITextAlignment`) |
| `TextPosition` | `textPosition: int` (default 0) | TOP=0, CENTRE=1, BOTTOM=2 (`ITextPosition`). **Caveat:** `DiagramModelConnection` has its own `textPosition`, and its default is overridden to MIDDLE=1 (`impl/DiagramModelConnection.java` l.195; SOURCE=0, MIDDLE=1, TARGET=2). So a connection without the attribute means *middle*, and `textPosition="0"` is written out explicitly |
| `BorderObject` | `borderColor: String` | |
| `BorderType` | `borderType: int` | Group: TABBED=0, RECTANGLE=1; Note: DOGEAR=0, RECTANGLE=1, NONE=2 |
| `DiagramModelImageProvider` | `imagePath: String` | `images/<uuid>.<ext>` key into the archive |
| `Iconic` | **`imagePosition: int = 2`** | 0..8 = TL,TC,TR,ML,MC,MR,BL,BC,BR; 9 = FILL (`IIconic`) |
| `Lockable` | `locked: boolean` | only used by Canvas objects |

## 2. Model, folders, concepts

```
ArchimateModelObject  (Adapter, Nameable, Identifier, Features)       abstract iface
├── ArchimateModel    (+FolderContainer, Properties)  XML root <archimate:model>
├── Folder            (+FolderContainer, Documentable, Properties)
├── Profile           (+DiagramModelImageProvider, Cloneable)
├── ArchimateConcept  (+Cloneable, Documentable, Properties, Profiles) abstract class
│   ├── ArchimateElement               abstract
│   │   ├── Junction (type: String = "" | "or")
│   │   └── 60 concrete element classes (table below)
│   └── ArchimateRelationship (source, target: ArchimateConcept)  abstract
│       └── 11 concrete relationship classes
└── DiagramModelComponent ... (see diagram-model.md)
```

### ArchimateModel (`archimate.ecore` l.177; `impl/ArchimateModel.java`)
| Feature | Type | Persisted |
|---|---|---|
| `name`, `id` | String | attribute |
| `folders` | Folder[*] | `<folder>` children |
| `features`, `properties` | | `<feature>`, `<property>` |
| `purpose` | String = "" | `<purpose>` element |
| `file` | java.io.File | **transient** |
| `version` | String = "" | attribute; set to `ModelVersion.VERSION` on every save (`EditorModelManager.saveModel`) |
| `metadata` | Metadata (entries: Property[*], XML `entry`) | used only by the Open Group exchange export wizard |
| `profiles` | Profile[*] containment (XML `profile`) | the model owns all specializations |

`setDefaults()` → `addDefaultFolders()` creates any missing top-level folder in this order:
Strategy, Business, Application, Technology, Motivation, Implementation & Migration, Other,
Relations, Diagrams (`impl/ArchimateModel.java` l.292-320). It is called on **every load**
(`EditorModelManager.load/loadModel`) — so a file without folders gets them added (verified with
the headless runner: a hand-written file with 3 folders was re-saved with all 9, the 6 new ones
with fresh `id-…` IDs).

`getDefaultFolderForObject(obj)` (l.328) maps by marker interface:
`IStrategyElement→STRATEGY, IBusinessElement→BUSINESS, IApplicationElement→APPLICATION,
ITechnologyElement|IPhysicalElement→TECHNOLOGY, IMotivationElement→MOTIVATION,
IImplementationMigrationElement→IMPLEMENTATION_MIGRATION, IJunction|ILocation|IGrouping→OTHER,
IArchimateRelationship→RELATIONS, IDiagramModel→DIAGRAMS`.
`ModelChecker.checkObjectInCorrectFolder` refuses to save a concept that is not under (a
sub-folder of) its default top folder (`editor/model/ModelChecker.java`).

### Folder + FolderType
`Folder.elements: EObject[*]` (containment, XML `element`) — holds concepts **and** diagram models;
`Folder.type: FolderType`. `FolderType` enum (`model/FolderType.java`, labels in `messages.properties`):

| value | literal | default label |
|---|---|---|
| 0 | `user` (sub-folders; default ⇒ not serialized) | User |
| 1 | `strategy` | Strategy |
| 2 | `business` | Business |
| 3 | `application` | Application |
| 4 | `technology` | Technology & Physical |
| 5 | `relations` | Relations |
| 6 | `other` | Other |
| 7 | `diagrams` | Views |
| 8 | `motivation` | Motivation |
| 9 | `implementation_migration` | Implementation & Migration |

### Element classes (60 + Junction), by layer marker
Marker interfaces (`StrategyElement`, `BusinessElement`, …) and aspect interfaces
(`ActiveStructureElement`, `PassiveStructureElement`, `BehaviorElement`, `CompositeElement`,
`StrategyBehaviorElement`, `TechnologyObject`) are multiple-inherited (`archimate.ecore` l.141-176, 213-272).

| Layer (folder) | Classes |
|---|---|
| Strategy | Resource, Capability, ValueStream, CourseOfAction |
| Business | BusinessActor, BusinessRole, BusinessCollaboration, BusinessInterface, BusinessProcess, BusinessFunction, BusinessInteraction, BusinessEvent, BusinessService, BusinessObject, Contract (extends BusinessObject), Representation, Product |
| Application | ApplicationComponent, ApplicationCollaboration, ApplicationInterface, ApplicationFunction, ApplicationInteraction, ApplicationProcess, ApplicationEvent, ApplicationService, DataObject |
| Technology | Node, Device, SystemSoftware, TechnologyCollaboration, TechnologyInterface, Path, CommunicationNetwork, TechnologyFunction, TechnologyProcess, TechnologyInteraction, TechnologyEvent, TechnologyService, Artifact |
| Physical (Technology folder) | Equipment, Facility, DistributionNetwork, Material |
| Motivation | Stakeholder, Driver, Assessment, Goal, Outcome, Principle, Requirement, Constraint, Meaning, Value |
| Impl. & Migration | WorkPackage, Deliverable, ImplementationEvent, Plateau, Gap |
| Other | Location, Grouping, Junction |

Canonical ordered lists for palettes etc.: `ArchimateModelUtils.getStrategyClasses()` …
`getOtherClasses()`, `getConnectorClasses()` (Junction), `getRelationsClasses()`,
`getAllArchimateClasses()` (`model/util/ArchimateModelUtils.java` l.354-520).

### Relationship classes (`archimate.ecore` l.273-291)
| Class | Category iface | Extra attribute |
|---|---|---|
| CompositionRelationship | Structural | – |
| AggregationRelationship | Structural | – |
| AssignmentRelationship | Structural | – |
| RealizationRelationship | Structural | – |
| ServingRelationship | Dependency (`DependendencyRelationship`, sic) | – |
| AccessRelationship | Dependency | **`accessType: int = 0`** — WRITE=0 (default!), READ=1, UNSPECIFIED=2, READ_WRITE=3 (`IAccessRelationship`) |
| InfluenceRelationship | Dependency | **`strength: String = ""`** (free text, e.g. `+`, `++`) |
| AssociationRelationship | Dependency | `directed: boolean` |
| TriggeringRelationship | Dynamic | – |
| FlowRelationship | Dynamic | – |
| SpecializationRelationship | Other | – |

`source`/`target` are typed `ArchimateConcept`, i.e. a relationship may connect to another
**relationship** (ArchiMate 3.1 "relationship to relationship"); the rules use the pseudo concept
`Relationship` for that (see relationship-rules.md).

Hand-written behaviour (`impl/ArchimateRelationship.java` l.96-195): `setSource/setTarget` maintain
**reverse lists** `IArchimateConcept.getSourceRelationships()/getTargetRelationships()` on the
connected concepts. These lists are *not* in the ecore and not serialized; they are rebuilt as
references resolve. Likewise `ArchimateElement.diagramObjects` (set from
`DiagramModelArchimateObject.setArchimateElement`, `impl/DiagramModelArchimateObject.java` l.288)
backs `getReferencingDiagramObjects()`/`getReferencingDiagramComponents()`.

## 3. Profiles = Specializations
`Profile` (`archimate.ecore` l.81, `impl/Profile.java`): `id`, `name`, **`specialization: boolean = true`**
(lowerBound 1), `conceptType: String` (EClass name, e.g. `BusinessActor`; resolved by
`getConceptClass()` via `IArchimatePackage.eINSTANCE.getEClassifier`), `imagePath`.
Concepts reference profiles through `Profiles.profiles` (`getPrimaryProfile()` = first).
`ModelChecker.checkProfiles` enforces: at most **one** profile per concept, profile belongs to the same
model, and `profile.conceptType == concept.eClass()`. Lookup helpers:
`ArchimateModelUtils.getProfileByNameAndType`, `findProfileUsage`, `findProfilesUsage`.
Note the name is unique per *(name, conceptType)*, not globally.

**Editing** (backlog 14; oracle `tests/build-fixture-specializations-manager.ajs`):
- `ED/tools/ProfilesManagerDialog` edits copies; OK applies all as one "Change Specializations" step. A blank name, or one
  already used for the same type (ignoring case), is ignored silently. The type can change only while no concept uses
  the profile. Images only for elements other than Junction. New ones are "Specialization n", of the selected concept's
  type (else Business Actor), and are appended. Deleting takes the profile off its concepts first.
- `ED/propertysections/SpecializationSection` lists "(none)" and the profiles of the first selected concept's type, by
  name; `SetProfileCommand` replaces the concept's profile and skips concepts of another type or already set.
- **Beam:** `edit/specializations.rs` (`ChangeSpecializations`, `SetSpecialization`), `web/src/specializations.ts`.
  The core repeats the dialog's rules, so a script or a second client cannot break them.

## 4. IDs
- `UUIDFactory.createID()` → `"id-" + UUID.randomUUID()` without dashes, e.g.
  `id-6e81dff300c040568bbd26cda81c535f` (`model/util/UUIDFactory.java`).
- IDs are assigned in constructors of `ArchimateConcept`, `ArchimateModel`, `DiagramModel`,
  `DiagramModelComponent`, `Folder`, `Profile` (grep `UUIDFactory` in `impl/`), and re-generated in `getCopy()`.
- **Any string is accepted** on load (old models use `"3641"`, `"11f5304f"`; some real-world models use custom
  prefixes). The resource uses an intrinsic ID map (`ArchimateResourceFactory.createResource`:
  `setIntrinsicIDToEObjectMap`). Only the exchange-format exporter rewrites IDs that start with a
  digit (`XMLModelExporter.checkID`). `ModelChecker.checkHasIdentifier` rejects empty IDs on save.
- `ArchimateModelUtils.getObjectByID(model,id)` / `getObjectIDMap(model)` are linear scans / map builds.

## 5. Diagram part (summary; details in diagram-model.md)
`DiagramModel` (abstract; `connectionRouterType: int`, 0 = bendpoint/manual, 2 = manhattan) →
`ArchimateDiagramModel` (**`viewpoint: String = ""`**, ids from `model/viewpoints.xml`) and
`SketchModel` (**`background: int = 1`**). Diagram nodes: `DiagramModelArchimateObject`
(`archimateElement`, **`type: int = 0`** = alternate figure), `DiagramModelGroup`,
`DiagramModelNote`, `DiagramModelReference` (`referencedModel`, XML attr `model`),
`DiagramModelImage`, `SketchModelSticky`, `SketchModelActor`. Every `DiagramModelObject` has
`bounds: Bounds (x, y, width=-1, height=-1)`, `fillColor`, **`alpha = 255`**. Connections:
`DiagramModelConnection` (source/target `Connectable`, `bendpoints`, `textPosition`, `type` bitmask)
and `DiagramModelArchimateConnection` (`archimateRelationship`).

### Feature keys (stored as `<feature name=… value=…>`, absent ⇒ default)
| Owner | Key | Default |
|---|---|---|
| DiagramModelObject | `lineAlpha` | 255 |
| | `gradient` | -1 (none) |
| | `iconVisible` | 0 (if no image) |
| | `iconColor` | "" |
| | `deriveElementLineColor` | (see rendering.md) |
| | `lineStyle` | -1 (default); 0 solid,1 dashed,2 dotted,3 none |
| DiagramModelArchimateObject | `hideJunctionArrows`, `imageSource` (0 profile / 1 custom) | |
| DiagramModelConnection | `nameVisible`, `textRelativePosition` (default CENTER=2) | |
| DiagramModelNote | `legend` (+ `ILegendOptions` sub-keys) | |
(`IDiagramModelObject.java` l.29-54, `IDiagramModelArchimateObject.java` l.28-34,
`IDiagramModelConnection.java` l.69-89, `IDiagramModelNote.java` l.25-26.)

## 6. Proposal: Rust type layout (NOT from Archi — a suggestion)

> **Proposal.** Flat arenas keyed by the string ID, enums instead of an inheritance tree, reverse
> indexes maintained by the core (Archi keeps them as transient lists too).

```rust
pub type Id = Arc<str>;                  // keep original string IDs verbatim (round-trip!)

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, strum::EnumString, strum::IntoStaticStr)]
pub enum ElementType { BusinessActor, BusinessRole, /* … 60 … */ Junction }
impl ElementType { pub fn layer(self) -> Layer; pub fn default_folder(self) -> FolderType; }

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum RelType { Composition, Aggregation, Assignment, Realization, Serving,
                   Access, Influence, Association, Triggering, Flow, Specialization }

pub struct Common { pub id: Id, pub name: String, pub documentation: String,
                    pub properties: Vec<(String, String)>,   // ordered, dupes allowed
                    pub features: Vec<(String, String)>,     // preserve unknown keys
                    pub profile: Option<Id> }                // Archi allows max 1

pub enum ConceptKind {
    Element { ty: ElementType, junction_or: bool },
    Relationship { ty: RelType, source: Id, target: Id,
                   access_type: u8, strength: String, directed: bool },
}
pub struct Concept { pub c: Common, pub kind: ConceptKind }

pub struct Model {
    pub id: Id, pub name: String, pub purpose: String, pub version: String,
    pub properties: Vec<(String,String)>, pub features: Vec<(String,String)>,
    pub metadata: Vec<(String,String)>,
    pub profiles: IndexMap<Id, Profile>,
    pub folders: Vec<FolderId>,                    // top-level order is significant
    pub folder_arena: IndexMap<Id, Folder>,        // Folder { ty, children: Vec<Id>, ... }
    pub concepts: IndexMap<Id, Concept>,
    pub diagrams: IndexMap<Id, Diagram>,           // diagram nodes/conns in their own arenas
    // derived, never serialized:
    pub rels_by_source: HashMap<Id, SmallVec<[Id; 4]>>,
    pub rels_by_target: HashMap<Id, SmallVec<[Id; 4]>>,
    pub diagram_refs: HashMap<Id, SmallVec<[Id; 2]>>, // concept -> diagram components
    pub parent: HashMap<Id, Id>,                       // containment back-pointer
}
```
Guidelines:
- One global ID namespace (EMF intrinsic map is per resource): folders, concepts, diagrams,
  diagram objects, connections and profiles all share it.
- Preserve **document order** everywhere (folder children, properties, diagram children = z-order).
- Keep unknown `<feature>`s and unknown attributes where feasible so a load/save round-trip is
  lossless versus Archi.
- Store colours as `Option<String>` (`#rrggbb`), `None` = "use default", exactly like Archi.
- `ElementType` ↔ XML name is the EClass name (`BusinessActor`); jArchi uses kebab-case
  (`business-actor`) — keep both tables generated from one list.
