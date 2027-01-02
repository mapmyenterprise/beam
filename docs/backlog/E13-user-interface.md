# E13 · A better user interface (release 0.6.0)

**Goal:** somebody new to Beam draws a first view without help, and somebody who knows Archi finds everything at once. The interface
grew feature by feature; this epic looks at it as a whole. Decided by the user on 2026-12-25: a release of its own, before
branches (0.7.0), which need much new interface and should build on it. Comments (85) moved into 0.6.0 on 2027-01-02.

**Status:** open; begins now, 0.5.0 is out. Small annoyances can still go into 0.5.0.

**Order:** 201 first. Nothing of 202–205 and 212 is built before the user has chosen a design; what they say here is the problem, not
the solution. Each story leaves an interface that can be used.

**Stories of other epics that belong to 0.6.0:** 163 (narrow windows, E2), 83 (accessibility, E2) and 85 (comments, E8). To be decided with the designs:
130 (dark theme, E2), 14b (Property Workbench, E6), 117 (search and filter, E2), 118 (outline, E2).

## What bothers the user

Collected as it comes, each with its date and the story that solves it.

| Date | What | Story |
|---|---|---|
| 2026-12-30 | The view lay over the tabs of the panel at the bottom ([#126](https://github.com/mapmyenterprise/beam-ea/issues/126)) | 219, fixed; the room the two share: 203 |

Seen by others:

| Date | What | Story |
|---|---|---|
| 2026-12-25 | In German the header and the view's toolbar wrap into a second row even at 1,400 pixels | 202 |
| 2026-12-25 | Merge dialog: the values stand far from the choice they belong to | 212 |
| 2027-01-01 | 17 findings with the use cases they touch: [`docs/design/ui-analysis.md`](../design/ui-analysis.md), chapter 6 | 201–205, 212, 222, 223 |

## Open

### 201 · Interface review and designs to choose from · F · P1 · [~]
- **Done 2027-01-01, first part:** [`docs/design/ui-analysis.md`](../design/ui-analysis.md): personas, 45 use cases with frequency and importance
  (estimates, to be corrected by the user), the interface today with measurements, findings, requirements for the designs, steps of the
  migration. The user set: first of all for people from Archi; rebuilt step by step.
- **Done 2027-01-01, second part:** three designs as a click dummy and a plan for testing them with users: [`docs/design/designs.md`](../design/designs.md).
- **Left:** the user's corrections to the analysis; the dialogs one by one in both languages; the tests with users; the choice.
- **Why:** changes one by one made the interface what it is. A picture of the whole comes first.
- **Acceptance:** the list above is filled with the user; every screen and dialog looked at, with screenshots, in English and German; the
  most frequent tasks counted in clicks (open a file, new view, draw and connect three elements, find an element, change a
  property, save, share); two or three designs that can be looked at in the browser; the user's choice, with reasons, in
  `docs/DECISIONS.md`. Stories 202–205 and 212 are then written anew where the design says so.

### 202 · Header and view toolbar: what is needed often comes first · F · P1 · [ ]
- **Why:** the header is full, and its buttons all have the same weight: New, Open, Load sample, Recent, Save, Import, Export, Undo, Redo, account,
  language, settings. The view's toolbar has buttons for deleting that cannot be used most of the time.
- **Acceptance:** the frequent commands are seen at once, the others are found where one looks for them; it fits at 1,200 pixels in
  German, the longer language; every command can still be reached by keyboard.
- **Depends on:** 201; 63 adds Save As, 193 changes the line for hints.

### 203 · The panel at the bottom: fewer things side by side · F · P1 · [ ]
- **Why:** nine tabs in one row (Properties, Scripts, Hints, Analysis, Query, History, Compare, Releases, Validator). What belongs to the selected object
  stands beside what belongs to the whole model.
- **Acceptance:** the tabs are arranged by what they are about; whoever only edits properties is not kept busy by the others; tabs, sizes and
  positions are remembered.
- **Depends on:** 201; related: 14b.

### 204 · A start that helps · F · P1 · [ ]
- **Why:** without a model, Beam shows an almost empty workbench with one sentence ("Open an Archi model to start."), and greyed-out buttons.
- **Acceptance:** at the start one can open a file, begin a new model, take a sample or template, and go on with a recent model or, on a
  server, a shared one; one sentence says where the models are kept (as on the website); a new model leads to its first view.
  Somebody who has never seen Beam draws a view with two connected elements in five minutes, tried with at least three people.
- **Depends on:** 201; related: 131 (help), 133 (template gallery).

### 205 · One look: buttons, dialogs, colours, spacing · NF · P1 · [ ]
- **Why:** dialogs and panels were made one after the other, each with its own small rules.
- **Acceptance:** one set of colours, sizes, spacing and parts (button, field, table, dialog, menu, notice) in one place, used by all screens; colours
  as variables, so that a dark theme (130) needs no second round; contrast AA (83); the bundle does not grow by more than a tenth.
- **Depends on:** 201. The basis of 202–204: build it with the first of them, not before them on its own.

### 212 · Dialogs: the same steps in the same place · F · P2 · [ ]
- **Why:** import with a review, comparing, merging, exporting, releases and sharing are many dialogs with much text in them.
- **Acceptance:** the same order everywhere (what it is about, choices, result, buttons), the main button in one place and named after what it does;
  texts gone through in both languages, shorter where possible; Escape and Enter do the same everywhere.
- **Depends on:** 201, 205; after 177, which adds the largest dialog.

### 222 · Bug: a context menu higher than the window cannot be reached to its end · Bug · P1 · [ ]
- **Seen 2027-01-01:** the context menu of a figure is 972 pixels high. In a window of 900 pixels its end (Export, Settings, About) lies below
  the edge, and the menu does not scroll. The menus of the tree (833) and the empty view (763) have the same in lower windows.
- **Acceptance:** every menu stays inside the window and scrolls if it must, submenus too, with the mouse and the keyboard; a UI test at
  1,366 × 768. 202 makes the menus shorter; this does not wait for it.

### 223 · Viewers of a shared model get a screen for reading · F · P1 · [ ]
- **Why:** who may only view sees the palette, all tools and the delete buttons; only the tooltip of the status says that nothing can be changed.
  In a test with a simulated server, Delete from view took a figure off the viewer's screen without a word.
- **Acceptance:** a viewer sees what reads, searches, analyses and exports, and no command that changes the model; keys for them do nothing and say
  why; it is plain that the model is open for viewing; if the role changes while the model is open, the screen follows.
- **Depends on:** 201 for the looks. First check with a real server what the viewer sees after a refused change; if it stays wrong, that part
  is a bug of its own and does not wait.

## Done

| # | Story | Proof |
|---|---|---|
