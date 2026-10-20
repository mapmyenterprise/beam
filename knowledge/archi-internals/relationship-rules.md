# Relationship validity rules

All paths are relative to `sources/archi/com.archimatetool.model/` unless they start with `archi/` or `jarchi/`.

## 1. Where the rules live

| File | Role |
|---|---|
| `model/relationships.xml` (4034 lines, `<relationships version="3.2">`) | Full source×target matrix (ArchiMate 3.2 Appendix B) |
| `model/relationships-keys.xml` | Maps a key letter to a relationship EClass |
| `src/com/archimatetool/model/util/RelationshipsMatrix.java` | Singleton that parses both files with JDOM at first use |
| `src/com/archimatetool/model/util/ArchimateModelUtils.java` | Public API: `isValidRelationship(...)`, `isValidRelationshipStart(...)`, `getValidRelationships(...)`, plus Junction logic |
| `src/com/archimatetool/model/util/RelationshipDerivation.java` | Enum `DERIVED/DIRECT/INVALID`. Package-private and effectively unused (see §5) |

### Key letters (`relationships-keys.xml`)
| char | relationship | char | relationship |
|---|---|---|---|
| a | Access | o | Association |
| c | Composition | r | Realization |
| f | Flow | s | Specialization |
| g | Aggregation | t | Triggering |
| i | Assignment | v | Serving (v = "used by") |
| n | Influence | | |

### Matrix format (`relationships.xml`)
```xml
<relationships version="3.2">
    <source concept="ApplicationCollaboration">
        <target concept="ApplicationCollaboration" relations="cfgostv" />
        <target concept="Artifact" relations="ao" />
        <target concept="Grouping" relations="acfginorstv" />
        <target concept="Relationship" relations="o" />
        ...
    </source>
    ...
    <source concept="Relationship"> ... </source>
</relationships>
```
- There are 62 `<source>` blocks: the 60 element EClasses, `Junction`, and the pseudo concept
  **`Relationship`**. Each source has a `<target>` for every concept (3844 targets in total).
- `concept` is the EClass name. `"Relationship"` maps to the abstract `ArchimateRelationship`
  (`RelationshipsMatrix.getEClass`). When looking up, any relationship subclass is folded onto
  it (`getMapEClass`).
- `relations=""` means nothing is allowed. Examples: `Relationship → Junction`,
  `Relationship → Relationship`, `Junction → Relationship`.
- Relationship-to-relationship as stored in the file: from any element to `Relationship` the value is
  usually `o` (association to a relationship). `Grouping`, `Location` and `Plateau → Relationship`
  allow `cgo`. `Relationship → <element>` is exactly `o` for all 60 element types and `""` for `Junction` and
  `Relationship` (checked in the file and against `createRelationship`, see §3 "Relationship as source").
- All letters in the shipped file are lowercase. The loader reads the case: lowercase means
  "derived" and uppercase means "direct"
  (`relations.relationships().put(rel, Character.isLowerCase(key))`), so every entry currently
  counts as "derived". The unit test even says `// will always return derived for now`
  (`archi/tests/com.archimatetool.model.tests/.../ArchimateModelUtilsTests.java` l.83).
  **Treat the letters as plain allowed/not allowed.**

## 2. How `RelationshipsMatrix` works
```java
// RelationshipsMatrix.java
record TargetRelations(String relationKeys, Map<EClass, Boolean> relationships)  // Boolean = derived
private final Map<Character, EClass> relationsKeyMap;                     // 'a' -> AccessRelationship
private final Map<EClass, Map<EClass, TargetRelations>> matrixMap;        // source -> target -> rels

boolean isValidRelationship(EClass s, EClass t, EClass rel) {
    TargetRelations r = getTargetRelations(s, t);        // folds relationship subclasses
    return r != null && r.relationships().containsKey(rel);
}
boolean isValidRelationshipStart(EClass s, EClass rel) {  // "can this source start rel at all?"
    return matrixMap.get(getMapEClass(s)).values().stream()
              .anyMatch(m -> m.relationships().containsKey(rel));
}
```
`getRelationKeys(s, t)` returns the raw letter string. Unknown or duplicate letters are only logged
(`ILog`).

## 3. `ArchimateModelUtils.isValidRelationship(IArchimateConcept, IArchimateConcept, EClass)`
This concept-level check (l.78-140) is the one used by the GUI, jArchi and the CSV importer. On top of
the matrix it adds:

1. **No relationship between a relationship and its own endpoints.** If
   `hasDirectRelationship(src, tgt)` returns true (one side is a relationship that already touches the
   other side), the answer is `false`.
