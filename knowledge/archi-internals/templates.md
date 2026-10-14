# Model templates (`.architemplate`)

Paths: `T/` = `archi/com.archimatetool.templates/src/com/archimatetool/templates`.

## Format

A ZIP (`T/model/TemplateManager`): `manifest.xml`, `Thumbnails/<n>.png` (512×512 max, `ITemplate.MAX_THUMBNAILS` =
50), `model.archimate`. Archi writes the entries in that order (`SaveArchimateModelAsTemplateWizard.createZipFile`).

`manifest.xml` (`AbstractTemplate.createManifestDocument`, JDOM `Format.getPrettyFormat()`: CRLF, 2-space indent;
in text CR becomes `&#xD;` and LF the CRLF separator):
```xml
<?xml version="1.0" encoding="UTF-8"?>
<manifest type="model" timestamp="1474466522062">
  <name>Customizable Report (with tag support)</name>
  <description>…&#xD;
…</description>
  <key-thumbnail>Thumbnails/2.png</key-thumbnail>
</manifest>
```
`key-thumbnail` only when thumbnails are included. `model.archimate` is saved through the archive manager, so a
model with images is Archi's archive format (ZIP inside the ZIP).

## Commands

- **Save As Template** (`T/impl/wizard/SaveArchimateModelAsTemplateWizard`): name, description, "include
  thumbnails"; the chosen key view becomes `Thumbnails/1.png`, the others follow (up to 50). The model is a copy with
  **new ids** (`UUIDFactory.generateNewIDs`) and must pass `ModelChecker`.
- **Thumbnail** (`TemplateUtils.createThumbnailImage`): diagram extents; scale `min(1, 512/(w+20), 512/(h+20))`
  (never enlarged), 5 px margin, then a 1 px border in RGB 64,64,64.
- **New Model from Template** (`T/impl/wizard/NewArchimateModelFromTemplateWizard.createNewModel`): opens the
  template's model, names it `"(new) " + name` (`NewArchimateModelFromTemplateWizard_1=(new)`), sets
  `ModelVersion.VERSION` (5.0.0), forgets the file, **new ids** for every `IIdentifier` in `eAllContents` order.
- Archi ships one template: `T/../../../../templates/customizable-report.architemplate` (copied to
  `tests/fixtures/templates/`; old model, version 4.6.0, 8-character ids).

## Beam

`crates/archimate-core/src/template.rs` (read, new model, write, id regeneration over every id and id reference:
typed fields plus `source`, `target`, `archimateElement`, `archimateRelationship`, `targetConnections`,
`profiles`, `model` in unknown attributes and nodes; names, documentation and property values untouched).
UI: "New Model from Template…" and "Save As Template…" in every context menu; thumbnails from
`web/src/export-image.ts` `thumbnailPng`. Tests: `tests/template.rs`, `web/e2e/templates.spec.ts`.
Not oracle-tested through Archi's GUI wizards (no headless access); the written model uses Beam's Archi-checked writer.

Beam's colour scheme / corporate identity (backlog 35, second part) will be an extra entry with a `beamFormat`
version, ignored by Archi; design waits for the user.
