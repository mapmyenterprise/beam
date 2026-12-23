# Beam backlog

Organised as **epics** (one file each in `docs/backlog/`) holding **stories**. Restructured on
2026-10-16 after the architecture review (`docs/architecture/review-2026-10-16.md`); story numbers
1–43 are the old item numbers, so references in commits, the changelog and the knowledge files still
hold. Quality requirements (performance, security, backup, …) are in
`docs/requirements/non-functional.md`; stories link to them.

The format is meant to move to GitHub Issues/Projects later (one issue per open story, the epic as a
label or milestone, the fields below as labels).

## How to read and write it

- **Story heading:** `### <number> · <title> · <type> · <priority> · <status>`, then **Why**,
  **Acceptance**, **Depends on** where useful. Done stories sit in the epic's "Done" table with the
  test or commit that proves them.
- **Type:** `F` functional (what a user can do), `NF` non-functional (quality, architecture,
  operations, engineering), `Bug`.
- **Priority:** `P1` next (in "Next up" below), `P2` soon, `P3` later. Order within P1 is "Next up".
- **Status:** `[ ]` open, `[~]` in progress or partly done, `[x]` done, `[?]` waiting for a decision by
  the user.
- **New ideas** get the next free number (now: 150) in the epic they belong to. A part split off a
  story keeps its number with a letter (`38b`); phases of a story use a dot (`19.3`).
- **Definition of done:** implemented; tested in Rust and/or Playwright (screenshots looked at);
  checked against real Archi where Archi has the feature (oracle); the affected non-functional
  requirements still met; UI texts in `t()` with the German line; a `CHANGELOG.md` line under
  `[Unreleased]` for user-visible changes; knowledge files, decisions and this backlog updated; every
  surprise in `knowledge/error-log.md`.

## Epics

| Epic | Goal | State |
|---|---|---|
| [E1 Modelling and views](backlog/E01-modelling-and-views.md) | Archi parity on the canvas, plus modern drawing aids | done for everyday modelling; Archi's remaining actions open (90) |
| [E2 Workbench](backlog/E02-workbench.md) | Archi's workbench in the browser | done for one model; several models, accessibility open |
| [E3 Files, import and export](backlog/E03-files-import-export.md) | every Archi format, byte-identical; import with review | formats done; import with conflict review open |
| [E4 Scripting](backlog/E04-scripting.md) | jArchi scripts with Archi's results; plugins | done for the supported API |
| [E5 Analysis, queries, validation](backlog/E05-analysis-queries.md) | graph pattern queries, SQL, navigator, Visualiser | validator, navigator, Visualiser done; query language open |
| [E6 Language and templates](backlog/E06-language-and-templates.md) | viewpoints, labels, specializations, CI templates, ArchiMate 4, EDGY | partly; several items wait for the user |
| [E7 Platform foundation](backlog/E07-platform-foundation.md) | one write path (commands → ops → transactions), indexes, diff, persistence | **new, next** |
| [E8 Collaboration](backlog/E08-collaboration.md) | real-time co-editing with presence and per-user undo | concept decided; open |
| [E9 Versioning and releases](backlog/E09-versioning-and-releases.md) | history per object, releases, branches (also limited to folders), three-way merge | 24, 24c done; 24b, 24d–24g open |
| [E10 API, MCP, integrations](backlog/E10-api-mcp-integrations.md) | REST API, MCP for language models, CLI, coArchi2 | **new**; open |
| [E11 Server, operations, security](backlog/E11-server-operations-security.md) | self-hosted server, accounts, backup, hardening, privacy | **new**; open |
| [E12 Engineering and open source](backlog/E12-engineering-and-open-source.md) | CI, lint, tests, benchmarks, supply chain, public repo | versioning and releases done; CI: branch protection open |

## Next up

**The MVP = release 0.3.0** (decided 2026-12-22, `docs/DECISIONS.md`): Beam works like Archi, plus live
collaboration. Built in parallel lanes, tracked on GitHub (milestone `0.3.0 MVP`, one issue per story):

