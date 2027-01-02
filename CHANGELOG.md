# Changelog

All notable changes to Beam. The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and Beam uses [Semantic Versioning](https://semver.org/) in its pre-1.0 form `0.MINOR.PATCH`:

- **MINOR** goes up for new features and for any change to a file format Beam writes besides the Archi
  file (templates, history, settings); see "Format versions" in `docs/DECISIONS.md`.
- **PATCH** goes up for fixes that change no feature and no format.
- The `.archimate` file keeps Archi's own format and `version` attribute; Archi compatibility comes first.

One version number for the whole project: `Cargo.toml` (workspace) and `web/package.json` must agree, and
this file must have a section for it (`crates/archimate-core/tests/version.rs` checks both). Each version
starts with one or two sentences saying what it is about.

## [Unreleased]

## [0.5.1] - 2027-01-02

Fixes for 0.5.0, and the new name Beam EA.

### Changed
- **The name is now Beam EA**, so that Beam can be told apart from other software of that name: in the app's header, tab title and
  sign-in page, on the website and in the README. **About Beam EA** also says that ArchiMate is a trademark of The Open Group.
  The programs are still called `beam` and `beam-server`.
- **The repository is now `mapmyenterprise/beam-ea`** and the website <https://mapmyenterprise.github.io/beam-ea/>. GitHub forwards
  the repository's old address, also for `git`; bookmarks of the website need the new one.

### Fixed
- In a low window, or with a tall panel at the bottom, the view lay over the tabs below it (Properties, Scripts, …) and they could not
  be clicked. The view now ends at its area, and the panel gives way when there is little room.
- Keys no longer reach the model behind an open dialog. Delete could remove the selected figures unseen when the dialog's focused button
  had just gone or was switched off, as Merge is while it works.
- Merge Versions ends also when others change the shared model all the time: after three attempts Beam says so, and nothing is merged.
  Cancel and Esc work while it merges.
- Merge and Save… says so when another merge is open already, instead of doing nothing.
- Server: the names for live events are read beside the other work and once for all listeners, and a page of `/transactions` reads
  the history once instead of twice.

## [0.5.0] - 2026-12-25

Beam saves into the file you opened and merges two versions of a model in the browser. The Beam server is ready for daily use: it
backs itself up, keeps an audit log, and opens shared models to other programs and to language models.

### Added
- **Save writes into the file you opened**, in Chrome and Edge: no more downloads to move to the right place, so a model in a Git
  folder can be saved there and committed with any Git program. **Save As…** (Export ▾, the context menu, Ctrl+Shift+S) asks for
  another file. The browser asks once whether Beam may write. In Firefox and Safari, and for shared models, Save stays a download.
- **Nobody's work is overwritten:** if the file was changed since Beam read or wrote it, for example by a `git pull`, Beam says so
  before it writes. It can merge both versions and save the result, save to another file, or overwrite after a question.
- **Merge two versions of a model in the browser:** Import ▾, **Merge Versions…**. Two people worked on copies of one model: open one,
  pick the other and the state both began with (a file, a release, or the model as you opened it). Beam brings in what only one of
  them changed and asks about the rest: before, here, there, for each question, an object, a kind or everywhere. Objects both added
  can be made one. The merge is one undo step, also in a shared model that others change meanwhile.
- **Merge two versions of a model:** `beam merge3 <base> <ours> <theirs>` brings together what two people did to one
  `.archimate` file, object by object and field by field. What both changed differently is listed as a conflict that can be decided;
  the result is always a whole, valid model. Git can use it for its own merges: the setup is in `docs/cli.md`.
- **A REST API for other programs** on the Beam server, `/api/v1`, for a nightly export, a report or a check in a pipeline. It
  reads: the models, elements, relationships and views with search and filters, one object with everything about it, a view, what
  changed since a version, and the whole model as an `.archimate`, Open Exchange or CSV file. The guide with examples is
  `docs/api.md`; the server describes the API at `/api/v1/openapi.json`.
- **Other programs can change shared models**, as safely as a person in the browser: `POST /api/v1/models/{model}/transactions`
  takes a list of commands and carries out all of them or none, as one entry in the history with your name on it. Whoever has the
  model open sees it at once. A repeated request changes nothing twice, also after a restart of the server; a dry run shows what
  would change and what the validator says about it; with a version, the change only happens if nobody else was faster.
- **Programs hear of changes as they happen:** `GET /api/v1/models/{model}/events` sends every change of a shared model as a
  server-sent event, after what was missed since the last connection. It ends at once when the token, the account or the role is
  taken away. `docs/api.md` has a small program that follows a model.
- **Programs notice that a backup was restored:** the answers of the API have a `position` next to the version; sent as `since` it
  is refused when the history is another one now, also when the model has reached the same version again.
- The description of the API for machines is attached to every release (`beam-openapi-X.Y.Z.json`).
- **Language models can work on shared models:** the Beam server speaks the Model Context Protocol at `/mcp`. Connect Claude Code,
  Claude, VS Code or another client with an access token, and ask about the models you can open or have them changed: a change is
  proposed first, and made only when you agree, as one entry in the history that everyone sees at once and you can undo. If others
  changed the same things meanwhile, nothing is overwritten. With a token that only reads, nothing can be changed. What the language
  model reads goes to its provider; an administrator can switch this off (`mcp = false`). See `docs/mcp.md`.
- **Access Tokens…** in the account menu: make and revoke the tokens such programs use. A token has a name and an expiry, and
  never sees more than you do. It only reads, unless you choose **Read and change models**.
- **Undo Whole Change** in the History tab of a shared model takes back an import, a merge, a script run or a change by a program of
  yours, all of it and not only for the object you look at, also when other changes came after it.
- **Backups of the server.** It backs itself up every night while people work (`docker-compose.yml` turns this on; otherwise
  `backup_dir`): the whole database, and every model as an `.archimate` file with its history, which Archi opens without Beam.
  Every backup is read back and checked before older ones are deleted; 30 daily and 12 monthly ones are kept.
  `beam-server backup`, `backups`, `verify-backup` and `restore` do it by hand; a restore never overwrites a database that is in
  use, and moves an older one aside instead of deleting it. Restoring, encrypted copies elsewhere and continuous replication with
  Litestream (optional): `docs/operations/server.md`, "Backup and restore". Browser tabs that were open meanwhile show the
  restored model by themselves.
- **An audit log of the server** for administrators, **Audit Log…** in the account menu: who signed in, changed accounts, roles, invite
  links and access tokens, downloaded or exported a model, and every backup and restore. With filters and an export as CSV. It is
  kept for a year (`audit_keep_days`), holds ids instead of names, and no addresses or secrets.
- **A warning when backups fall behind:** administrators see it in the app when the last backup of the server failed or the last good
  one is older than two days. **Server Status…** in the account menu has the reason and what to do.
- **Metrics for Prometheus** (`metrics_listen`, off by default, on an address of their own): changes and refusals, time to store,
  requests, sign-ins, backups, disk space. Example alert rules are in `docs/operations/server.md`, "Watching the server".
- **Export My Data** in the account menu: what the server has about you as a JSON file. Administrators can make it for
  a user under **Users…**; both are in the audit log. It has no secrets and no contents of models.
- **A guide to personal data on a server** for whoever runs one, `docs/operations/privacy.md`: what is stored where and for how long, and
  what to do when somebody wants to see their data or be deleted.

### Security
- **A Content Security Policy.** The browser runs only the scripts Beam itself consists of and connects to no other server, also when
  Beam comes from a plain web server.
- **Images** in a model are recognised by their content, not by their name; what is no image is not shown, and not taken when you
  choose one. SVG images stay, and are pictures only.
- Server: stricter counting of sign-in attempts. All answers carry headers that keep other sites from
  framing or embedding them. What is protected against whom, and what is open: `docs/architecture/threat-model.md`.

### Changed
- Restoring a backup does not bring back users who were deleted after it was made, unless you say `--with-deleted-users`. Deleting a
  user now also removes the invite links they made and leaves no trace of the name in the free space of the database.
- `docker-compose.yml` limits the size of the logs; `deploy/journald.compose.yml` gives them to the journal of the machine, which can
  delete them by age. The server's log no longer has user names.
- A new password, also one set by an administrator, ends your access tokens along with your other sessions.
- Server: the storage gets a new format with the first start (schema 5 of `beam.db`, format 4 of `store.json`). The old one is
  backed up first, as always; an older server refuses the new one.
- The server's log no longer has what was typed as the user name of a failed sign-in: sometimes that is the password.
- A second server on the same data folder stops with a message instead of starting (a server built with SQLite).
- Server: a model may have at most 256 MB, unpacked and with its images (`max_model_bytes`). A larger file is refused with the limit
  in the message; a shared model that has grown to it takes only changes that make it smaller. A user may have 50 windows with shared
  models open (`max_connections_per_user`).
- If your web server sends a Content Security Policy or `X-Frame-Options` of its own for the web app, take it out for
  `script-sandbox.html`, or scripts do not start.

### Fixed
- Why a change is refused, and what a tool waits for, can be read at every window width: the text is shown as a whole over the lower
  edge of the view instead of being cut off in the toolbar. It stays until you do something else; screen readers tell it.
- SVG images of a model are in exported pictures, SVG and PDF files and prints, too.
- After a server's database was put back to an earlier state, a browser tab that had been ahead of it could go on with a model
  that nobody else had, once others had made enough changes.
- An undo made while offline was dropped without a word when the server no longer had the change in its history; now a
  notice says so.

## [0.4.1] - 2026-12-25

A security release: a jArchi script from someone else could act as you, and sign-ins could exhaust a server's memory. It also
fixes connections that were missing in the saved file.

### Security
- jArchi scripts run in a sandbox. They work on the model as before and reach nothing else: no network, no server, nothing the
  browser keeps. Before, a script you ran could act on the Beam server as you, read the models kept in the browser and send data
  elsewhere. A script that used the browser's own `fetch` no longer can; jArchi has no such function.
- Beam server: only a few passwords are checked at the same time, the others wait; any number of sign-ins at once could exhaust the
  memory. Tries sent at the same time count towards the limit of wrong passwords, an IPv6 network counts as one address, and
  requests other than a model file are limited to 64 KB.

### Fixed
- **Connections could be missing in the saved file** when a relationship came to start at itself, directly or over others. That could
  happen where a view shows one relationship twice and an end of it was dragged onto the other one or onto a relationship that
  starts at it, or by an undo in a shared model. Beam now says that this is not possible. A model that has such a circle, in a
  working copy or on a server, keeps all its connections, also in the file; the view shows them, and giving one of them another
  end resolves the circle.
- In a shared model, a connection that came back with an undo could belong to a figure it no longer starts at.
- A connection behind more than 64 others, each starting at the one before, was missing in the saved file.

## [0.4.0] - 2026-12-24

Beam answers questions about a model (graph queries and SQL), compares versions, checks imports with you before they go in, and
keeps releases of a model. The new program `beam` does this on the command line and gives language models access over MCP. Large
models respond at once.

### Added
- **Graph queries**, in the new tab **Query**: ask the model with patterns such as
  `MATCH (a:ApplicationComponent) WHERE NOT (a)--() RETURN a`, a part of the query language openCypher that Neo4j and
  others use. The result is a table whose concepts can be clicked, selected on the view, shown in the Visualiser, copied and
  exported as CSV; mistakes are shown in their place; queries can be saved under a name in the browser. The language, with
  examples: `docs/query-language.md`.
- **SQL**, the second language of the **Query** tab: ask the model as tables, the same as in the CSV and Excel export, with
  joins, grouping, `WITH` and window functions. An id in the result is a link to its element, relationship or view; mistakes
  are shown in their place; a long query can be stopped and never holds up the page. SQL only reads the model, and runs
  in the browser: it is loaded with the first query. The tables, with examples: `docs/sql.md`.
- The result of a query, in either language, can be saved as an Excel workbook (**Export Excel…**).
- **Compare**, a new tab: what is different between the open model and a file (**Compare with File…**, also under Import), or
  since the model was opened or last saved; **Compare with Now** in the History tab does it for any version. The changes are
  listed by folder and view as added, removed, changed or moved, with every field before and after; changes of the layout can be
  hidden, and the list can be exported as CSV. **Views Side by Side** shows a changed view before and now with the differences
  marked. Comparing never changes the model.
- **Import with a review**: CSV files, another model and, new, an **Open Exchange File into this Model** show first what they
  would change, field by field, and nothing changes until **Apply**. Changes can be left out one by one, by field, by
  folder or by kind; what cannot come in without them is named. Objects can also be matched by type and name or by a
  property such as the id in another tool, and similar names are suggested. What does not fit is listed with what
  happens to it. **Import as Archi Does** imports at once, as before.
- If the model changed while an import was looked at, for example by others in a shared model, Beam plans it again,
  keeps the decisions and asks again where the change is another one now.
- **Releases**, a new tab: keep the model as it is now under a name and version, for example "Target 2027 1.0", with a
  status (draft, approved, retired) and notes, and go on working. A release can be looked at, compared with now, exported as an
  `.archimate` file, and restored in one step that Undo takes back. Its content never changes, and every status keeps its date.
  Releases are kept in this browser only: export the ones that matter. Shared models do not have releases yet.
- **`beam` on the command line**: check a model as Archi's Validator does, export CSV, Excel and Open Exchange files, convert
  between the formats, run graph queries, compare two models and merge one into another, with exit codes for pipelines and
  `--json`. Archi's own options for these (`--loadModel`, `--csv.export`, …) work, too. Guide: `docs/cli.md`.
- Ready-made programs of `beam` for Linux, Windows and macOS (Apple silicon) with each release, with checksums. They are not
  signed yet.
- **`beam mcp`** gives language models such as Claude access to one model file over the Model Context Protocol: they can explore,
  query and validate it, and propose changes. Nothing changes until a proposal is committed; the file is then saved with a
  backup, and never over a change made by someone else. `--read-only` leaves the changing out. Guide: `docs/mcp.md`.
- **Edit as Query** in the Analysis tab writes the analysis by depth as a query, to change it.
- Scripts can ask the same questions: `beam.query("…")`, which is Beam's own and not part of jArchi.
- Connections are drawn as in Archi: rounded at bendpoints, with a small arc where one crosses another, on the canvas and
  in exported images. Settings ▸ Canvas switches both off.
- Connection labels can sit at the source, in the middle or at the target, and a middle label beside the line, as in Archi
  (Properties ▸ Appearance). Files from Archi show them where Archi does; before, every label was in the middle.
- Plain connections: solid, dashed or dotted lines and filled, hollow or open arrowheads at both ends, as in Archi.
  Before, they were all drawn as solid lines without arrows.
- View references show the icon of the view they refer to, as in Archi. A double-click opens the view (also **Open View** in
  the context menu), and Properties shows the view's name, documentation and properties.
- Images on figures: choose an image of the model or a file for an element, a group, a note, a view reference or an image
  object, its position, and whether an element shows its own image or that of its specialization (Properties ▸ Appearance).
- **Show icon**: the type icon of an element shows if there is no image (as before), always or never.
- Imports (CSV, another model) and script runs work in shared models: one change that everyone sees and that its user can
  undo and redo. What needs something another user deleted meanwhile is left out, and a message says how many objects. An
  import larger than the server takes is refused before it changes anything.

### Changed
- An import leaves out relationships that ArchiMate does not allow and what refers to something missing, and says so,
  instead of importing them or ending with an error; **Import as Archi Does** works as before.
- The undo step and the history name the imported file ("Import CSV: rows.csv").
- A script no longer overwrites what was edited while it ran: only its own changes go into the model.
- In large models the page no longer stands still for seconds when a script ends: with 50,000 elements a small change
  goes in at once, and 10,000 new elements take about a tenth of a second (before: 2 to 4 seconds for any change).
- Beam server: `max_message_bytes` is 8 MB by default (before: 1 MB), so that imports fit; a large message counts as
  several commands of `submits_per_second`.
- Large models respond at once. With 50,000 elements and 50,000 relationships a model opens in about 2 seconds (before: 11),
  and selecting, renaming and moving take less than a tenth of a second (before: 1 to 7 seconds).
- In the model tree, folders with more than 1,000 entries start closed when a model is opened. Small models look and
  work as before.
- A search with very many hits no longer stops the page.
- In large models the Navigator, the analysis by depth and small Visualiser graphs appear at once, and the validator takes
  seconds instead of minutes.

### Fixed
- Long messages in the script console wrap instead of being cut off.
- **Damaged files** in which two objects have the same id, or one has none, could stop editing ("Internal error"). Beam now
  gives these objects ids of their own when it reads the file and lists them, when a file is opened or imported, for
  uploads to a server, the command `beam` and MCP. Nothing is removed, and the file changes only when you save.
- A release of such a model can be restored; it was refused before.
- **Show View as It Was** cut off the images of figures that were elsewhere then.
- Space presses the focused button everywhere, also while a model is open; Enter in a dialog's text field confirms the dialog
  instead of cancelling it.
- In a shared model, a single change too large for the server (a big image) is taken back with a message; it broke the
  connection again and again.
- A relationship set to start or end on itself no longer leaves a connection in its views that is missing in the saved file.
- In a shared model, undoing a change to a property no longer undoes what others changed in the same object's other
  properties.
- Renaming a view reference renames its view, as in Archi. Before, the name was stored on the reference, where nothing
  shows it. References to sketches and canvases show their names.
- Left-aligned text in a figure with an icon uses the full width, as in Archi; it wrapped too early.
- **Model into this Model** also reads models saved with images (archives) and brings the images along, also in shared models.
- Importing large models and CSV files takes seconds; with tens of thousands of objects it did not end.
- A CSV row that gives a relationship in a sub-folder another source or target left it without both.
- An import no longer leaves connections behind that hang on a connection it removed, and no longer uses the id of a figure
  twice when the imported view is new and its figures are on another view already.
- Images on groups, notes and view references were not drawn. All images are where Archi draws them, under the outline.
- The label of a connection with bendpoints is in the middle of the middle segment, as in Archi, not halfway along the
  line. A label of several lines is drawn on several lines.

## [0.3.2] - 2026-12-24

A security release: a crafted model file could run code in the page. It also fixes a crash of the CSV import and files that
Archi could not open.

### Security
- A crafted file could run code in the page through a colour that is none. Only colours are taken as colours now; anything
  else is drawn in the default colour, as in Archi.
- Beam server: crafted commands from someone who may edit a model (attribute names, pasted figures, image paths, endless
  nesting) are refused; they could break the saved file or stop the model on the server.
- Files with endless nesting, or archives that unpack to more than 1 GB, are refused with a message.

### Fixed
- Importing a CSV file without all its columns shows a message; it stopped editing with an internal error.
- Invisible control characters in a text (they can come with text pasted from other programs) are no longer written to the
  file; Archi could not open it.

## [0.3.1] - 2026-12-23

Fixes for the first public release: Beam is usable in narrow windows, and the documented server install works on
Linux.

### Added
- A website, <https://mapmyenterprise.github.io/beam-ea/>, in English and German: what Beam does, what it needs, the first
  steps, and the web app of the latest release to try in the browser.

### Fixed
- In narrow windows the header and the view toolbar were cut off: account menu, language and settings could not be
  reached. Both now wrap onto further rows, and the status text keeps its place.
- The server guide made the administrator's password file readable for its owner only (`chmod 600`), so the container,
  which runs as its own user, could not read it on Linux. The folder is protected instead.

## [0.3.0] - 2026-12-23

The MVP: Beam works like Archi for everyday modelling, and several people can edit one model at the same time
with the new Beam server. The first public release.

### Added
- Autosave: the open model is kept in the browser a second or two after each change. A reload, a language switch or a
  crashed tab brings it back with its open views, undo and redo; unsaved changes left in a closed tab are offered at
  the next start. **Recent ▾** lists the models kept in this browser (Clear List removes them). Two tabs never write the
  same copy; a full browser storage stops autosave with a message, and the model can still be saved.
- History per object: the **History** tab lists who changed the selected element, relationship, view, folder or the
  model, when, and what, field by field with the value before and after. **Restore** sets a value back (one undo step);
  a view also lists the changes to its figures and connections and can be shown as it was after any change. The history
  survives a reload with the working copy, and **Save History…** saves it next to the model as JSON (`beamFormat` 1).
  The list scrolls under its head and can be filtered by kind of change (structure, text, properties, layout), with or
  without undo steps, and searched by value.
- Shared models in the browser (with a Beam server): sign in, then **Shared Models…** in the account menu lists the
  models you may open, uploads an `.archimate` file or the open model as a new shared model, and downloads a model's
  current file. A shared model opens at `/m/<id>`; everyone on it edits the same model at the same time. The header
  shows the connection (**Synced**, **Syncing…**, **Offline** with the changes waiting, **Retry now**) and the window
  title shows it instead of "unsaved"; a lost connection is made again by itself and the waiting changes are sent. When
  one of your changes cannot be kept because of someone else's, a notice says so ("Your move of 'Order' was discarded:
  deleted by Anna"). Without a server Beam works exactly as before and sends no request to one.
- Presence on shared models: avatars of the people on the model in the header (a click goes to their view), coloured
  outlines with their names on what they selected, a live preview of what they are dragging, their pointers on the same
  view (your own can be hidden in the account menu), and a dot next to the views they have open in the model tree.
- Accounts on the Beam server: **Change Password…** in the account menu (current password and the new one twice;
  a wrong password, the length rule and too many tries are said in words; your other sessions end). Administrators
  also get **Users…**: a table of the accounts (user name, display name, admin, last sign-in, state) to create a
  user with an initial password, reset a password, disable or enable, grant or revoke admin and delete (an app dialog
  first: the history stays as "Former user #n"). The only administrator cannot give up the role.
- Sharing shared models: owners get **Share…** in the list of shared models. It shows who has which role (change the
  role, remove, add by user name) and makes invite links (role editor or viewer, 1 to 365 days, default 7; for one person
  or for anyone until it expires). The full link is shown once with a Copy button; open links list their role, expiry,
  uses and maker and can be revoked. Opening `/m/<id>#invite=<token>` asks for sign-in if needed, grants the role,
  removes the token from the address and opens the model; a revoked, expired or used link says so. The token is
  never logged or stored in the browser and goes only to the one request that accepts it.
- Model tree like Archi's: rows sorted as Archi sorts them (folders first, then alphabetically, with Java's
  collation rules), relationships shown as "name (source - target)" with the default name when unnamed, unnamed
  elements by their type, and concepts that no view shows in italics, updated as views change.