2. **Junction as source:**
   - every relationship *coming into* the junction must still be valid from its own source type
     to the new target type. This is checked with
     `isValidRelationship(rel.getSource().eClass(), target.eClass(), type)`.
   - all relationships on the junction must have the **same type** as the new one.
     Aggregation/Composition coming from a Grouping or Location is exempt
     (`isGroupingOrLocationAggregationOrCompositionRelationship`).
3. **Junction as target:** the mirrored check against the junction's *outgoing* relationships, plus the
   same same-type rule. The whole check is skipped when the source is a Grouping or Location and the
   type is Aggregation or Composition. The comment cites ArchiMate 3 Appendix B.
4. Finally the matrix check: `isValidRelationship(src.eClass(), tgt.eClass(), type)`.

Note: the Junction checks look only one hop through the junction. They do not follow chains of
junctions.

`isValidRelationshipStart(concept, type)` (l.54) applies the same Junction same-type rule and then
calls `RelationshipsMatrix.isValidRelationshipStart`. The diagram editor uses it to decide whether a
connection drag may *start* at a source
(`archi/com.archimatetool.editor/.../diagram/policies/ArchimateDiagramConnectionPolicy.isValidConnectionSource`).

`getValidRelationships(src, tgt)` filters `getRelationsClasses()` (a fixed order of 11 types) with the
concept-level check. The Magic Connector menu uses it.

### Relationship as source, oracle-verified (Archi 5.10.0, jArchi 1.12.0, 2026-10-15)
`tests/build-fixture-conn-from-conn.ajs` → `tests/fixtures/expected/conn-from-conn.txt`, lines
`OUT|rule|<source rel type>|<new type>|<target type>|ok|refused`: source relationships of type association, access
and serving × all 11 new types × 61 element types (incl. junction) and one relationship of each of the three types =
2112 `createRelationship` calls. Result, identical for all three source types:
- **ok (180):** association to each of the 60 non-junction element types.
- **refused:** every other type (composition … specialization) to anything; association to a Junction; association to
  a relationship (relationship → relationship, "Invalid relationship of type association-relationship").
- `OUT|rule-own-endpoint`: association from a relationship to its own source or target element is refused
  (`hasDirectRelationship`, rule 1 above), 6/6.
The source relationship's type does not matter (the matrix folds every relationship onto `Relationship`).

### Additional diagram-level rules (editor, not model)
`ArchimateDiagramConnectionPolicy.isValidConnection` (l.323):
- A plain `DiagramModelConnection` is allowed only when at least one end is a Note, Group or
  DiagramModelReference.
- An ArchiMate connection needs two `IDiagramModelArchimateComponent` ends. It is **not allowed
  connection→connection**, even where the matrix might permit relationship-to-relationship.
  Element→connection (for example an association to a relationship) is allowed if the matrix says so.
  Verified by calling the package-private statics `isValidConnectionSource && isValidConnection` by reflection
  (`OUT|gui` lines in `tests/fixtures/expected/conn-from-conn.txt`): connection→Requirement and Requirement→connection
  only association; connection→connection refused for all 11 types; plain connection note↔relationship connection ok,
  relationship connection→relationship connection or element refused. A plain connection can never be an end in the
  editor (its `DiagramConnectionEditPart` is no `NodeEditPart`), and jArchi's `createConnection` refuses it too.
- **Loading checks nothing:** a file with an association relationship → relationship (built on the EMF objects) loads
  and draws (diagram-model.md §5.1a).
- Viewpoints (`model/viewpoints.xml`, `viewpoints/Viewpoint.isAllowedConcept`) restrict which
  **elements** a view should contain (palette and ghosting). They do **not** restrict relationships.

## 4. Where validity is (not) enforced

| Path | Checks? | Source |
|---|---|---|
| Drawing a connection in a diagram | yes, concept-level | `ArchimateDiagramConnectionPolicy` |
| Reconnecting a connection end | yes | same, l.122-127 |
| Nested-element auto relations | yes | `CreateNestedArchimateConnectionsWithDialogCommand`, `NewNestedRelation(s)Dialog` |
| Change element type (`SetConceptTypeCommandFactory`) | yes, invalid relationships are reported or removed | `editor/model/commands/SetConceptTypeCommandFactory` |
| Invert connection | yes | `InvertConnectionCommand` |
| CSV import | yes | `archi/com.archimatetool.csv/.../CSVImporter` |
| jArchi `model.createRelationship`, `rel.source=`, `rel.target=` | yes, and throws `ArchiScriptException: Invalid relationship of type …` | `jarchi/com.archimatetool.script/.../dom/model/ModelFactory.java` l.104, `ArchimateRelationshipProxy.java` l.68/136 |
| jArchi `$.model.isAllowedRelationship(type, srcType, tgtType)` | type-level matrix only | `jarchi/.../dom/model/Model.java` l.138 |
| **File load** | **no** | EMF just deserializes. `ModelChecker` does not check rules either |
| Open Group XML import | (not verified) | `org.opengroup.archimate.xmlexchange/XMLModelImporter` |

