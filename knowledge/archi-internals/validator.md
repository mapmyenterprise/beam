# Validator: Archi's "Validate Model" (com.archimatetool.hammer)

Paths: `HV/` = `archi/com.archimatetool.hammer/src/com/archimatetool/hammer/validation`,
`MU/` = `archi/com.archimatetool.model/src/com/archimatetool/model/util`.
Oracle: `tests/probe-validator.ajs` runs the real `Validator` headless; expected outputs
`tests/fixtures/expected/validator-basic.txt` and `validator-fixture.txt` (model `tests/fixtures/validator.archimate`,
built by `tests/build-fixture-validator.ajs`, one named case per rule). All facts below marked *verified* are in
those files (Archi 5.10.0, 2026-10-14). Beam's port: `crates/archimate-core/src/validator.rs`.

## 1. Entry point and order

`HV/Validator.validate()`:

1. Collects objects with `model.eAllContents()` (depth-first, pre-order). `instanceof IArchimateRelationship` is
   tested first, then `IArchimateElement` (includes Junction), then `IArchimateDiagramModel` (ArchiMate views only;
   Sketch and Canvas views are never looked at). The order is the EMF containment order, which is the file's
   document order: top-level folders in file order; inside a folder its `folder` children (with everything in
   them) come **before** its own `element` children (`Folder` inherits `folders` from `FolderContainer` before
   its own `elements` feature). Default folder order: Strategy, Business, Application, Technology & Physical,
   Motivation, Implementation & Migration, Other, Relations, Views. *Verified:* issues in
   `validator-fixture.txt` follow this order (Business elements before Application elements, etc.).
2. Runs the checkers in this fixed order, each only if its preference is on:

   | # | Checker (`HV/checkers/`) | Preference key (default) | Input |
   |---|---|---|---|
   | 1 | `InvalidRelationsChecker` | `checkInvalidRelations` (true) | relationships |
   | 2 | `UnusedElementsChecker` | `checkUnusedElements` (true) | elements |
   | 3 | `UnusedRelationsChecker` | `checkUnusedRelations` (true) | relationships |
   | 4 | `EmptyViewsChecker` | `checkEmptyViews` (true) | views |
   | 5 | `ViewpointChecker` | `checkViewpoint` (true) | views |
   | 6 | `NestedElementsChecker` | `checkNesting` (true) | views |
   | 7 | `DuplicateElementChecker` | `checkDuplicateElements` (true) | elements |
   | 8 | `JunctionsChecker` | `checkJunctions` (true) | elements |

   Preferences live in the hammer plugin's store (`ArchiHammerPlugin.getInstance().getPreferenceStore()`,
   defaults in `preferences/PreferenceInitializer.java`, page *Preferences → Validator*).
3. Every issue goes into one of three lists by its class (`ErrorType`, `WarningType`, `AdviceType`). The result is
   a list of categories in the order **Errors, Warnings, Advice** (`ErrorsCategory`, `WarningsCategory`,
   `AdviceCategory`; names "Errors", "Warnings", "Advice"); empty categories are left out. If all three are empty
   the result is a single `OKType` (name "OK", description "Everything is OK", explanation "No problems found.",
   object null).

So the final order is: category, then checker order, then the checker's own iteration order. *Verified* for both
fixtures, and stable between runs (probe run twice, identical output).

## 2. The checkers

Texts are `HV/checkers/messages.properties`, bound with `NLS.bind` (so `''` in the file is one `'`). Typos are
Archi's and must be copied as they are: "vaild", "delete the duplicate..", "Models Tree".
`label(x)` = `ArchiLabelProvider.getLabel(x)`: the name, or the default name of the class when the name is blank
(`getDefaultName`: "Business Actor", "Junction", "Triggering relation", ...). `name(x)` = the raw name ("" when
unnamed). A diagram object's `getName()` is its element's name.