- Model tree: select several rows with Ctrl+click and Shift+click (or Shift+arrows); drag them onto a folder, or
  Cut (Ctrl+X) and Paste (Ctrl+V) them onto a folder, in one undo step; Delete takes them all. Keys: arrows,
  Left/Right on folders, Home/End, Ctrl+A, Enter opens a view.
- Change Type (Archi's "Set Concept Type") in the menus of the canvas and the model tree, for one or several elements or
  relationships, in one undo step: name, documentation, properties, figures and relationships are kept, the
  specialization is not. Relationships offer only the types Archi allows. Relationships an element's new type makes
  invalid become Associations, after a question that names them; Settings > Canvas can note their old type.
- Names are edited in place, as in Archi: click the label of a selected figure or connection, double-click it, or press
  F2 (also in the model tree). Enter or a click elsewhere commits, Esc cancels; notes take several lines and commit with
  Ctrl+Enter. New figures and new objects in the tree open with their name in editing (Settings > Canvas switches it off
  for figures). A double-click beside the text goes to the properties.
- Beam server (`beam-server`, one Docker container): serves the web app, keeps shared models and lets several people
  edit one model at the same time over a WebSocket; every change is checked by the same core as in the browser, stored
  before it is confirmed, and reaches the others at once. Undo takes back only your own changes, also after a restart
  of the server. Sign-in with local accounts (created by the administrator),
  roles owner / editor / viewer per model, upload of an `.archimate` file as a shared model and download of the current
  file, which Archi opens. SQLite storage with snapshots; `docs/operations/server.md` explains install and upgrade.
- Beam server, accounts: administrators reset passwords, disable, enable or delete accounts, grant and revoke
  administrator rights and see the last sign-in (REST; the page follows). A deleted user's changes stay in the history
  as "Former user #n". The server keeps at least one administrator.
- Beam server: users change their own password; their other sessions and open connections end. Signing out closes the
  connections of that session.
- Beam server, invite links: an owner makes a link to a model for the role editor or viewer, valid 7 days unless chosen
  otherwise, for one user or for anyone until it expires, and can revoke it. Only a hash of the link's token is stored.
- History: restoring never rewrites it. A restore is a change of its own ("Restore Name") that names the version it
  sets back, and that change shows "restored in version N", linked to it. The newest change of a field is restored at
  once; an older one first lists the later changes it would overwrite ("This overwrites 11 later changes to Name") and
  asks. A single value of a change to several objects (Arrange, a script run, an import) is not restored alone, and
  "created" is never reverted from the history. The saved history (`beamFormat` 1) gains the `restore` command and the
  optional field `restores`.
- Magic Connector, as in Archi: the Connect tool from an element to empty space (or into a Group) offers the
  relationships the element may start, each with the element types it may lead to, grouped by layer; one pick creates
  the new element, the relationship and both figures in one undo step. Ctrl lists the elements first. Between two
  elements the menu also offers the other direction ("Has Assigned", "Realized by", …). A drag from the source to the
  target works as well as two clicks.
- Format Painter, as in Archi: pick up the look of a figure or connection (fill, line, font, text position and
  alignment, opacity, gradient, icon, …) and click other figures or connections to give them the same, one undo step
  each. It stays active until another tool; a double-click on it or on empty canvas empties it.
- Manhattan connection router per view, as in Archi: **Connection Router ▸ Manhattan** in the canvas context menu draws
  every connection of the view in horizontal and vertical lines, routed exactly as Archi routes them; saved in the file
  as Archi saves it.
- Dropping from the model tree works as in Archi: several items at once in Archi's grid, with the connections to what
  the view already shows (none while Ctrl is held); a relationship brings its missing ends; a view becomes a view
  reference; into an element, Beam asks for the relationships as before. One undo step "Add Elements".
- Connecting two elements that already have a relationship of the chosen type offers to show that one instead of
  creating another, as in Archi.
- **Paste Special** (Ctrl+Shift+V), as in Archi: shows the copied elements again on the view instead of making copies.
- **Select Objects of Same Type** in the canvas context menu, as in Archi.
- **Copy as Image to Clipboard** (Ctrl+Shift+C) for a view and for the Visualiser's graph, as in Archi.
- **Print…** (Ctrl+P): the view on one page, fitted to the page's width or height, or tiled at its actual size, as
  Archi's print modes; with paper size and orientation. From the print dialog also as a PDF.
- **Full Screen** (F11): the view with its toolbar and the palette alone; the palette can be hidden. Esc or F11 closes it.
- Appearance like Archi's Appearance tab (inspector): gradient, fill opacity, line width, line opacity, line style,
  icon colour, font (face, size, bold, italic), border colour of image objects, and for connections line width and font.
  The canvas draws them as Archi does, and files keep Archi's values and attribute order. **Reset Image Aspect Ratio**
  (Arrange menu) gives image objects and figures filled by their image the image's aspect ratio.
- The Properties view edits the attributes of relationships and junctions as Archi does: access type (Write, Read,
  Access, Read/Write), influence strength, directed association and junction type (And, Or). Several selected
  relationships of one type change together in one undo step; the file holds exactly what Archi writes.
- Legends, as in Archi 5.10: a figure that lists the element and relationship types and the specializations shown in
  the view, each with its icon, and follows the view as it changes. It is in the palette after Group; the inspector has
  Archi's options (what to list, sort by name or category, colours, rows per column, width offset). Default Size fits it
  to its rows. Legends in Archi files are drawn too; they were empty notes before.
- Border types as in Archi: a note as Dog Ear, Rectangle or None, a group as Tabbed or Rectangle, for one or several
  figures in the inspector. Files that use them are drawn correctly.
- Find/Replace, as in Archi (Ctrl+H, or "Find/Replace…" in the menus; Ctrl+F stays the tree search): finds names in the
  model tree forward, backward or all at once, with Case Sensitive, Whole Word, Include Folders and Include Relations;
  Replace All is one undo step. Beyond Archi, documentation and property values can be searched too, and the number of
  matches shows while typing.
- Duplicate in the model tree (Ctrl+D), as in Archi: the selected elements and views are copied into the same folder as
  "… (copy)", a view with everything on it; copied views open, and one undo takes all copies back.
- Specializations Manager, as in Archi: create, rename, retype and delete specializations and give them images, applied
  as one undo step. The Properties view has the Specialization of an element or relationship, for several selected ones
  of one type too.
- The line colour of elements, junctions, notes and groups in the inspector, with Archi's "Derive from fill colour".
  Junctions also get line width and opacity.

### Changed
- After a connection is drawn, the Select tool is active again and the new connection is selected, as in Archi. A
  Shift+click or a double-click on Connect or on a palette entry keeps that tool until Esc or another tool is chosen
  (marked on its button).
- Open-source readiness: `CONTRIBUTING.md`, `SECURITY.md`, `CODE_OF_CONDUCT.md`, issue and pull request templates, a README
  for 0.3.0, and the knowledge files and test notes translated to English (the old entries of `knowledge/error-log.md` follow).

### Fixed
- View references show the name of their view.
- Delete in the model tree deletes the selected concepts, views and folders from the model, as in Archi (it acted on
  the open view). Beam asks first, like Archi, and names the views they appear in; one undo step. On the canvas,
  Delete still removes from the view.
- A Junction placed from the palette is named "Junction" and a Course of Action "Course of Action", as in Archi; a
  Grouping placed on a view gets Archi's left text alignment in the file.
- A property's value typed and confirmed quickly after its name is no longer lost.
- Setting a Group's or Note's text back to left-aligned removed the setting, so Archi showed the text centred. Groups,
  notes and view references show their own images.
- An Or junction is drawn as Archi draws it, an outline circle in the line colour, on the canvas and in image exports;
  it was filled like an And junction.
- A line colour stored on a figure shows only when "Derive from fill colour" is off, as in Archi; Beam always drew it.
- A junction can no longer be resized (no resize handles; Match Size leaves it alone), as in Archi. It still moves.
- Files a script writes with `$.fs.writeFile` were lost. They are named on the console and offered as a download after
  the run, several as one ZIP; the encoding `BASE64` writes binary files, as in jArchi.
- A shared model with connections that start on another connection keeps their order when the server restarts or
  someone joins later; before, undo could put a connection in another place for them.

## [0.2.0] - 2026-10-19

Archi's analysis tools in the browser (Visualiser, Navigator, Validator), several views side by side, label
expressions, model templates and a German user interface; built on a new foundation that records every change and
keeps large models fast. The first release published on GitHub, with the web app as a ZIP.

### Changed
- Importing CSV into a model, merging another model and running a script now record exactly what they changed instead of
  a copy of the whole model: undo of a big import needs far less memory, and the change history (coming) will show the
  single changes.
- A label expression or "show name" set on several selected figures is one undo step, not one per figure.
- A property edit in the Properties view that names an entry someone or something else changed meanwhile (for example a
  script) is refused with a message, and the current values are shown again, instead of changing another entry.
- Large models stay fast: creating, deleting and checking relationships no longer slows down as the model grows. A
  model with 50,000 elements and 50,000 relationships is built one command at a time in a third of a second (before:
  about 20 ms per relationship); deleting an element with its relationships and view references takes well under a
  millisecond. Scripts, imports and the relationship checks while drawing connections benefit.

### Fixed
- Dragging the bottom panel's splitter while Scripts, Hints, Analysis or Validator was shown started from zero height.
- Big models no longer freeze the browser after every change: the model tree measured its icons one row at a time,
  which made the browser lay the page out again for every row. With 5,000 elements an edit took about 4 seconds to
  show, now about half a second; a model with 50,000 elements opens in about 8 seconds instead of not at all.
- A jArchi script run no longer loses the model's images: saving after a script that changed the model wrote the file
  without them (plain XML instead of Archi's archive). Images also show again after undoing an import or a script run.
- A fully collapsed model tree no longer reopens its small folders after every change.
- Connection ends follow Archi's default anchor (OrthogonalAnchor: straight lines through the overlap of two figures,
  corner to corner otherwise, arcs on rounded figures; Junctions elliptic) instead of pointing at the figure centres.
  Checked against points computed by real Archi.

### Added
- Editor tabs: several views open at once, each with its own zoom, scroll position and selection; the Visualiser is a
  tab like the views. Close with ×, the middle mouse button or the tab menu (Close Others, Close Tabs to the Right,
  Close All); drag tabs to reorder them. Split the area into two panes, side by side or stacked, to compare views (tab
  menu, or drag a tab or a view from the model tree to a pane edge); the same view can be open in both. Tabs of deleted
  views close, as in Archi.
- Model tree: Expand All / Collapse All buttons; "Expand" and "Collapse" for a folder's whole branch or the whole model
  in the context menu (Archi's), with Ctrl+Numpad* / Ctrl+Shift+Numpad/ and Alt+click on a folder.
- Visualiser, a tab next to the open view: the model as a graph around the selection (Archi's Visualiser) with any
  depth, or the whole model; filters by viewpoint, element and relationship types, text, property and specialization;
  force-directed, layered and radial layouts; drill down (Go Into, Back, Home), hide and pin nodes, presets (Settings ▸
  Visualiser, shareable as a file), export as image, and "Generate View" that stores the graph as a new view.
  A size limit (Settings ▸ Visualiser, default 1,000 elements / 3,000 relationships) keeps the page responsive: bigger
  graphs are counted, not drawn, with "Draw Anyway", "Change Limits…" and "Reset Visualiser".
- jArchi scripts: `view.viewpoint` (read, set by id, `attr("viewpoint")`) and `view.isAllowedConceptForViewpoint()`,
  same results as real Archi.
- Analysis tab: Archi's Navigator (Down/Up, pin) and a depth analysis (neighbours N1–N5 by direction, relationship
  and element types), with "Select on View" and "Analyse Relations" in the context menus.
- Model templates as in Archi: "New Model from Template…" (`.architemplate`, also Archi's own) and "Save As Template…"
  with view thumbnails; new ids like Archi.
- Connections that end on or start from other connections (associations to and from relationships, notes attached to
  relationships) are drawn exactly as Archi computes them, and can be created and reconnected on the canvas.
- CSV and Excel export with export profiles: Archi's three CSV files (still byte-identical) or Beam's extra tables
  (views, view objects, view connections, folders, more columns), as one ZIP, separate files, into a folder, or as an
  Excel workbook; the whole model or a folder, view, concept or the selection on a view. Settings ▸ Export chooses
  tables, columns, their order and header texts; profiles can be shared as a file. CSV encoding also as real
  Windows-1252 (ANSI).
- Settings dialog (⚙ in the header, "Settings…" in every context menu): language, canvas grid and snapping, export
  profiles.
- Several straight connections between the same two figures fan out like in Archi (Draw2d FanRouter).
- Validator like Archi's: errors, warnings and advice from the same eight checks, with explanations and "Reveal Object".
- Label expressions like Archi's (`${name}`, `${property:key}`, `${if:…}`, prefixes such as `$parent`, `$view`, `$triggering:source`):
  on figures, connections and folders (model tree), editable in the inspector and from jArchi scripts; connection names
  can be hidden. Checked against 161 labels rendered by real Archi, including how Archi turns Markdown documentation
  into text.
- German user interface with a language picker in the header (English stays the default; the browser language decides
  on the first visit). ArchiMate terms stay English, as in Archi.
- If Beam's core ever fails inside, editing stops for the rest of the session so the model cannot be damaged further,
  and Beam offers to save a copy of the model as it is.
- Releases on GitHub with the built web app as a ZIP (`beam-web-X.Y.Z.zip`, with a SHA-256 file) that runs from any
  folder of a static web server.

## [0.1.0] - 2026-10-14

The first numbered version: a web ArchiMate modeller that opens, edits and saves Archi models without
losing data, checked feature by feature against real Archi.

### Added
- Files: Archi's `.archimate` XML and archive (ZIP with images), lossless round trip; CSV export and import,
  Open Exchange Format export and import (byte-identical with Archi), model import/merge like Archi's
  Model Importer; view export as PNG, JPEG, SVG and PDF.
- Model: ArchiMate 3.2 relationship rules exactly as Archi (cell by cell), invalid relationships listed;
  specializations with images; viewpoints (Archi's 25 plus None) with ghosted figures, a restricted palette
  and a greyed model tree.
- Editing with undo/redo: create, move, resize, nest with Archi's nested-relationship dialog, connect with only
  the allowed relationship types, reconnect ends, bendpoints, copy/cut/paste, notes, groups, folders, views,
  properties, documentation, appearance, delete from view or model with Archi's cascade.
- Canvas: Archi's notation for all element and relationship types; zoom (25–800 %, Ctrl+wheel, fit), panning,
  grid, snap to grid and to alignment guides like Archi; align, match size, distribute, default size,
  z-order; marquee selection, resize handles on all sides, arrow-key nudging; equal-spacing snapping.
- Workbench: model tree with search and filters, palette with Archi's icons and hints, inspector, resizable
  panels, context menus everywhere.
- jArchi scripts run in the browser with the same results as real Archi for the tested API.

[Unreleased]: https://github.com/mapmyenterprise/beam-ea/compare/v0.5.1...HEAD
[0.5.1]: https://github.com/mapmyenterprise/beam-ea/compare/v0.5.0...v0.5.1
[0.5.0]: https://github.com/mapmyenterprise/beam-ea/compare/v0.4.1...v0.5.0
[0.4.1]: https://github.com/mapmyenterprise/beam-ea/compare/v0.4.0...v0.4.1
[0.4.0]: https://github.com/mapmyenterprise/beam-ea/compare/v0.3.2...v0.4.0
[0.3.2]: https://github.com/mapmyenterprise/beam-ea/compare/v0.3.1...v0.3.2
[0.3.1]: https://github.com/mapmyenterprise/beam-ea/compare/v0.3.0...v0.3.1
[0.3.0]: https://github.com/mapmyenterprise/beam-ea/compare/v0.2.0...v0.3.0
[0.2.0]: https://github.com/mapmyenterprise/beam-ea/compare/v0.1.0...v0.2.0
[0.1.0]: https://github.com/mapmyenterprise/beam-ea/releases/tag/v0.1.0