So **invalid relationships can exist in models** (forged XML, older spec versions). The Rust core has
to load them and should flag them (like `broken-test.archimate`), not reject the file.

Verified with the headless runner: `createRelationship("influence-relationship", …, BusinessActor,
BusinessRole)` throws `Invalid relationship of type influence-relationship`, and Goal→Goal influence
succeeds.

## 5. Derivation rules
Archi 5.10 has **no relationship derivation engine**. `RelationshipDerivation` and
`getDerivedRelationships()`/`getDirectRelationships()` are commented `/*public*/` in
`ArchimateModelUtils` (l.208-230). They only expose the lowercase/uppercase flag from §1, which is
always "derived". The old "Derived Relations" folder of ArchiMate 2 models is merged into Relations by
`Archimate2To3Handler`. If we ever want derivation (ArchiMate 3.2 §B potential derivations), we
have to build it ourselves. The matrix only tells which results are *allowed*.

## 6. Recommendation: embedding the rules in Rust
The matrix is static data. Compile it into a **bitset table** at build time:

```rust
// build.rs (sketch)
// 1. parse relationships-keys.xml + relationships.xml (copied into the repo, e.g. core/data/)
//    with roxmltree; 2. map concept names -> ElementType index (61 + "Relationship" pseudo = 62)
// 3. emit: pub static MATRIX: [[u16; 62]; 62]  // bit i = RelType i allowed
println!("cargo:rerun-if-changed=data/relationships.xml");
```
```rust
// runtime
pub fn is_valid_type_level(s: ConceptClass, t: ConceptClass, r: RelType) -> bool {
    MATRIX[s.matrix_index()][t.matrix_index()] & (1 << r as u16) != 0
}
pub fn is_valid(model: &Model, src: &Id, tgt: &Id, r: RelType) -> bool {
    // 1. has_direct_relationship guard
    // 2. junction source/target checks (port §3 1:1, incl. Grouping/Location exemption)
    // 3. is_valid_type_level
}
```
Why `build.rs` and not `include_str!` plus runtime parsing:
- No XML parser is needed in the WASM binary for this. The table is about 62×62×2 bytes ≈ 7.7 KB,
  versus about 150 KB of XML text.
- Lookups take O(1) with no lazy-init/`OnceCell` in the WASM path.
- Archi changes the file between versions (`version="3.2"`), and `rerun-if-changed` picks that up.
  Keep the XML byte-identical to Archi's, so diffing against new Archi releases is trivial.
- Keep the raw letter strings too (`&'static str` per cell) so tests can compare against
  `RelationshipsMatrix.getRelationKeys`.

Test strategy: one jArchi oracle script that loops over all 61×61×11 element/junction combinations with
`$.model.isAllowedRelationship(relType, srcType, tgtType)` (`jarchi/.../dom/model/Model.java` l.129)
and prints a CSV. The check is purely type-level, so it needs no elements, and it takes kebab-case
names. The `Relationship` pseudo concept **can** be passed as `"archimate-relationship"` (the abstract
EClass; `getMapEClass` folds it). *Verified 2026-10-13:* all 3844 cells come back.
`cargo test` then compares that CSV to `MATRIX`. A second script, which builds Junction scenarios
with `model.createRelationship`, covers §3.

## 7. Status in Beam (2026-10-13)
Implemented as recommended: `crates/archimate-core/build.rs` compiles `data/relationships.xml`
(a byte-identical copy of Archi's) into `MATRIX: [[u16; 62]; 62]`; `src/rules.rs` ports
`isValidRelationship` 1:1 (own-endpoint guard, junction one-hop and same-type rules,
Grouping/Location exemption) and adds `validate(model)` for existing relationships, judged as if
newly created (the relationship itself is ignored).

Oracle tests (`crates/archimate-core/tests/rules_oracle.rs`):
- `tests/fixtures/relationship-matrix.csv` from `tests/build-fixture-relationship-matrix.ajs`:
  3844 cells × 11 types, all identical.
- `tests/fixtures/junctions.archimate` + `junctions-candidates.csv` from
  `tests/build-fixture-junctions.ajs`: 16 concept-level verdicts from `createRelationship`, all identical.
  Notable verdicts: Grouping `serving` into a junction is allowed (the indirect check passes, so the
  exemption doesn't matter); `X -composition-> J` on a serving junction is rejected (mixed types).
- Not yet a Rust test: `tests/fixtures/expected/conn-from-conn.txt` (2112 `OUT|rule` + 6 `OUT|rule-own-endpoint`
  verdicts with a relationship as source, from `tests/build-fixture-conn-from-conn.ajs`, §3).
