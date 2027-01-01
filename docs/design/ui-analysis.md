# The user interface of Beam EA 0.5: users, use cases, and what a new concept must do

Written 2027-01-01 as the first part of story 201 (`docs/backlog/E13-user-interface.md`). It is the basis for the designs, the
concept and the migration. **It chooses no design:** that is the next step, and the user's choice.

Set by the user on 2027-01-01:

- **First of all for people who come from Archi** and model every day. Where two needs pull in different directions, theirs wins.
- Four groups of roles exist: lead architects; domain and solution architects and analysts; stakeholders and reviewers;
  administrators and people who automate. Two of them are split below, because their days differ.
- **Rebuilt step by step:** each step can be used at once; there is no second interface beside the old one.

| Chapter | Answers |
|---|---|
| [1](#1-the-result-in-short) | What matters most |
| [2](#2-personas) | Who uses Beam |
| [3](#3-use-cases) | What they do, and where it is today |
| [4](#4-who-does-what-and-how-often) | How often and how important, by persona; the ranking |
| [5](#5-the-interface-today) | How the interface is built, with measurements |
| [6](#6-findings) | Where it does not fit the use cases |
| [7](#7-what-the-concept-has-to-do) | Requirements for the designs |
| [8](#8-migration) | The order of the steps, the rules, how to measure success |
| [9](#9-open-questions) | What the user decides |

**How sure is this?** The interface (chapter 5) was read in the code and measured in the running app. The personas and every number in
chapter 4 are **estimates**: Beam collects no usage data, and nobody was interviewed. Correct them where you know better; the
ranking follows from them.

## 1. The result in short

1. **Few use cases carry the day.** Eleven of 45 stand out: open, save, move between views, find, see relations, create, reuse, connect, delete
   and undo, name and describe, edit properties. They need to be in sight.
2. **The interface gives everything the same weight.** Nine tabs in one row, 18 commands that repeat in every context menu,
   and a header where Load sample is as large as Save.
3. **Drawing gets a third of the screen.** On a laptop (1,440 × 900) the view has 38 % of the window in English and 34 % in German; at
   1,200 × 800 in German it is 24 %.
4. **The way to the first view is hidden.** A new model shows the Visualiser. A view is made only by a right click on the folder "Views".
5. **Readers get the editor's screen.** Somebody who may only view a shared model sees the palette, the tools and the delete buttons, and can press them.
6. **Once started, drawing is quick.** Two clicks and a name for an element, four clicks for a relationship. A new concept must not make this slower.

## 2. Personas

Invented people for real roles. "Weight" is how much a persona counts in the ranking.

| Persona | Role | Goal | Knows | Time in Beam | Weight |
|---|---|---|---|---|---|
| **Modeller** (Robin) | Domain or solution architect. **The primary persona** | Keep their own area right and explain it in views | Archi and ArchiMate very well; uses keys | Hours, most days | 3 |
| **Lead** (Kim) | Enterprise or lead architect | One consistent model; quality, releases, structure | Archi and ArchiMate very well | Daily, often to read and check | 2 |
| **Analyst** (Alex) | Business analyst, project architect | Get one view done for a project | Some ArchiMate, other drawing tools | A few days a month, in bursts | 1 |
| **Reader** (Chris) | Manager, subject expert, reviewer | Find an answer, give feedback | No ArchiMate | Minutes, weekly; also on a tablet | 1 |
| **Operator** (Jona) | Administrator of the server | It runs, is backed up, and the right people get in | Servers, not ArchiMate | Minutes, weekly | 1 |
| **Automator** (Sascha) | Tool owner, data analyst | Data in and out, checks, reports, scripts | jArchi, SQL, APIs | Weekly, in bursts | 1 |

What each of them would complain about first today:

- **Modeller:** little room for the view; no relationship tools in the palette (109); properties only one object at a time (114).
- **Lead:** what belongs to the whole model (validate, compare, releases) is spread over tabs, two header menus and context menus.
- **Analyst:** does not know how to begin; 72 entries in the palette, all open; the explanation of a type is in a tab below.
- **Reader:** a workbench full of things that are not for them; no way to comment (85).
- **Operator:** everything is in the account menu, which fits; nothing urgent.
- **Automator:** queries and scripts in a panel 240 pixels high.

## 3. Use cases

"State": **have** = it is there; **part** = there, with a known gap (story number); **weak** = possible, but not made for it; **missing** = not there.
**A · Files and models**

| # | Use case | Where today (0.5.0) | State |
|---|---|---|---|
| A1 | Open a model (file, recent, after a reload) | Open .archimate, Recent ▾, Ctrl+O, tabs restored | have |
| A2 | Save, or know that it is saved | Save, Ctrl+S, Save As…, autosave text | have |
| A3 | Start a new model, empty or from a template | New; template only in the context menu | have |
| A4 | Take in data: CSV, Open Exchange, another model, with review | Import ▾ (8 entries) | have |
| A5 | Give data out: CSV, Excel, Open Exchange | Export ▾, tree menu | have |

**B · Navigate and find**

| # | Use case | Where today (0.5.0) | State |
|---|---|---|---|
| B1 | Open a view and move between views | Tree, tabs, ▾ list, double-click on a reference | have |
| B2 | Find an element, relationship or view | Search field, Filter, Ctrl+F | have |
| B3 | Zoom, pan, fit, full screen | Toolbar, Ctrl+wheel, Space, F11 | have |
| B4 | See where an element is used and what it relates to | Properties (relations, in views), Analysis | have |
| B5 | Work on two views side by side | Tab ▾ and tab menu, dragging a tab | have |

**C · Draw**

| # | Use case | Where today (0.5.0) | State |
|---|---|---|---|
| C1 | Create a view and choose its viewpoint | Tree menu on Views; viewpoint in Properties | have |
| C2 | Create an element with its name | Palette (click, drag), tree New ▸ | have |
| C3 | Reuse an existing element on a view | Drag from the tree, copy and paste | have |
| C4 | Connect two elements with an allowed relationship | Connect (Magic Connector), Connect from Here… | have |
| C5 | Nest elements | Drag into a figure, question for the relationship | have |
| C6 | Move, resize, align, distribute, route lines | Mouse, arrow keys, Arrange ▾, Grid ▾ | have |
| C7 | Change looks: colours, fonts, figure, copy a format | Properties ▸ Appearance, Format Painter | have |
| C8 | Notes, groups, legend, images | Palette ▸ View, Properties | have |
| C9 | Delete from the view or from the model, and undo | Two toolbar buttons, Del, Shift+Del, Ctrl+Z | have |

**D · Describe and keep in order**

| # | Use case | Where today (0.5.0) | State |
|---|---|---|---|
| D1 | Edit name and documentation | F2, on the figure, Properties | have |
| D2 | Edit properties | Properties, one object at a time | part: 114, 115 |
| D3 | Use and manage specializations | Properties; manager only in context menus | part: 113 |
| D4 | Arrange the model tree: folders, moving, duplicates | Tree: drag, menu, keys | have |
| D5 | Change the type of elements or relationships | Context menu ▸ Change Type | have |
| D6 | Find and replace in names and properties | Ctrl+H, context menus | have |

**E · Check and analyse**

| # | Use case | Where today (0.5.0) | State |
|---|---|---|---|
| E1 | Validate the model and fix findings | Validator tab, context menus | part: 119 |
| E2 | Follow dependencies over several steps | Analysis, Visualiser | have |
| E3 | Explore the model as a graph, make a view from it | Visualiser tab, Generate View… | have |
| E4 | Ask with graph patterns or SQL, pass the table on | Query tab | have |
| E5 | Look up what an ArchiMate type means | Hints tab, palette tooltip | have |

**F · Versions**

| # | Use case | Where today (0.5.0) | State |
|---|---|---|---|
| F1 | See what changed in an object, set a value back | History tab | have |
| F2 | Compare two states | Compare tab, Import ▾ | have |
| F3 | Merge two versions | Import ▾ ▸ Merge Versions… | have |
| F4 | Keep, view and restore a release | Releases tab, context menus | part: 56b |

**G · Together**

| # | Use case | Where today (0.5.0) | State |
|---|---|---|---|
| G1 | Work on a shared model with others | Account ▾ ▸ Shared Models…, avatars | have |
| G2 | Share a model, set roles, make an invite link | Account ▾ ▸ Shared Models… ▸ Share… | have |
| G3 | Read a model without changing it | Same screen as for editors | weak |
| G4 | Comment on a view or an element | – | missing: 85 |

**H · Publish**

| # | Use case | Where today (0.5.0) | State |
|---|---|---|---|
| H1 | Take a view along: image, clipboard, print | Export ▾ ▸ View as Image…, Ctrl+Shift+C, Ctrl+P | have |
| H2 | A readable report or a page for others | – | missing: 135, 59b |

**I · Automate and operate**

| # | Use case | Where today (0.5.0) | State |
|---|---|---|---|
| I1 | Write and run a jArchi script | Scripts tab, Import ▾ | part: 120, 122 |
| I2 | Use the command line, REST API or MCP | Outside the interface; Access Tokens… | have |
| I3 | Manage users | Account ▾ ▸ Users… | have |
| I4 | Look after the server: status, backup, audit log | Account ▾ ▸ Server Status…, Audit Log…, notices | have |
| I5 | Settings, language, password, own data | Settings, header, Account ▾ | have |

Every feature belongs to one of these. The full list of features, each with its proof, is in the "Done" tables of `docs/backlog/`; the
comparison with Archi is `docs/architecture/parity-audit-2026-12-22.md`.

## 4. Who does what, and how often

Each cell is **frequency · importance**.

- Frequency: 5 many times a day, 4 daily, 3 weekly, 2 monthly, 1 rarely, – never.
- Importance: 3 cannot work without it, 2 would miss it, 1 nice to have.
- **Score** = the sum over the personas of weight × frequency × importance.

| # | Use case | Lead | Modeller | Analyst | Reader | Operator | Automator | Score |
|---|---|---|---|---|---|---|---|---|
| A1 | Open a model (file, recent, after a reload) | 4·3 | 4·3 | 3·2 | 3·2 | 1·1 | 2·2 | 77 |
| A2 | Save, or know that it is saved | 4·3 | 5·3 | 3·3 | – | – | 2·2 | 82 |
| A3 | Start a new model, empty or from a template | 1·2 | 2·2 | 1·2 | – | – | 1·1 | 19 |
| A4 | Take in data: CSV, Open Exchange, another model, with review | 2·3 | 2·2 | 1·1 | – | – | 3·3 | 34 |
| A5 | Give data out: CSV, Excel, Open Exchange | 2·2 | 2·2 | 1·1 | 1·1 | – | 3·3 | 31 |
| B1 | Open a view and move between views | 5·3 | 5·3 | 4·3 | 5·3 | – | 1·1 | 103 |
| B2 | Find an element, relationship or view | 5·3 | 5·3 | 4·3 | 4·3 | – | 2·2 | 103 |
| B3 | Zoom, pan, fit, full screen | 4·2 | 5·2 | 4·2 | 4·2 | – | – | 62 |
| B4 | See where an element is used and what it relates to | 4·3 | 4·3 | 3·2 | 4·3 | – | 2·2 | 82 |
| B5 | Work on two views side by side | 3·2 | 3·2 | 1·1 | 1·1 | – | – | 32 |
| C1 | Create a view and choose its viewpoint | 3·2 | 4·3 | 3·2 | – | – | 1·1 | 55 |
| C2 | Create an element with its name | 4·3 | 5·3 | 4·3 | – | – | 1·1 | 82 |
| C3 | Reuse an existing element on a view | 4·3 | 5·3 | 3·3 | – | – | – | 78 |
| C4 | Connect two elements with an allowed relationship | 4·3 | 5·3 | 4·3 | – | – | 1·1 | 82 |
| C5 | Nest elements | 3·2 | 4·3 | 3·2 | – | – | – | 54 |
| C6 | Move, resize, align, distribute, route lines | 3·2 | 5·3 | 4·2 | – | – | – | 65 |
| C7 | Change looks: colours, fonts, figure, copy a format | 2·1 | 3·2 | 3·1 | – | – | – | 25 |
| C8 | Notes, groups, legend, images | 2·1 | 3·2 | 3·2 | – | – | – | 28 |
| C9 | Delete from the view or from the model, and undo | 4·3 | 5·3 | 4·3 | – | – | 1·1 | 82 |
| D1 | Edit name and documentation | 4·3 | 5·3 | 4·3 | – | – | 2·2 | 85 |
| D2 | Edit properties | 4·3 | 4·3 | 3·2 | – | – | 3·3 | 75 |
| D3 | Use and manage specializations | 2·2 | 2·2 | 1·1 | – | – | 1·1 | 22 |
| D4 | Arrange the model tree: folders, moving, duplicates | 3·2 | 3·2 | 1·1 | – | – | 1·1 | 32 |
| D5 | Change the type of elements or relationships | 2·2 | 3·2 | 2·2 | – | – | – | 30 |
| D6 | Find and replace in names and properties | 2·2 | 2·1 | 1·1 | – | – | 2·1 | 17 |
| E1 | Validate the model and fix findings | 3·3 | 3·2 | 2·1 | – | – | 3·2 | 44 |
| E2 | Follow dependencies over several steps | 3·3 | 3·2 | 2·1 | 2·2 | – | 2·2 | 46 |
| E3 | Explore the model as a graph, make a view from it | 2·2 | 2·2 | 1·1 | 1·1 | – | 1·1 | 23 |
| E4 | Ask with graph patterns or SQL, pass the table on | 2·2 | 1·1 | – | – | – | 4·3 | 23 |
| E5 | Look up what an ArchiMate type means | 1·1 | 2·1 | 4·3 | 2·1 | – | – | 22 |
| F1 | See what changed in an object, set a value back | 2·2 | 2·1 | 1·1 | 1·1 | – | 1·1 | 17 |
| F2 | Compare two states | 3·3 | 2·1 | 1·1 | 1·1 | – | 2·2 | 30 |
| F3 | Merge two versions | 2·3 | 2·2 | – | – | – | 1·1 | 25 |
| F4 | Keep, view and restore a release | 2·3 | 1·1 | – | 2·2 | – | 1·1 | 20 |
| G1 | Work on a shared model with others | 3·3 | 4·3 | 3·2 | – | – | 1·1 | 61 |
| G2 | Share a model, set roles, make an invite link | 2·3 | 1·1 | – | – | 2·2 | – | 19 |
| G3 | Read a model without changing it | 1·1 | 1·1 | 1·1 | 4·3 | – | – | 18 |
| G4 | Comment on a view or an element | 3·2 | 3·2 | 3·2 | 3·3 | – | – | 45 |
| H1 | Take a view along: image, clipboard, print | 3·3 | 4·3 | 3·3 | 2·2 | – | 1·1 | 68 |
| H2 | A readable report or a page for others | 2·3 | 1·1 | 2·1 | 3·3 | – | 2·2 | 30 |
| I1 | Write and run a jArchi script | 1·1 | 1·1 | – | – | – | 4·3 | 17 |
| I2 | Use the command line, REST API or MCP | – | – | – | – | 1·1 | 4·3 | 13 |
| I3 | Manage users | – | – | – | – | 2·3 | – | 6 |
| I4 | Look after the server: status, backup, audit log | – | – | – | – | 3·3 | – | 9 |
| I5 | Settings, language, password, own data | 1·1 | 1·1 | 1·1 | 1·1 | 1·1 | 1·1 | 9 |

**The most important use cases of each persona:**

| Persona | In order |
|---|---|
| Lead | Open a view and move between views (B1), Find an element, relationship or view (B2), Open a model (A1), Save, or know that it is saved (A2), See where an element is used and what it relates to (B4), Create an element with its name (C2) |
| Modeller | Save, or know that it is saved (A2), Open a view and move between views (B1), Find an element, relationship or view (B2), Create an element with its name (C2), Reuse an existing element on a view (C3), Connect two elements with an allowed relationship (C4) |
| Analyst | Open a view and move between views (B1), Find an element, relationship or view (B2), Create an element with its name (C2), Connect two elements with an allowed relationship (C4), Delete from the view or from the model, and undo (C9), Edit name and documentation (D1) |
| Reader | Open a view and move between views (B1), Find an element, relationship or view (B2), See where an element is used and what it relates to (B4), Read a model without changing it (G3), Comment on a view or an element (G4), A readable report or a page for others (H2) |
| Operator | Look after the server (I4), Manage users (I3), Share a model, set roles, make an invite link (G2), Open a model (A1), Use the command line, REST API or MCP (I2), Settings, language, password, own data (I5) |
| Automator | Ask with graph patterns or SQL, pass the table on (E4), Write and run a jArchi script (I1), Use the command line, REST API or MCP (I2), Take in data (A4), Give data out (A5), Edit properties (D2) |

**What follows for the place of a function.** The borders are at 75 and 35 points.

| Tier | Use cases, by score |
|---|---|
| **1 Always in sight** | Open a view and move between views (B1, 103), Find an element, relationship or view (B2, 103), Edit name and documentation (D1, 85), Save, or know that it is saved (A2, 82), See where an element is used and what it relates to (B4, 82), Create an element with its name (C2, 82), Connect two elements with an allowed relationship (C4, 82), Delete from the view or from the model, and undo (C9, 82), Reuse an existing element on a view (C3, 78), Open a model (A1, 77), Edit properties (D2, 75) |
| **2 One step away** | Take a view along (H1, 68), Move, resize, align, distribute, route lines (C6, 65), Zoom, pan, fit, full screen (B3, 62), Work on a shared model with others (G1, 61), Create a view and choose its viewpoint (C1, 55), Nest elements (C5, 54), Follow dependencies over several steps (E2, 46), Comment on a view or an element (G4, 45), Validate the model and fix findings (E1, 44) |
| **3 Where one looks for it** | Take in data (A4, 34), Work on two views side by side (B5, 32), Arrange the model tree (D4, 32), Give data out (A5, 31), Change the type of elements or relationships (D5, 30), Compare two states (F2, 30), A readable report or a page for others (H2, 30), Notes, groups, legend, images (C8, 28), Change looks (C7, 25), Merge two versions (F3, 25), Explore the model as a graph, make a view from it (E3, 23), Ask with graph patterns or SQL, pass the table on (E4, 23), Use and manage specializations (D3, 22), Look up what an ArchiMate type means (E5, 22), Keep, view and restore a release (F4, 20), Start a new model, empty or from a template (A3, 19), Share a model, set roles, make an invite link (G2, 19), Read a model without changing it (G3, 18), Find and replace in names and properties (D6, 17), See what changed in an object, set a value back (F1, 17), Write and run a jArchi script (I1, 17), Use the command line, REST API or MCP (I2, 13), Look after the server (I4, 9), Settings, language, password, own data (I5, 9), Manage users (I3, 6) |

How to read it: a tier says how **near** a function has to be, not how good. Three use cases in tier 3 need care although few people do them:
reading without changing (G3) is the whole of Beam for the Reader; a new model (A3) is rare, but everybody's first minute; merging (F3) is rare, but
a mistake there is expensive. The eleven use cases of tier 1 and the next four stay the same fifteen if every persona gets the same weight.

## 5. The interface today

![Editing, in German, 1,440 × 900](images/ui-0.5-editing-de.png)

### 5.1 Areas

| Area | Content | Size | Can be changed |
|---|---|---|---|
| **Header** | Name and version; New, Open, Load sample, Recent ▾, Save, autosave text; Import ▾, Export ▾; Undo, Redo; language, settings; status line. In a shared model also connection status, avatars, account ▾ | 45 pixels, 67 to 79 when it wraps | no |
| **Model tree** (left) | Search, Filter, Expand All, Collapse All; folders, elements, relationships, views | 280 pixels wide | width |
| **View toolbar** | Select, Connect, Format Painter; Delete from view, Delete from model; zoom; Arrange ▾, Grid ▾ | 41 pixels, 73 to 75 when it wraps | no |
| **Editor** | Tabs for views and the Visualiser, side by side if wanted; a line for hints over the lower edge | the rest | split |
| **Panel** (bottom) | Nine tabs: Properties, Scripts, Hints, Analysis, Query, History, Compare, Releases, Validator | 240 pixels high | height |
| **Palette** (right) | View, then the element types by layer; all groups open | 196 pixels wide | width; hidden in full screen |

### 5.2 The view's share of the window

Measured in the running app with the sample model and one element selected.

| Window | English | German | What wraps |
|---|---|---|---|
| 1,920 × 1,080 | 48 % | 48 % | nothing |
| 1,440 × 900 | 38 % | 34 % | German: header and toolbar |
| 1,440 × 900, shared model | 36 % (nothing selected) | 33 % (nothing selected) | header in both, toolbar in German |
| 1,366 × 768 | 29 % | 27 % | toolbar in both, header in German |
| 1,200 × 800 | 27 % | 24 % | header and toolbar in both, tabs in German |

### 5.3 The panel's tabs belong to three different things

| About the selected object | About the whole model | A tool of its own |
|---|---|---|
| Properties, Hints, Analysis, History | Validator, Compare, Releases | Query, Scripts |

Properties shows up to 35 fields and buttons for an element in four columns: name, specialization and documentation; properties; model relations and
views; appearance. Documentation and appearance do not fit into 240 pixels and scroll.

### 5.4 Menus

| Menu | Entries | Height | Of these, the same 18 everywhere |
|---|---|---|---|
| Context menu of a figure | 35 | 972 pixels | yes |
| Context menu of an element in the tree | 30 | 833 | yes |
| Context menu of the empty view | 28 | 763 | yes |
| Anywhere else | 18 | 494 | yes |
| Import ▾ | 8 | 216 | – |
| Export ▾ | 4 | 112 | – |
| Arrange ▾ | 17 | 486 | – |

![The context menu of a figure, 1,440 × 900](images/ui-0.5-context-menu.png)

The 18 are Undo, Redo, Find, Find/Replace, Specializations Manager, Validate, Compare, Merge, New Release, New Model, New Model from Template, Open,
Save, Save As Template, Import, Export, Settings, About; in Chrome and Edge also Save As. **Five of them are
named nowhere else in the interface:** Find/Replace, Specializations Manager (Properties has a small "…" for it), New Model from Template, Save As
Template, and About.

### 5.5 Keys

| For | Keys |
|---|---|
| File | Ctrl+O, Ctrl+S, Ctrl+Shift+S, Ctrl+P |
| Edit | Ctrl+Z, Ctrl+Y or Ctrl+Shift+Z, Ctrl+C, X, V, Ctrl+Shift+V (Paste Special), Ctrl+Shift+C (copy as image), Ctrl+D (duplicate, in the tree), Ctrl+A, F2, Del, Shift+Del |
| Find | Ctrl+F, Ctrl+H |
| View | Ctrl+=, Ctrl+-, Ctrl+0, Ctrl+wheel, Space or middle button to pan, F11, Esc |
| Arrange | Arrow keys (Shift: by the grid), Alt+Shift+L, C, R, T, M, B, H, V, Ctrl+Shift+F and B |
| Tree | Arrows, Shift and Ctrl for several, Enter, Ctrl+Num *, Ctrl+Shift+Num / |

No key for: a new view, an element at the pointer (110), the next tab, a tab of the panel, a list of all commands.

### 5.6 What frequent tasks cost today

Done by a script in the running app, as a user would with the mouse; 1,440 × 900, English.

| Task | Clicks | Keys and texts |
|---|---|---|
| New model to the first empty view | 3, one of them right (New opens without a click) | name, Enter |
| Three elements with names | 6 | 3 names, 3 × Enter |
| Two relationships | 8 | – |
| Find an element and select it | 2 | 1 text |
| Add a property to an element | 2 | key, value, 2 × Tab |
| Save | 1, or Ctrl+S | – |
| Invite somebody by link, in the signed-in app | 5 and a choice of role (counted in the test of story 139) | – |

![A new model: the Visualiser is open; "ArchiMate View" is in a context menu](images/ui-0.5-new-view.png)

### 5.7 States and roles

| State | What it looks like |
|---|---|
| No model | An empty workbench with "Open an Archi model to start."; palette and the nine tabs are there ([picture](images/ui-0.5-start.png)) |
| New model | The Visualiser with its filter; "Select an element in the model tree…" |
| Shared, editor or owner | Status, avatars and account in the header |
| Shared, viewer | The same screen; only the tooltip of the status says "You can view this model but not change it." |
| Without a server | No account button |

### 5.8 Dialogs

More than 20 kinds of dialogs: small questions (delete, nesting, restore), forms (export, print, release, settings), and large workplaces (import
with a review, merge, release viewer, shared models, users, audit log). Most use one shared helper; the large ones and those of the server have
code of their own, and with it their own order and sizes (212).

## 6. Findings

Ordered by the score of the use cases they touch. "Kind": **V** visible in the measurements or the code, **J** a judgement.

| # | Finding | Touches | Kind | Story |
|---|---|---|---|---|
| F-1 | The frame takes more than half of a laptop's window; in German two bars wrap | all of B and C | V | 202, 203 |
| F-2 | The context menu of a figure is higher than a window of 900 pixels and does not scroll: Export, Settings and About cannot be reached there | C, D | V | **222** (bug) |
| F-3 | What belongs to the object comes first in a context menu, but half of it or more is the same 18 entries everywhere | C, D | V | 202 |
| F-4 | Search has one field about 150 pixels wide whose placeholder is cut off; its results take the place of the tree | B2 | V | 117, 202 |
| F-5 | Nine tabs side by side mix object, model and tools | B4, D, E, F | V | 203 |
| F-6 | Properties, the most used tab, has the least suitable shape: wide and low, for a form that is long | D1, D2, B4 | J | 203 |
| F-7 | Two large buttons for deleting in the toolbar, next to the drawing tools; both have keys and menu entries | C9 | J | 202 |
| F-8 | No button and no key for a new view | C1, A3 | V | 202, 204 |
| F-9 | A new model opens the Visualiser, a tool for models with content | A3 | V | 204 |
| F-10 | Viewers see every editing tool, and can use them: in a test with a simulated server, Delete from view took the figure off the viewer's screen without a word. What a real server's refusal then looks like was not tried | G3 | V | **223** |
| F-11 | Sharing the open model is behind Account ▾ and a list | G2, G1 | V | 202 |
| F-12 | Compare and Merge are under Import ▾, though Compare imports nothing; releases are in a tab; all three are also in every context menu | F2, F3, F4 | V | 203, 212 |
| F-13 | Five commands of the whole app are in context menus only | D3, D6, A3 | V | 202 |
| F-14 | Query, Scripts and Compare need room and share 240 pixels | E4, I1, F2 | J | 203 |
| F-15 | The palette has all groups open: 72 buttons, headings included, about a third visible on a laptop | C2 | V | 113, 205 |
| F-16 | Language and Load sample stand in the header all the time, for something done once | – | J | 202, 204 |
| F-17 | In the German interface Properties shows the English word "default" beside the button "Standard" | C7 | V | 205 |

**What works and should stay:** the tree, view and palette where people from Archi expect them; tools that go back to Select; only allowed
relationships are offered; names are typed on the figure; tabs and split views; everything can be undone; autosave.

## 7. What the concept has to do

Requirements, not solutions. Each design is checked against them.

1. **Near what is frequent.** Tier 1 is in sight without a menu; tier 2 one click or one key away; tier 3 has one place that can be guessed.
2. **Room for the view.** At 1,440 × 900, in German, with one element selected and its properties shown, the view has at least 50 % of the window (today 34 %).
   Nothing wraps at 1,200 pixels (story 202).
3. **Known to people from Archi.** Tree left, palette beside the view, a properties area, Archi's keys and Archi's names for things. Where Beam differs, there
   is a reason.
4. **Three kinds of things, three places:** the selected object, the whole model, a tool with its own space.
5. **One command, one definition.** The same name, key and condition wherever it appears. A list of all commands that can be searched
   makes the rest findable without putting it on the screen.
6. **The screen fits the role.** Viewers see reading, searching and, later, commenting (85).
7. **A way in.** Without a model: open, new, recent, shared, sample. A new model leads to its first view.
8. **Room for what is coming:** comments (85), branches (0.7.0), several models (53), an outline (118), a dark theme (130).
9. **For everybody:** reachable by keyboard, contrast AA (83), usable in narrow windows (163).
10. **Not slower.** No task in 5.6 costs more than today.

**Questions each design has to answer:** where properties go (right, bottom, or movable) and what then happens to the palette; what the
header keeps; where "the whole model" lives; how large tools open (as tabs beside the views, like the Visualiser today?); what a viewer
sees.

**Three directions that could be drawn,** to have something to choose from:

| | Idea | For it | Against it |
|---|---|---|---|
| A | **Archi, tidied:** the same areas; fewer tabs below, grouped; a short header with a menu | Least to relearn, smallest steps | The view gains least; properties stay low and wide |
| B | **Properties on the right:** palette narrow beside the view, properties high on the right, the lower panel only when a tool needs it | Most room for the view, a fitting shape for the form | The palette moves; narrow windows need care |
| C | **Workspaces:** Model, Analyse, Versions, each with its own arrangement | Clear order, space for what is coming | Modes cost clicks; furthest from Archi |

On paper, **B fits the primary persona and requirement 2 best**, and it can be reached in steps. That is a judgement before anything was drawn.

## 8. Migration

### 8.1 Rules

- One area at a time, each step in `main` and usable, in the order below. No switch between an old and a new interface.
- **A command never disappears.** It may move; before a step is merged, the list of commands (8.2) shows its new place.
- Keys stay. New ones are added; none gets a new meaning.
- Saved settings survive: sizes, open tabs, language, grid, presets. A changed structure is migrated when it is read (`beamFormat`).
- Each step has its line in the changelog, and "Where did it go?" in the release notes.
- The tests find areas by their ids (the tree in 40 of 60 spec files, Properties in 36, menus in 33). Ids stay where the thing stays the same; what moves gets a helper in the
  tests first, so that a move changes one place.

### 8.2 Where the commands go

| Today | Commands | Tier | To decide in the design |
|---|---|---|---|
| Header | Save and its state, Undo, Redo | 1 | stay in sight |
| Header | Open, Recent, New | 1, 3 | start page and one menu for files |
| Header | Import ▾, Export ▾ | 3 | the menu for files; Compare and Merge leave Import |
| Header | Load sample, language | – | start page; settings |
| Header, account ▾ | Share, people | 2 | visible beside the model's name in a shared model |
| Toolbar | Select, Connect, zoom | 1, 2 | stay near the view |
| Toolbar | Delete from view, Delete from model | 1 | keys and context menu, or one button |
| Toolbar | Arrange ▾, Grid ▾, Format Painter | 2, 3 | with the selection, or a menu |
| Panel | Properties | 1 | its own place |
| Panel | Analysis, History, Hints | 2, 3 | with the selected object |
| Panel | Validator, Compare, Releases | 2, 3 | with the whole model |
| Panel | Query, Scripts | 3 | as tools with enough room |
| Context menus only | New Model from Template, Save As Template, Find/Replace, Specializations Manager, About | 3 | one place in a menu; out of the context menus |
| Tree menu only | New view | 2 | a button and a key |

### 8.3 Steps

| Step | What | Stories | Done when |
|---|---|---|---|
| **0 Safe ground** | The context menu stays in the window; this analysis corrected by the user; two or three designs; the user's choice | 222, 201 | the choice is in `docs/DECISIONS.md` |
| **1 Foundation** | One definition for each command, used by header, menus and keys; colours, sizes and parts as variables | 205, first part | nothing looks different, all tests pass |
| **2 Header, toolbar, menus** | By tier; short context menus; new view as a button and a key; a list of all commands | 202 | nothing wraps at 1,200 pixels in German; every command found |
| **3 Panel and properties** | Object, model and tools apart; properties in their new place | 203 | the view has 50 % at 1,440 × 900 |
| **4 Start and roles** | Start page; a new model leads to its first view; the screen for viewers | 204, 223 | somebody new draws two connected elements in five minutes, three people tried |
| **5 Dialogs and the rest** | Same steps in the same place; narrow windows; accessibility | 212, 163, 83, 205 | keyboard and contrast checked |

Steps 2 and 3 change habits most. They can ship as 0.6.0 together with 4, so that users relearn once; step 5 may follow in parts.

### 8.4 What could go wrong

| Risk | Answer |
|---|---|
| People from Archi do not find things | The list of all commands; names and keys as in Archi; "Where did it go?" in the notes; two of them try each step |
| A step takes the room the next one needs | The design covers all areas before step 2 begins, also comments and branches |
| `main.ts` (4,000 lines) holds header, menus and keys | Step 1 takes the commands out first; it helps story 55 |
| German does not fit | Every screen is drawn and tested in German first |
| The estimates in chapter 4 are wrong | The user corrects them now; three to five short conversations with real users before step 2 |

### 8.5 Measuring success

| Measure | 0.5.0 | Target for 0.6.0 |
|---|---|---|
| The view's share, 1,440 × 900, German, one element selected | 34 % | 50 % |
| Rows in header and toolbar at 1,200 pixels, German | 2 and 2 | 1 and 1 |
| Entries in the context menu of a figure | 35 | 20 or fewer |
| Tabs in one row in the panel | 9 | 5 or fewer |
| Clicks from a new model to the first view | 3, one of them right | 1 or 0 |
| Commands of the whole app in context menus only | 5 | 0 |
| Clicks for the other tasks in 5.6 | see there | not more |

## 9. Open questions

1. Are the personas and the numbers in chapter 4 right? Which use case is too high or too low?
2. May the palette move or become narrower, or is its place on the right fixed for people from Archi?
3. Should viewers comment in 0.6.0 already (85), or is a clean screen for reading enough?
4. How important are tablets and narrow windows for readers?
5. Who could try the designs: two people from Archi and one who is new?
