# Comparing models: what Archi and coArchi have

Read for story 59 (compare two states). Paths are relative to `sources/`. coArchi's package is
`coarchi/org.archicontribs.modelrepository/src/org/archicontribs/modelrepository/`.

**Archi 5.10 itself does not compare models.** The nearest thing is the status list of "Import Model"
(model-importer.md), which says what was imported, not what differs.

**coArchi** compares in one place, the dialog for merge conflicts (`merge/ConflictsDialog.java`, texts in
`merge/messages.properties`). It shows only what git could not merge, not all differences:

- A table: Type, Name, Status, Choice. The status is one of three words (`merge/MergeObjectInfo.java`,
  `getStatus`): "Modified", "Deleted by us", "Deleted by them". There is no "added" and no "moved": two sides
  that only add never conflict.
- Below it tabs with both sides next to each other, "Mine" and "Theirs": **Main** (name, source, target,
  access type, strength, viewpoint, documentation or purpose), **Properties** (a table per side, sorted), and
  **View** for a view (a picture per side with a zoom slider of its own; nothing is marked, nothing is coupled).
- Fields that a type does not have are left out. A deleted object shows nothing on its side.
- Objects are files named by their id (the "Grafico" format), so matching is by id.
- One line per object: a figure moved on a view makes the whole view "Modified", because a view is one file.

**What Beam took over:** both sides next to each other, matching by id, only the fields an object has.
**What Beam does otherwise:** all differences instead of conflicts only; "added" and "moved"; figures and
connections as objects of their own, so a moved figure does not hide what else changed; layout apart from
meaning; marks on the views; removed objects still show their data. The words "mine" and "theirs" fit a merge
(story 60); for two states in time Beam says "Before" and "Now".
