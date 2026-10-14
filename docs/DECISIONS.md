# Decisions

Product and architecture decisions, newest last. Each entry: date, decision, reason, consequences.
Details live in the linked documents.

## 2026-10-14

| Topic | Decision | Reason / consequences |
|---|---|---|
| Reference implementation | Archi 5.10 is the reference; real Archi run headless (jArchi, CLI providers) is the test oracle for every feature Archi has | Beam's files must open in Archi unchanged; see `CLAUDE.md` |
| Language | **English is the primary language** for UI, code, docs and decisions. UI texts in language files; German as the first translation; contributions of other languages welcome | Open-source project with an international audience (backlog 29) |
| Openness | Publish Beam as **open source on GitHub (MIT)** | Others can use and improve it; Archi and jArchi are MIT too |
| Online collaboration | Self-hosted Docker server, 2–5 concurrent editors per model, everyone moves to Beam (no Archi in parallel), username/password for test phases then OIDC/SAML, comments later, short reconnect only (no long offline) | `docs/collaboration-concept.md` §8 |
| Change history | Every element, relationship, view and folder gets a history; stored as JSON next to the model (Archi file untouched), later distributed; basis for conflict resolution | `docs/collaboration-concept.md` §9, backlog 24 |
| Graph queries | Later, but before online collaboration; language to be chosen then (recommendation: openCypher/GQL pattern syntax) | Backlog 23; depth analysis (27) and SQL (28) build on one shared relational/graph view |
| ArchiMate 4 | Prepare now, build later: a per-model language switch, conformance highlighting with migration tips, migration as previewed transformations; keep catalog, rules and notation keyed by language version | Archi 5.10 supports 3.2 only, so no oracle yet; backlog 25, 25a |
| Element hints | Reuse Archi's 110 hint texts (MIT, © Phillip Beauvoir, Jean-Baptiste Sarrodie, The Open Group) with attribution | Backlog 26; `web/src/hints/LICENSE-archi-hints.txt` |
| Property and specialization management | To go beyond Archi (model-wide matrix, statistics, transformations with preview, property schemas per specialization); UX settled by iterating on a clickable prototype | Backlog 14b; prototype artifact "Property Workbench" |
| Canvas settings (2026-10-14) | Zoom, grid and snapping follow Archi's defaults (grid 12 px hidden, snap to grid and to alignment guides on, Alt switches snapping off) and are user settings kept in the browser (`localStorage`), not in the model; zoom is per view and per session | Same feel as Archi, nothing Beam-specific in the `.archimate` file; snapping maths ported from GEF into `snap.rs` |
| Equal-spacing snapping (2026-10-14) | Beyond Archi: moved figures also snap to equal gaps with their row/column neighbours (draw.io/Figma style), between Archi's alignment guides and the grid, so Archi's guides keep priority; on by default, can be switched off in the Grid menu | The user asked for what modern drawing tools offer; Archi's own snapping is unchanged when it is off |
| Versioning (2026-10-14) | SemVer `0.MINOR.PATCH` until the user decides on 1.0; one version for crates and web app; `CHANGELOG.md` (Keep a Changelog) with a short description per version; version shown in the header and "About Beam"; git tag `vX.Y.Z` per release (the first tag, `v0.1.0`, waits for the user) | Requested by the user to keep compatibility under control; `tests/version.rs` keeps the numbers and the changelog in step |
| Format versions (2026-10-14) | Every file or stored structure Beam writes **besides the Archi file** (templates, history, settings exports, later plugins) carries an integer `beamFormat`. Readers migrate older formats and refuse newer ones with a clear message; a format change is a MINOR version bump with a changelog entry. The `.archimate` file itself stays exactly Archi's format | Old and new Beam versions must never misread each other's files; Archi compatibility is not negotiable |