| # | Category | Name (`getName`) | Description | Object |
|---|---|---|---|---|
| 1 | Error | `Illegal relation` | `{relDefaultName} is not allowed between '{label(source)}' and '{label(target)}'` | relationship |
| 2 | Warning | `Unused Element` | `'{label(element)}' is not used in a View` | element |
| 3 | Warning | `Unused Relation` | `'{label(relationship)}' is not used in a View` | relationship |
| 4 | Advice | `Empty View` | `'{label(view)}' is empty` | view |
| 5 | Warning | `Concept in Viewpoint` | `'{label(diagramObject)}' does not belong in '{name(view)}' ({viewpointName} Viewpoint)` | **diagram object** |
| 6 | Advice | `Visual Nesting` | `'{name(child)}' is nested inside of '{name(parent)}' but there is a non-nesting relationship between them or no relationship.` | **child diagram object** |
| 7 | Warning | `Possible duplicate` | `The name '{name(element)}' is used more than once for the type '{defaultName(class)}'.` | element |
| 8 | Error | `Junction relationships` | `'{label(junction)}' has different relationship types` | junction |

Explanations (`getExplanation()`, HTML, one line, shown by the view's *Show Explanation Hint*):

| # | Explanation |
|---|---|
| 1 | `<p>The <b>{relDefaultName}</b> type is not allowed between the <b>{defaultName(source class)}</b> and <b>{defaultName(target class)}</b> concepts.</p><p>Delete this relation and use a vaild relation instead.</p>` |
| 2 | `<p>The element, '<b>{label}</b>', is not used in a View.</p><p>It may be redundant in which case you should consider deleting it from the Models Tree.</p>` |
| 3 | `<p>The relation, '<b>{label}</b>', is not used in a View.</p><p>It may be redundant in which case you should consider deleting it from the Models Tree.</p>` |
| 4 | `<p>The ArchiMate View '<b>{label(view)}</b>' does not contain any elements or relationships.</p><p>If the View does not serve any purpose consider deleting it.</p>` |
| 5 | `<p>The <b>{defaultName(element class)}</b> concept does not belong in the <b>{viewpointName}</b> Viewpoint.</p><p>Either change the Viewpoint or remove the element from the View.</p>` |
| 6 | `<p>An element in a View is nested inside of another element. However, this is only visual as the two elements may not have a semantic relationship in the model or there may be no relationship present.</p><p>The relationship between the elements should be either Composition, Aggregation, Assignment, Access, Realization, or Specialization.</p>` (constant) |
| 7 | `<p>Although duplicate names for the same type of element are permitted, this may indicate that an element is a duplicate. Provide a unique name for the element or delete the duplicate..</p>` (constant) |
| 8 | `<p>The Junction '<b>{label(junction)}</b>' has different relationship types. Incoming and outgoing relationships should all be of the same type.</p>` |

### 2.1 Rules and quirks

1. **Illegal relation:** `ArchimateModelUtils.isValidRelationship(source, target, relClass)` on the existing
   relationship (`MU/ArchimateModelUtils.java`, relationship-rules.md), i.e. with the full Junction logic and
   `hasDirectRelationship`. Consequences, all *verified*:
   - A relationship whose target is a relationship that has the same concept as an end is illegal: `Self Ref Actor`
     -association-> its own `Self Ref Assignment` gives "Association relation is not allowed between 'Self Ref
     Actor' and 'Self Ref Assignment'" (explanation names the target class "Assignment relation").
   - **Archi can create relationships its own Validator calls illegal** (creation order + Location/Grouping
     bypass): `Junction Invalid` -realization-> `JI Object` (Business Object) is valid when created (junction has
     no other relationship). Then `JI Site` (Location) -composition-> junction is accepted, because
     Location/Grouping aggregation/composition skip the junction checks. The Validator re-checks the realization
     against every source behind the junction: Location -> Business Object realization is not in the matrix, so
     "Realization relation is not allowed between 'Junction Invalid' and 'JI Object'". The composition itself is
     valid. jArchi refuses the direct `JI Site -realization-> JI Object`.
   - Matrix-invalid relationships (Business Object -triggering-> Business Actor) load without complaint; only the
     Validator reports them.
2. **Unused Element / Relation:** `DiagramModelUtils.isArchimateConceptReferencedInDiagrams` =
   `!concept.getReferencingDiagramComponents().isEmpty()` (any view). Unnamed concepts get their default name:
   "'Business Object' is not used in a View", "'Realization relation' is not used in a View" (*verified*).
3. **Empty View:** `view.getChildren().isEmpty()` (top-level children only; a view with just a Note or Group is
   not empty).
4. **Concept in Viewpoint:** per view, `ViewpointManager.getViewpoint(view.getViewpoint())` (unknown or empty id
   = None, which allows everything), then every `IDiagramModelArchimateObject` in `view.eAllContents()` (so
   elements inside groups and other elements count; *verified* `VP Forbidden Process` inside a group) whose
   element class is not `isAllowedConcept`. Connections are never checked (the "relation" text in
   `ViewpointChecker_5` is dead code; no viewpoint restricts relationships anyway, diagram-model.md §9.1). The
   view name in the description is the raw name, the viewpoint name is `IViewpoint.getName()` ("Application
   Cooperation"). Object = the diagram object, not the element.
5. **Visual Nesting** (`isNestedWithoutValidRelation`): for every `IDiagramModelArchimateObject` parent in a view
   (Groups and Notes are not parents, so elements in a group are never reported) and each direct child that is an
   `IDiagramModelArchimateObject`:
   - child element is a Junction → no issue;
   - then over the parent object's drawn connections (source connections, then target connections) that are
     ArchiMate connections with the child object as the other end: the first one that is **not** a nesting type
     → issue; a Specialization whose **target** is the child → issue; any other nesting type whose **source** is
     the child (reversed) → issue;
   - otherwise, any relationship in the model between the two elements (either direction) of a nesting type →
     no issue; else → issue.
   Nesting types: Composition, Aggregation, Assignment, Realization, Access, Specialization.
   Consequences (*verified*, `Nesting View`):
   | Case | Result |
   |---|---|
   | no relationship | issue |
   | association parent→child drawn | issue |
   | composition parent→child drawn | ok |
   | composition parent→child only drawn on another view | ok (model check) |
   | composition child→parent drawn | issue (reversed) |
   | composition child→parent only drawn on another view | **ok**: direction is only checked for drawn connections |
   | specialization parent→child drawn | issue |
   | specialization child→parent drawn | ok |
   | association drawn + composition in the model (drawn elsewhere) | issue: a drawn non-nesting connection wins |
   | Junction nested in an element | ok (ignored) |
   | element nested in a Group | ok (groups are not checked) |
   | element nested in a figure of the same element | ok if it has **any** relationship of a nesting type, to whatever element: the check asks only whether the child is an end of one of the parent's relationships (from the source, not run) |
   Description uses raw names (unnamed → `''`). Object = the **child diagram object**.
6. **Possible duplicate:** every pair (i < j) in element order with equal `safeString(name)` and the same EClass,
   except Junction–Junction pairs. Both elements go into a `LinkedHashSet` in pair order, one issue each.
   Unnamed elements of the same type are duplicates of each other ("The name '' is used more than once for the
   type 'Business Object'."); two unnamed Junctions are not; same name with a different type is not (*verified*).
   The type name is `getDefaultName(eClass)`.
7. **Junction relationships:** for each Junction, walk `getAllRelationshipsForConcept` (a HashSet copy, random
   order, but only "is there more than one EClass" matters) and report once if two classes differ. Unlike
   `isValidRelationship`, it does **not** skip Location/Grouping aggregation/composition, so a junction that Archi
   lets you build (`JM Site` -composition-> `Junction Mixed`, `JM Event` -triggering-> junction -triggering->
   `JM Process`) is still an error (*verified*). Junctions without relationships are fine.

## 3. Validator view (GUI, `com.archimatetool.hammer/.../view`)

Columns **Type** (`issue.getName()`), **Description**, **Object** (`ArchiLabelProvider.getLabel(issue.getObject())`,
i.e. the element name for a diagram object). Category rows read `Errors (5 items)` / `(1 item)`. The tree is in
Validator order until a column header is clicked (then a Collator sort within each category; categories keep
their order).

## 4. Running it from jArchi (oracle)

The hammer bundle is not visible to jArchi's class loader; load it through OSGi and call by reflection
(`tests/probe-validator.ajs`, patterns.md "Class from another Archi bundle"):
`Platform.getBundle("com.archimatetool.hammer").loadClass("com.archimatetool.hammer.validation.Validator")
.getConstructor(IArchimateModel.class).newInstance(eObjectOf(model)).validate()`. `loadClass` activates the lazy
bundle (state 8 → 32), which sets `ArchiHammerPlugin.getInstance()`, needed for the preference store.