1. **24c** Bug: restore of an older change (history)
2. Collaboration: **19.1** rebase in the core, **19.6** per-user undo (core part)
3. Server: **69** foundation, **19.2** sync server, **70** + **19.4** storage, **71** step 1 + **19.7** accounts and roles, **73** Docker
4. **19.3** web client sync, **19.5** presence (after 2 and 3)
5. Archi parity: **82** Connect tool, **90** the remaining editor actions, **14** Specializations Manager
   and, from the parity audit of 2026-12-22 (Archi 5.10 against Beam, 44 new stories 93–136): the P1 gaps
   **93**–**103** (tree delete, in-place names, relationship attributes, Or junction, Change Type, drop
   rules, reuse a relationship, Legend, border types, tree multi-selection and order) and the bugs
   **106**, **121**, **125**
6. Team use of the server: **137** user management, **138** change your password, **139** invite links;
   bug **140**; at the end **141** MVP acceptance against Archi
7. **30** open-source readiness; the repository becomes public with 0.3.0

Moved to 0.4.0: the rest of phase B (84, 23, 27, 28, 66, 67, 50, 61, 60, 59, 56); after the MVP: 72, 74, 75,
76, 65.

### Earlier: phases A and B

Phase A of the roadmap (review §7): the foundation, before the next big features (decision D1,
accepted 2026-10-16).

1. ~~**44** Bug: script runs drop archive images (data loss)~~ (done 2026-10-16)
2. ~~**45** Model index~~ (done 2026-10-16), with **80** the benchmark (Rust, WASM and browser benchmarks done; it found bug 91, fixed)
3. **77** CI (green on GitHub since 2026-10-19; open: branch protection) and ~~**78** lint~~ (done 2026-10-16)
4. ~~**46** Commands as data~~ (done 2026-10-16)
5. ~~**47** Transaction log with author, time and version~~ (done 2026-10-16)
6. ~~**48** One change funnel with change events~~ (done 2026-10-16)
7. ~~**49** Model diff and patch~~ (done 2026-10-16)
8. ~~**51** Typed WASM boundary, panic hook~~ (done 2026-10-16)

~~Release **0.2.0** at the end of phase A~~ (released 2026-10-20, story 92, `docs/RELEASES.md`). Next: phase B, release 0.3.0: ~~52 autosave~~ (done 2026-10-24), ~~24 history~~ (done 2026-10-24; bug **24c** next, the restore rules were accepted 2026-12-22), 84 + 23 + 27 queries, 66 `beam-mcp`, 67 CLI, 50, 61 + 60, 59,
56, 28, and **30** open-source readiness: the repository becomes public with 0.3.0 (decided
2026-12-22). Story 54 (large models in the browser) could come first instead: the user's call.

## Waiting for the user

- **D4** versioning per folder: a short design session on the real use case before story 58.
- **14b** feedback on the Property Workbench prototype (https://claude.ai/artifact/AMdjxC7Lk5hThxYurenFYZ).
- **35** how a colour scheme is stored and applied; **37** EDGY's licence for icons and texts;
  **39** Sketch and Canvas views in or out; **36** plugins.
- Confirm the table export defaults of 2026-10-15 (ZIP by default, "ANSI" = Windows-1252, a partial
  export without the model row) and the Visualiser size limit (1,000 elements / 3,000 relationships).

## All stories

| # | Story | Epic | Type | Prio | Status |
|---|---|---|---|---|---|
| 1 | Resizable side panels | E2 | F | – | [x] |
| 2 | Context menu everywhere | E2 | F | – | [x] |
| 3 | CSV export (Archi's format) | E3 | F | – | [x] |
| 4 | CSV import | E3 | F | – | [x] |
| 5 | Open Exchange Format export | E3 | F | – | [x] |
| 6 | Open Exchange Format import | E3 | F | – | [x] |
| 7 | Import another model (Archi's Model Importer) | E3 | F | – | [x] |
| 8 | Import / export in the UI | E3 | F | – | [x] |
| 9 | jArchi scripts in the browser | E4 | F | – | [x] |
| 10 | Script console | E4 | F | – | [x] |
| 11 | Views, folders, notes, groups; move between folders | E1 | F | – | [x] |
| 12 | Reconnect a connection end | E1 | F | – | [x] |
| 13 | Copy / paste | E1 | F | – | [x] |
| 14 | Specializations and images: editing | E6 | F | P1 | [x] |
| 14b | Property Workbench | E6 | F | P2 | [?] |
| 15 | Viewpoints | E6 | F | – | [x] |
| 16 | Zoom, pan, fit; grid and snap | E1 | F | – | [x] |
| 17 | Layout and design tools | E1 | F | – | [x] |
| 18 | Export a view as PNG / JPEG / SVG / PDF | E3 | F | – | [x] |
| 19 | Online collaboration, phases P1–P8 (19.1–19.10) | E8 | F | P1 | [~] |
| 20 | Model validation (Archi's Validator) | E5 | F | – | [x] |
| 21 | HTML report like Archi (part of 33) | E3 | F | P3 | [ ] |
| 22 | coArchi2 bridge | E10 | F | P3 | [ ] |
| 23 | Graph queries with a standard pattern language | E5 | F | P2 | [ ] |
| 24 | Change history per object | E9 | F | P2 | [x] |
| 24b | History across reopening a file; load a saved history | E9 | F | P3 | [ ] |
| 24c | Bug: Restore of an older change overwrites later changes; no mark | E9 | Bug | P1 | [x] |
| 24d | Revert a whole change (rollback) with a conflict check | E9 | F | P2 | [ ] |
| 24e | The model's whole change log as a view | E9 | F | P2 | [ ] |
| 24f | Keeping and deleting the history | E9 | F | P3 | [ ] |
| 24g | Bring back a deleted element from the history | E9 | F | P3 | [ ] |
| 25 | ArchiMate 4 alongside 3.2 | E6 | F | P3 | [ ] |
| 25a | ArchiMate 4 preparation | E6 | NF | P3 | [ ] |
| 26 | Element hints | E2 | F | – | [x] |
| 27 | Analysis / Navigator: generated query, table and graph views | E5 | F | P2 | [~] |
| 28 | SQL over the relational view | E5 | F | P2 | [ ] |
| 29 | UI languages | E2 | F | – | [x] |
| 30 | Open-source readiness | E12 | NF | P1 | [x] 2026-12-23 |
| 31 | Label expressions | E6 | F | – | [x] |
| 32 | Markdown in documentation | E6 | F | P3 | [ ] |
| 33 | Report export: HTML and Markdown | E3 | F | P3 | [ ] |
| 34 | Versioning of Beam | E12 | NF | – | [x] |
| 35 | Templates: the colour-scheme part | E6 | F | P2 | [?] |
| 36 | Plugins / extensions | E4 | F | P3 | [?] |
| 37 | EDGY as Archi-compatible specializations | E6 | F | P3 | [?] |
| 38 | Connections that end on connections | E1 | F | – | [x] |
| 38b | Copy/paste of connections ending on connections | E1 | F | P3 | [ ] |
| 39 | Sketch and Canvas views | E1 | F | P3 | [?] |
| 40 | Equal-spacing guides | E1 | F | – | [x] |
| 40b | Distance labels while dragging | E1 | F | P3 | [ ] |
| 41 | Table export, configurable | E3 | F | – | [x] |
| 42 | Visualiser | E5 | F | – | [x] |
| 42b | Visualiser ideas | E5 | F | P3 | [ ] |
| 43 | Editor tabs and split panes; tree Expand / Collapse | E2 | F | – | [x] |
| 43b | Editor tab ideas | E2 | F | P3 | [ ] |
| 44 | Bug: script runs drop archive images | E7 | Bug | P1 | [x] |
| 45 | Model index: fast lookups at any size | E7 | NF | P1 | [x] |
| 46 | Commands as data (collaboration P0) | E7 | NF | P1 | [x] |
| 47 | Transaction log with author, time, version | E7 | NF | P1 | [x] |
| 48 | One change funnel with change events | E7 | NF | P1 | [x] |
| 49 | Model diff and patch | E7 | NF | P1 | [x] |
| 50 | Script results as commands | E7 | NF | P2 | [ ] |
| 51 | Typed WASM boundary, typed errors, panic hook | E7 | NF | P1 | [x] |
| 52 | Autosave and a local model library | E7 | F | P2 | [x] |
| 53 | Several models open at once | E2 | F | P2 | [ ] |
| 54 | Responsive at 50,000 objects | E7 | NF | P2 | [ ] |
| 55 | Split `main.ts` into modules | E7 | NF | P2 | [ ] |
| 56 | Releases (baselines) | E9 | F | P2 | [ ] |
| 57 | Branches and merge back | E9 | F | P3 | [ ] |
| 58 | Scoped branches (versioning per folder) | E9 | F | P3 | [ ] |
| 59 | Compare two states | E9 | F | P2 | [ ] |
| 60 | Three-way merge engine and conflict review | E9 | NF | P2 | [ ] |
| 61 | Import with conflict review | E3 | F | P2 | [ ] |
| 62 | Bug: a ZIP-format model cannot be merged | E3 | Bug | P2 | [ ] |
| 63 | Save back to the opened file | E3 | F | P3 | [ ] |
| 64 | jArchi API, priority B | E4 | F | P3 | [ ] |
| 65 | Public REST API | E10 | F | P2 | [ ] |
| 66 | MCP server for language models | E10 | F | P2 | [ ] |
| 67 | Command-line tool `beam` | E10 | F | P2 | [ ] |
| 68 | Export to a graph database | E10 | F | P3 | [ ] |
| 69 | Server foundation | E11 | NF | P1 | [x] |
| 70 | Storage and migrations | E11 | NF | P1 | [~] |
| 71 | Accounts, roles and sign-in | E11 | NF | P1 | [~] |
| 72 | Backup and restore | E11 | NF | P2 | [ ] |
| 73 | Deployment and upgrades | E11 | NF | P1 | [~] |
| 74 | Observability and audit log | E11 | NF | P2 | [ ] |
| 75 | Security hardening | E11 | NF | P2 | [ ] |
| 76 | Privacy (GDPR) | E11 | NF | P2 | [ ] |
| 77 | Continuous integration | E12 | NF | P1 | [~] |
| 78 | Lint and formatting | E12 | NF | P1 | [x] |
| 79 | Unit tests for the TypeScript side | E12 | NF | P2 | [~] |
| 80 | Scale benchmarks and performance budgets | E12 | NF | P1 | [~] |
| 81 | Dependency and supply-chain hygiene | E12 | NF | P2 | [ ] |
| 82 | Connect tool after a connection is created | E1 | F | P1 | [x] |
| 83 | Accessibility | E2 | NF | P3 | [ ] |
| 84 | Graph index and query engine foundation | E5 | NF | P2 | [ ] |
| 85 | Comments and threads | E8 | F | P3 | [ ] |
| 86 | Architecture documentation | E12 | NF | P2 | [ ] |
| 87 | Archi oracle in CI | E12 | NF | P3 | [ ] |
| 88 | WebMCP in the browser (experiment) | E10 | F | P3 | [ ] |
| 89 | Webhooks | E10 | F | P3 | [ ] |
| 90 | Archi parity: the remaining editor actions | E1 | F | P1 | [~] |
| 91 | Bug: every refresh measured tree icons row by row | E7 | Bug | P1 | [x] |
| 92 | Releases: process, notes and a release workflow | E12 | NF | P1 | [x] |
| 93 | Delete in the model tree acts on the open view, not the model | E2 | Bug | P1 | [x] |
| 94 | In-place name editing on the canvas and in the tree | E1 | F | P1 | [x] |
| 95 | Relationship and junction attributes in the inspector | E1 | F | P1 | [x] |
| 96 | An Or junction is drawn as an And junction | E1 | Bug | P1 | [x] |
| 97 | Change the type of elements and relationships (Archi's "Set Concept Type") | E1 | F | P1 | [x] |
| 98 | Drop from the model tree like Archi: connections, several items, relationships, views | E1 | F | P1 | [x] |
| 99 | Reuse an existing relationship when connecting | E1 | F | P1 | [x] |
| 100 | Legend: render, create, options | E1 | F | P1 | [x] |
| 101 | Note and group border types | E1 | F | P1 | [x] |
| 102 | Model tree: multi-selection, cut/paste, keyboard | E2 | F | P1 | [x] |
| 103 | Model tree order and labels like Archi | E2 | F | P1 | [x] |
| 104 | Line curves and line jumps on connections | E1 | F | P2 | [ ] |
| 105 | Connection label position; plain-connection line style and arrowheads | E1 | F | P2 | [ ] |
| 106 | A stored line colour on elements overrides the derived colour; edit "derive" | E1 | Bug | P1 | [x] |
| 107 | Icons and images on figures: icon colour, visibility, custom image, image object | E1 | F | P2 | [ ] |
| 108 | View references: draw, open and rename like Archi | E1 | F | P2 | [ ] |
| 109 | Relationship tools in the palette | E1 | F | P2 | [ ] |
| 110 | Quick Add: new element at the pointer (Shift+A) | E1 | F | P2 | [ ] |
| 111 | Invert connection direction | E1 | F | P2 | [ ] |
| 112 | Delete from View, keep children | E1 | F | P2 | [ ] |
| 113 | Specializations in the palette | E6 | F | P2 | [ ] |
| 114 | Properties table like Archi's | E1 | F | P2 | [ ] |
| 115 | Properties Manager: rename or delete a property key in the whole model | E6 | F | P2 | [ ] |
| 116 | Generate View For… from the tree and the canvas (Ctrl+G) | E5 | F | P2 | [ ] |
| 117 | Search and filter like Archi's search widget | E2 | F | P2 | [ ] |
| 118 | Outline: overview of the open view | E2 | F | P2 | [ ] |
| 119 | Validator: choose the checks; act on several issues | E5 | F | P2 | [ ] |
| 120 | Script library: kept scripts, Scripts context menu, shortcut keys | E4 | F | P2 | [ ] |
| 121 | Files written by scripts with `$.fs.writeFile` are lost | E4 | Bug | P1 | [ ] |
| 122 | jArchi dialogs (`window.*`) and `require()` | E4 | F | P2 | [ ] |
| 123 | Warn when a reconnection changes other views | E1 | F | P3 | [ ] |
| 124 | Drawing gestures: size on create, Shift constraints, resize several | E1 | F | P3 | [ ] |
| 125 | A junction can be resized | E1 | Bug | P1 | [x] |
| 126 | Canvas selection and keys: Select All with connections, marquee modes, Viewpoint ▸, Ctrl+/, Alt+Enter | E1 | F | P3 | [ ] |
| 127 | Tooltips on figures | E1 | F | P3 | [ ] |
| 128 | Model tree extras: drop a file to open, Visible Folders, Go Into, Link to View | E2 | F | P3 | [ ] |
| 129 | Archi's diagram defaults in Settings | E2 | F | P3 | [ ] |
| 130 | Dark theme, following the system | E2 | F | P3 | [ ] |
| 131 | Help: user guide and context help | E2 | F | P3 | [ ] |
| 132 | ArchiMate Relationships table | E6 | F | P3 | [ ] |
| 133 | Template gallery: built-in templates and "My Templates" | E6 | F | P3 | [ ] |
| 134 | Open Exchange export: Dublin Core metadata | E3 | F | P3 | [ ] |
| 135 | Document report like Archi's Jasper report (DOCX/PDF) | E3 | F | P3 | [ ] |
| 136 | jArchi priority C: type change, merge, duplicate, view references, rendering | E4 | F | P3 | [ ] |
| 137 | User management in the UI | E11 | F | P1 | [ ] |
| 138 | Change your own password | E11 | F | P1 | [ ] |
| 139 | Invite links for a model | E8 | F | P1 | [ ] |
| 140 | Bug: without a server, every page load logs a 404 for api/me | E8 | Bug | P1 | [x] |
| 141 | MVP acceptance against Archi | E12 | NF | P1 | [ ] |
| 142 | Bug: a server restarted from a snapshot orders connections differently | E8 | Bug | P1 | [x] |
| 143 | Bug: undo of a property change overwrites another user's change to another property | E8 | Bug | P2 | [ ] |
| 144 | Imports, merges and script runs in a shared model | E8 | F | P2 | [ ] |
| 145 | Server sessions survive a restart | E11 | F | P3 | [ ] |
| 146 | Bug: a group's text position is stored but always drawn at the top | E1 | Bug | P2 | [ ] |
| 147 | Bug: long names run out of very small figures | E1 | Bug | P3 | [ ] |
| 148 | Flaky test: autosave after a crashed tab | E12 | NF | P2 | [ ] |
| 149 | Translate the old German entries of knowledge/error-log.md | E12 | NF | P3 | [ ] |
