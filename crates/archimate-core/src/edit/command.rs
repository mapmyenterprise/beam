//! Commands as data (backlog 46; docs/collaboration-concept.md §3.1).
//!
//! A [`Command`] is one user action as plain data: what the UI, scripts, the API, MCP and other
//! collaborators send. [`Editor::execute`] checks it against the current model (Archi's rules,
//! ARM, cascades) and commits it as one transaction, one undo step. A command carries the intent,
//! not the resulting ops: run again on a model that changed meanwhile, a delete still takes the
//! relationships created since, a nest recomputes ARM.
//!
//! The typed methods (`Editor::rename`, `Editor::create_element`, …) build a command and call
//! `execute`, so every caller goes the same way. In debug builds `execute` also sends each command
//! through JSON and back, so every test checks the wire format.
//!
//! JSON shape: `{ "type": "setBounds", "changes": [{ "id": "…", "x": 10, … }] }`: the type in
//! camelCase, fields in camelCase.

use serde::{Deserialize, Serialize};

use super::*;
use crate::legend::LegendOptions;
use crate::visualiser::VisualQuery;

/// New bounds of one diagram object, relative to its parent (`-1` width/height = default size).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct BoundsChange {
    pub id: String,
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

/// A diagram object dragged into a container, at `(x, y)` relative to it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct NestMove {
    pub id: String,
    pub x: i32,
    pub y: i32,
}

/// A relationship type picked in the nesting dialog, parent to `child` (a diagram object).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct NestRelation {
    pub child: String,
    pub kind: String,
}

/// One user action. See the module documentation.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase", rename_all_fields = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, optional_fields = nullable))]
pub enum Command {
    // ── figures and connections on a view ──
    /// New element in its default folder, placed on a view or in a figure (with ARM: `relation` is
    /// the type picked in the nesting dialog).
    CreateElement {
        parent: String,
        kind: String,
        name: String,
        x: i32,
        y: i32,
        size: Option<(i32, i32)>,
        relation: Option<String>,
    },
    /// An existing element onto a view (drag from the model tree), with ARM.
    AddToView {
        parent: String,
        element: String,
        x: i32,
        y: i32,
        relation: Option<String>,
    },
    /// Drag figures into a container or onto the view, with ARM.
    Nest {
        parent: String,
        moves: Vec<NestMove>,
        relations: Vec<NestRelation>,
    },
    /// New relationship and its connection between two figures, checked with Archi's rules.
    CreateConnection {
        view: String,
        source: String,
        target: String,
        kind: String,
    },
    SetBounds {
        changes: Vec<BoundsChange>,
    },
    CreateBendpoint {
        connection: String,
        index: usize,
        x: i32,
        y: i32,
    },
    MoveBendpoint {
        connection: String,
        index: usize,
        x: i32,
        y: i32,
    },
    DeleteBendpoint {
        connection: String,
        index: usize,
    },
    ClearBendpoints {
        connection: String,
    },
    /// Fill, line and font colour, text alignment and position, figure type (`None` = default).
    SetAppearance {
        ids: Vec<String>,
        key: String,
        value: Option<String>,
    },
    DeleteFromView {
        view: String,
        ids: Vec<String>,
    },
    Paste {
        view: String,
        clip: Clip,
        dx: i32,
        dy: i32,
    },
    Align {
        ids: Vec<String>,
        align: Align,
    },
    MatchSize {
        ids: Vec<String>,
        what: Match,
    },
    Distribute {
        ids: Vec<String>,
        horizontal: bool,
    },
    DefaultSize {
        ids: Vec<String>,
    },
    Reorder {
        ids: Vec<String>,
        order: Order,
    },
    /// Move one end of a connection to another figure or connection.
    Reconnect {
        connection: String,
        object: String,
        source_end: bool,
    },
    /// An element onto a view without ARM (jArchi `view.add`).
    AddElementToView {
        parent: String,
        element: String,
        bounds: Bounds,
    },
    AddRelationshipToView {
        relationship: String,
        source: String,
        target: String,
    },
    DeleteDiagramComponent {
        id: String,
    },
    CreateGroup {
        parent: String,
        x: i32,
        y: i32,
        width: i32,
        height: i32,
    },
    CreateNote {
        parent: String,
        x: i32,
        y: i32,
        width: i32,
        height: i32,
        text: String,
    },
    /// Archi's palette "Legend": a note named "Legend" with the feature `legend` (crate::legend);
    /// `-1` width/height = 210 x 320.
    CreateLegend {
        parent: String,
        x: i32,
        y: i32,
        width: i32,
        height: i32,
    },
    /// The options of legends, all of them replaced on each (Archi's `LegendSection`), one step.
    SetLegendOptions {
        ids: Vec<String>,
        options: LegendOptions,
    },
    SetNoteText {
        id: String,
        text: String,
    },
    /// A line without a relationship (from or to a note, group or view reference).
    CreatePlainConnection {
        source: String,
        target: String,
    },
    /// Magic Connector to empty space (Archi's "Create Element"): a new element of type `kind` with
    /// its default name and size at `(x, y)` in `parent` (the view or a Group), and a relationship
    /// of type `relationship` from the concept of `source` (a figure or a relationship's
    /// connection) to it, drawn as a connection. One undo step.
    CreateElementAndConnection {
        parent: String,
        kind: String,
        x: i32,
        y: i32,
        source: String,
        relationship: String,
    },
    /// Format Painter (Archi's `FormatPainterTool`): the appearance picked up from a figure or
    /// connection (`Editor::copy_format`) onto `target`, as Archi copies it. One undo step.
    PasteFormat {
        format: FormatSource,
        target: String,
    },
    /// A view's connection router (Archi's "Connection Router ▸ Manual / Manhattan").
    SetConnectionRouter {
        view: String,
        manhattan: bool,
    },
    /// Archi's Paste Special: as `Paste`, but within the same model always referring to the copied
    /// concepts (no copies, also on a view that shows them already).
    PasteSpecial {
        view: String,
        clip: Clip,
        dx: i32,
        dy: i32,
    },
    /// Tree items (elements, relationships, views) dropped on `parent` (a view or a figure to nest
    /// into) at `(x, y)` relative to it, as Archi lays them out. `connections`: also draw the new
    /// figures' relationships to what the view shows (off while Ctrl is held). `relations`: the
    /// nesting dialog's picks, `child` = the element.
    DropOnView {
        parent: String,
        items: Vec<String>,
        x: i32,
        y: i32,
        connections: bool,
        relations: Vec<NestRelation>,
    },
    /// Archi's "Reset Image Aspect Ratio" on image objects and figures filled by their image.
    ResetAspectRatio {
        ids: Vec<String>,
    },
    /// The image of figures and image objects (`ImageChooserSection`): a path the model holds, or
    /// that of `image`, which comes with its bytes; `None` takes it off.
    SetFigureImage {
        ids: Vec<String>,
        path: Option<String>,
        image: Option<NewImage>,
    },

    // ── the model: concepts, folders, views ──
    CreateConcept {
        kind: String,
        name: String,
        folder: Option<String>,
    },
    CreateRelationship {
        kind: String,
        name: String,
        source: String,
        target: String,
        folder: Option<String>,
    },
    /// Change a relationship's source or target concept; every view follows.
    SetRelationshipEnd {
        relationship: String,
        concept: String,
        source_end: bool,
    },
    CreateView {
        name: String,
        folder: Option<String>,
    },
    /// A view with what the Visualiser shows for `query`.
    GenerateView {
        query: VisualQuery,
        name: String,
        viewpoint: String,
    },
    CreateFolder {
        parent: String,
        name: String,
    },
    MoveToFolder {
        id: String,
        folder: String,
    },
    /// Delete concepts with Archi's cascade (their relationships, every figure showing them).
    DeleteFromModel {
        ids: Vec<String>,
    },
    DeleteView {
        id: String,
    },
    DeleteFolder {
        id: String,
    },
    /// Archi's Duplicate in the model tree: copies of the elements and views among `ids`.
    Duplicate {
        ids: Vec<String>,
    },
    /// Archi's Specializations Manager on OK: the complete new list of specializations, and the
    /// bytes of images it brings into the model. `known`: the ids the manager started from; only
    /// those are deleted when they are not in the list, never one a collaborator added meanwhile
    /// (`None`: every one that is not in the list).
    ChangeSpecializations {
        specializations: Vec<Specialization>,
        images: Vec<NewImage>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        known: Option<Vec<String>>,
    },
    /// Archi's model tree Delete: concepts, views and user folders in one step, each with what it
    /// takes along (relationships, figures, view references, folder contents).
    DeleteModelObjects {
        ids: Vec<String>,
    },
    /// Archi's model tree drag and drop, and Cut then Paste: concepts, views and user folders into
    /// `folder` in one step (objects that can't go there are skipped).
    MoveItemsToFolder {
        ids: Vec<String>,
        folder: String,
    },
    /// Archi's "Set Concept Type": the elements (or, for a relationship type, the relationships)
    /// among `ids` become new concepts of type `kind`, in one step. Relationships that become
    /// invalid turn into Associations; `convert` lists those the user agreed to, and the command is
    /// refused if by now others would be affected. `note` adds "(Changed from …)" to their documentation.
    ChangeType {
        ids: Vec<String>,
        kind: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        convert: Option<Vec<String>>,
        #[serde(default)]
        note: bool,
    },

    // ── fields of any object ──
    Rename {
        id: String,
        name: String,
    },
    SetDocumentation {
        id: String,
        text: String,
    },
    SetPurpose {
        text: String,
    },
    SetViewpoint {
        view: String,
        viewpoint: String,
    },
    AddProperty {
        id: String,
        index: Option<usize>,
        key: String,
        value: String,
    },
    /// `expected`: the entries at `indices` as the sender saw them; refused if one changed meanwhile.
    RemoveProperties {
        id: String,
        indices: Vec<usize>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        expected: Option<Vec<Property>>,
    },
    SetPropertyKey {
        id: String,
        index: usize,
        key: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        expected: Option<Property>,
    },
    SetPropertyValue {
        id: String,
        index: usize,
        value: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        expected: Option<Property>,
    },
    MoveProperty {
        id: String,
        from: usize,
        to: usize,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        expected: Option<Property>,
    },
    /// Replace the whole property list (jArchi `prop()`).
    SetProperties {
        id: String,
        properties: Vec<Property>,
    },
    /// A stored attribute such as `fillColor` or `accessType` (`None` = back to the default).
    SetAttribute {
        id: String,
        key: String,
        value: Option<String>,
    },
    /// A feature such as `labelExpression` or `nameVisible` on several objects, one step.
    SetFeature {
        ids: Vec<String>,
        name: String,
        value: Option<String>,
    },
    /// Find/Replace: the found text replaced in every match of `query`, or only on the objects
    /// in `ids` (Archi's Replace on the selected object).
    Replace {
        query: FindQuery,
        replacement: String,
        ids: Option<Vec<String>>,
    },
    /// Give the concepts a specialization (its id), or none.
    SetSpecialization {
        ids: Vec<String>,
        specialization: Option<String>,
    },
    /// One of Archi's fixed attributes on several objects of one type, one step (`None` = the
    /// default): `accessType`, `strength`, `directed`, junction `type`, `borderType`
    /// (edit/attributes.rs).
    SetAttributes {
        ids: Vec<String>,
        key: String,
        value: Option<String>,
    },
    /// A restore from the history (24c): `command` sets back the change of version `reverts`
    /// (the history offers it, [`FieldChange::restore`]). It runs like `command`, labelled
    /// "Restore …" and logged with [`LoggedTransaction::restores`]; `reverts` must be a version
    /// before now, and a restore inside a restore is refused.
    Restore {
        #[cfg_attr(feature = "ts", ts(type = "number"))]
        reverts: u64,
        command: Box<Command>,
    },
    /// What an import, a merge or a script run changed in a shared model, merged into the model as
    /// it is when the command runs ([`Patch`], story 144). `label`: its undo label (`Import Model`,
    /// `Import CSV`, `Script`). Logged as [`TxKind::Replace`], like the same change to a model that
    /// is not shared.
    ApplyPatch {
        label: String,
        patch: Patch,
    },
}

/// What a command produced: nothing, new ids, or created concept/figure pairs.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(untagged)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub enum Outcome {
    Done,
    Id(String),
    Ids(Vec<String>),
    Created(Created),
    CreatedMany(Vec<Created>),
}

impl Outcome {
    fn done(self) {}

    fn id(self) -> String {
        match self {
            Outcome::Id(id) => id,
            other => unreachable!("expected an id, got {other:?}"),
        }
    }

    fn ids(self) -> Vec<String> {
        match self {
            Outcome::Ids(ids) => ids,
            other => unreachable!("expected ids, got {other:?}"),
        }
    }

    fn created(self) -> Created {
        match self {
            Outcome::Created(c) => c,
            other => unreachable!("expected a created pair, got {other:?}"),
        }
    }

    fn created_many(self) -> Vec<Created> {
        match self {
            Outcome::CreatedMany(c) => c,
            other => unreachable!("expected created pairs, got {other:?}"),
        }
    }
}

/// The undo label of a restore from the history, after the field the command sets.
fn restore_label(command: &Command) -> &'static str {
    match command {
        Command::Rename { .. } => "Restore Name",
        Command::SetDocumentation { .. } => "Restore Documentation",
        Command::SetPurpose { .. } => "Restore Purpose",
        Command::SetViewpoint { .. } => "Restore Viewpoint",
        Command::SetNoteText { .. } => "Restore Note Text",
        Command::SetBounds { .. } => "Restore Position and Size",
        Command::SetProperties { .. } => "Restore Property",
        Command::SetAttribute { .. } => "Restore Attribute",
        Command::SetFeature { .. } => "Restore Feature",
        _ => "Restore",
    }
}

/// Debug builds: every command survives JSON unchanged (checks the wire format in every test).
#[cfg(debug_assertions)]
fn json_round_trip(command: &Command) {
    let json = serde_json::to_string(command).expect("command to JSON");
    let back: Command = serde_json::from_str(&json).unwrap_or_else(|e| panic!("command from JSON: {e}\n{json}"));
    assert_eq!(&back, command, "JSON round trip changed the command: {json}");
}

impl Editor {
    /// Check `command` against the current model and commit it as one transaction.
    pub fn execute(&mut self, command: Command) -> Result<Outcome, EditError> {
        self.check_command(&command)?;
        self.fresh_id_stream();
        self.run_command(command)
    }

    /// Collaboration: every command (and every import, before it makes its patch) starts its own
    /// id stream (`edit/collab.rs`).
    pub(super) fn fresh_id_stream(&mut self) {
        if let Some(fresh) = &mut self.fresh_ids {
            self.ids = IdGen::from_state(fresh.fresh_state());
        }
    }

    /// As [`Editor::execute`], with the id generator at `ids` (a state logged with an earlier run):
    /// the same command on the same model creates the same ids. For replaying a log, re-running a
    /// collaborator's pending command, and a server running a client's command.
    pub fn execute_with_ids(&mut self, command: Command, ids: u64) -> Result<Outcome, EditError> {
        self.ids = IdGen::from_state(ids);
        self.run_command(command)
    }

    fn run_command(&mut self, command: Command) -> Result<Outcome, EditError> {
        #[cfg(debug_assertions)]
        json_round_trip(&command);
        // For the log: the command and the id generator state it starts from.
        self.pending = Some((command.clone(), self.ids.state()));
        let result = self.dispatch(command);
        self.pending = None;
        result
    }

    /// Run `command` as a restore from the history that sets back the change of version `reverts`
    /// (24c): a shortcut for [`Command::Restore`].
    pub fn execute_restore(&mut self, command: Command, reverts: u64) -> Result<Outcome, EditError> {
        self.execute(Command::Restore { reverts, command: Box::new(command) })
    }

    /// [`Command::Restore`]: the inner command, labelled "Restore …" and logged with the version.
    fn cmd_restore(&mut self, reverts: u64, command: Command) -> Result<Outcome, EditError> {
        if matches!(command, Command::Restore { .. }) {
            return Err(EditError::InvalidRestore { reason: "a restore inside a restore".into() });
        }
        if matches!(command, Command::ApplyPatch { .. }) {
            return Err(EditError::InvalidRestore { reason: "a patch inside a restore".into() });
        }
        if reverts == 0 || reverts > self.version() {
            return Err(EditError::InvalidRestore { reason: format!("version {reverts} is not in the past") });
        }
        self.restoring = Some((reverts, restore_label(&command)));
        let result = self.dispatch(command);
        self.restoring = None;
        result
    }

    fn dispatch(&mut self, command: Command) -> Result<Outcome, EditError> {
        use Command as C;
        use Outcome as O;
        Ok(match command {
            C::CreateElement { parent, kind, name, x, y, size, relation } => {
                O::Created(self.cmd_create_element(&parent, &kind, &name, x, y, size, relation.as_deref())?)
            }
            C::AddToView { parent, element, x, y, relation } => O::Created(self.cmd_add_to_view(&parent, &element, x, y, relation.as_deref())?),
            C::Nest { parent, moves, relations } => {
                let moves: Vec<(String, i32, i32)> = moves.into_iter().map(|m| (m.id, m.x, m.y)).collect();
                let relations: Vec<(String, String)> = relations.into_iter().map(|r| (r.child, r.kind)).collect();
                O::CreatedMany(self.cmd_nest(&parent, &moves, &relations)?)
            }
            C::CreateConnection { view, source, target, kind } => O::Created(self.cmd_create_connection(&view, &source, &target, &kind)?),
            C::SetBounds { changes } => {
                let changes: Vec<(String, Bounds)> = changes.into_iter().map(|c| (c.id, Bounds { x: c.x, y: c.y, width: c.width, height: c.height })).collect();
                self.cmd_set_bounds(&changes).map(|_| O::Done)?
            }
            C::CreateBendpoint { connection, index, x, y } => self.cmd_create_bendpoint(&connection, index, x, y).map(|_| O::Done)?,
            C::MoveBendpoint { connection, index, x, y } => self.cmd_move_bendpoint(&connection, index, x, y).map(|_| O::Done)?,
            C::DeleteBendpoint { connection, index } => self.cmd_delete_bendpoint(&connection, index).map(|_| O::Done)?,
            C::ClearBendpoints { connection } => self.cmd_clear_bendpoints(&connection).map(|_| O::Done)?,
            C::SetAppearance { ids, key, value } => self.cmd_set_appearance(&ids, &key, value.as_deref()).map(|_| O::Done)?,
            C::DeleteFromView { view, ids } => self.cmd_delete_from_view(&view, &ids).map(|_| O::Done)?,
            C::Paste { view, clip, dx, dy } => O::Ids(self.cmd_paste(&view, &clip, dx, dy)?),
            C::Align { ids, align } => self.cmd_align(&ids, align).map(|_| O::Done)?,
            C::MatchSize { ids, what } => self.cmd_match_size(&ids, what).map(|_| O::Done)?,
            C::Distribute { ids, horizontal } => self.cmd_distribute(&ids, horizontal).map(|_| O::Done)?,
            C::DefaultSize { ids } => self.cmd_default_size(&ids).map(|_| O::Done)?,
            C::Reorder { ids, order } => self.cmd_reorder(&ids, order).map(|_| O::Done)?,
            C::Reconnect { connection, object, source_end } => self.cmd_reconnect(&connection, &object, source_end).map(|_| O::Done)?,
            C::AddElementToView { parent, element, bounds } => O::Id(self.cmd_add_element_to_view(&parent, &element, bounds)?),
            C::AddRelationshipToView { relationship, source, target } => O::Id(self.cmd_add_relationship_to_view(&relationship, &source, &target)?),
            C::DeleteDiagramComponent { id } => self.cmd_delete_diagram_component(&id).map(|_| O::Done)?,
            C::CreateGroup { parent, x, y, width, height } => O::Id(self.cmd_create_group(&parent, x, y, width, height)?),
            C::CreateNote { parent, x, y, width, height, text } => O::Id(self.cmd_create_note(&parent, x, y, width, height, &text)?),
            C::CreateLegend { parent, x, y, width, height } => O::Id(self.cmd_create_legend(&parent, x, y, width, height)?),
            C::SetLegendOptions { ids, options } => self.cmd_set_legend_options(&ids, options).map(|_| O::Done)?,
            C::SetNoteText { id, text } => self.cmd_set_note_text(&id, &text).map(|_| O::Done)?,
            C::CreatePlainConnection { source, target } => O::Id(self.cmd_create_plain_connection(&source, &target)?),
            C::CreateElementAndConnection { parent, kind, x, y, source, relationship } => {
                O::CreatedMany(self.cmd_create_element_and_connection(&parent, &kind, x, y, &source, &relationship)?)
            }
            C::PasteFormat { format, target } => self.cmd_paste_format(&format, &target).map(|_| O::Done)?,
            C::SetConnectionRouter { view, manhattan } => self.cmd_set_connection_router(&view, manhattan).map(|_| O::Done)?,
            C::PasteSpecial { view, clip, dx, dy } => O::Ids(self.cmd_paste_special(&view, &clip, dx, dy)?),
            C::DropOnView { parent, items, x, y, connections, relations } => {
                let relations: Vec<(String, String)> = relations.into_iter().map(|r| (r.child, r.kind)).collect();
                O::Ids(self.cmd_drop_on_view(&parent, &items, x, y, connections, &relations)?)
            }
            C::ResetAspectRatio { ids } => self.cmd_reset_aspect_ratio(&ids).map(|_| O::Done)?,
            C::SetFigureImage { ids, path, image } => self.cmd_set_figure_image(&ids, path.as_deref(), image.as_ref()).map(|_| O::Done)?,
            C::CreateConcept { kind, name, folder } => O::Id(self.cmd_create_concept(&kind, &name, folder.as_deref())?),
            C::CreateRelationship { kind, name, source, target, folder } => {
                O::Id(self.cmd_create_relationship(&kind, &name, &source, &target, folder.as_deref())?)
            }
            C::SetRelationshipEnd { relationship, concept, source_end } => {
                self.cmd_set_relationship_end(&relationship, &concept, source_end).map(|_| O::Done)?
            }
            C::CreateView { name, folder } => O::Id(self.cmd_create_view(&name, folder.as_deref())?),
            C::GenerateView { query, name, viewpoint } => O::Id(self.cmd_generate_view(&query, &name, &viewpoint)?),
            C::CreateFolder { parent, name } => O::Id(self.cmd_create_folder(&parent, &name)?),
            C::MoveToFolder { id, folder } => self.cmd_move_to_folder(&id, &folder).map(|_| O::Done)?,
            C::DeleteFromModel { ids } => self.cmd_delete_from_model(&ids).map(|_| O::Done)?,
            C::DeleteView { id } => self.cmd_delete_view(&id).map(|_| O::Done)?,
            C::DeleteFolder { id } => self.cmd_delete_folder(&id).map(|_| O::Done)?,
            C::Duplicate { ids } => O::Ids(self.cmd_duplicate(&ids)?),
            C::ChangeSpecializations { specializations, images, known } => {
                O::Ids(self.cmd_change_specializations(&specializations, &images, known.as_deref())?)
            }
            C::DeleteModelObjects { ids } => self.cmd_delete_model_objects(&ids).map(|_| O::Done)?,
            C::ChangeType { ids, kind, convert, note } => O::Ids(self.cmd_change_type(&ids, &kind, convert.as_deref(), note)?),
            C::MoveItemsToFolder { ids, folder } => self.cmd_move_items_to_folder(&ids, &folder).map(|_| O::Done)?,
            C::Rename { id, name } => self.cmd_rename(&id, &name).map(|_| O::Done)?,
            C::SetDocumentation { id, text } => self.cmd_set_documentation(&id, &text).map(|_| O::Done)?,
            C::SetPurpose { text } => self.cmd_set_purpose(&text).map(|_| O::Done)?,
            C::SetViewpoint { view, viewpoint } => self.cmd_set_viewpoint(&view, &viewpoint).map(|_| O::Done)?,
            C::AddProperty { id, index, key, value } => self.cmd_add_property(&id, index, &key, &value).map(|_| O::Done)?,
            C::RemoveProperties { id, indices, expected } => self.cmd_remove_properties(&id, &indices, expected.as_deref()).map(|_| O::Done)?,
            C::SetPropertyKey { id, index, key, expected } => self.cmd_set_property_key(&id, index, &key, expected.as_ref()).map(|_| O::Done)?,
            C::SetPropertyValue { id, index, value, expected } => self.cmd_set_property_value(&id, index, &value, expected.as_ref()).map(|_| O::Done)?,
            C::MoveProperty { id, from, to, expected } => self.cmd_move_property(&id, from, to, expected.as_ref()).map(|_| O::Done)?,
            C::SetProperties { id, properties } => self.cmd_set_properties(&id, properties).map(|_| O::Done)?,
            C::SetAttribute { id, key, value } => self.cmd_set_attribute(&id, &key, value.as_deref()).map(|_| O::Done)?,
            C::SetFeature { ids, name, value } => self.cmd_set_feature(&ids, &name, value.as_deref()).map(|_| O::Done)?,
            C::Replace { query, replacement, ids } => O::Ids(self.cmd_replace(&query, &replacement, ids.as_deref())?),
            C::SetSpecialization { ids, specialization } => self.cmd_set_specialization(&ids, specialization.as_deref()).map(|_| O::Done)?,
            C::SetAttributes { ids, key, value } => self.cmd_set_attributes(&ids, &key, value.as_deref()).map(|_| O::Done)?,
            C::Restore { reverts, command } => self.cmd_restore(reverts, *command)?,
            C::ApplyPatch { label, patch } => self.cmd_apply_patch(&label, patch).map(|_| O::Done)?,
        })
    }
}

// ── typed shortcuts: each builds the command and executes it ──

fn owned(ids: &[String]) -> Vec<String> {
    ids.to_vec()
}

impl Editor {
    /// New element in its default folder, placed on a view (`parent` = view id or a diagram object
    /// to nest into; coordinates are relative to it). Like Archi's palette create, including ARM:
    /// `relation` is the type picked in the nesting dialog (parent -> new element), if any.
    #[allow(clippy::too_many_arguments)]
    pub fn create_element(
        &mut self,
        parent: &str,
        kind: &str,
        name: &str,
        x: i32,
        y: i32,
        size: Option<(i32, i32)>,
        relation: Option<&str>,
    ) -> Result<Created, EditError> {
        let command =
            Command::CreateElement { parent: parent.into(), kind: kind.into(), name: name.into(), x, y, size, relation: relation.map(str::to_string) };
        self.execute(command).map(Outcome::created)
    }

    /// Put an existing element on a view (drag from the model tree), with ARM.
    pub fn add_to_view(&mut self, parent: &str, element_id: &str, x: i32, y: i32, relation: Option<&str>) -> Result<Created, EditError> {
        self.execute(Command::AddToView { parent: parent.into(), element: element_id.into(), x, y, relation: relation.map(str::to_string) })
            .map(Outcome::created)
    }

    /// Drag diagram objects into another container or out onto the view (Archi's reparent); see
    /// [`Command::Nest`]. Returns the relationships created by ARM.
    pub fn nest(&mut self, parent: &str, moves: &[(String, i32, i32)], relations: &[(String, String)]) -> Result<Vec<Created>, EditError> {
        let moves = moves.iter().map(|(id, x, y)| NestMove { id: id.clone(), x: *x, y: *y }).collect();
        let relations = relations.iter().map(|(child, kind)| NestRelation { child: child.clone(), kind: kind.clone() }).collect();
        self.execute(Command::Nest { parent: parent.into(), moves, relations }).map(Outcome::created_many)
    }

    /// New relationship + connection between two diagram objects of `view`, checked with Archi's rules.
    pub fn create_connection(&mut self, view: &str, source_object: &str, target_object: &str, kind: &str) -> Result<Created, EditError> {
        self.execute(Command::CreateConnection { view: view.into(), source: source_object.into(), target: target_object.into(), kind: kind.into() })
            .map(Outcome::created)
    }

    /// Move and/or resize diagram objects in one undo step. Bounds are relative to the parent.
    pub fn set_bounds(&mut self, changes: &[(String, Bounds)]) -> Result<(), EditError> {
        let changes = changes.iter().map(|(id, b)| BoundsChange { id: id.clone(), x: b.x, y: b.y, width: b.width, height: b.height }).collect();
        self.execute(Command::SetBounds { changes }).map(Outcome::done)
    }

    /// Rename any object with an id. An empty name is unset, as EMF writes it.
    pub fn rename(&mut self, id: &str, name: &str) -> Result<(), EditError> {
        self.execute(Command::Rename { id: id.into(), name: name.into() }).map(Outcome::done)
    }

    /// Set a view's viewpoint (`""` = none).
    pub fn set_viewpoint(&mut self, view: &str, viewpoint: &str) -> Result<(), EditError> {
        self.execute(Command::SetViewpoint { view: view.into(), viewpoint: viewpoint.into() }).map(Outcome::done)
    }

    pub fn set_documentation(&mut self, id: &str, text: &str) -> Result<(), EditError> {
        self.execute(Command::SetDocumentation { id: id.into(), text: text.into() }).map(Outcome::done)
    }

    pub fn set_purpose(&mut self, text: &str) -> Result<(), EditError> {
        self.execute(Command::SetPurpose { text: text.into() }).map(Outcome::done)
    }

    /// Archi's `NewPropertyCommand`: insert at `index` (`None` or out of range = append).
    pub fn add_property(&mut self, id: &str, index: Option<usize>, key: &str, value: &str) -> Result<(), EditError> {
        self.execute(Command::AddProperty { id: id.into(), index, key: key.into(), value: value.into() }).map(Outcome::done)
    }

    /// Archi's `RemovePropertyCommand`s for the given positions.
    pub fn remove_properties(&mut self, id: &str, indices: &[usize]) -> Result<(), EditError> {
        self.execute(Command::RemoveProperties { id: id.into(), indices: indices.to_vec(), expected: None }).map(Outcome::done)
    }

    pub fn set_property_key(&mut self, id: &str, index: usize, key: &str) -> Result<(), EditError> {
        self.execute(Command::SetPropertyKey { id: id.into(), index, key: key.into(), expected: None }).map(Outcome::done)
    }

    pub fn set_property_value(&mut self, id: &str, index: usize, value: &str) -> Result<(), EditError> {
        self.execute(Command::SetPropertyValue { id: id.into(), index, value: value.into(), expected: None }).map(Outcome::done)
    }

    /// Archi's `MovePropertyCommand`.
    pub fn move_property(&mut self, id: &str, from: usize, to: usize) -> Result<(), EditError> {
        self.execute(Command::MoveProperty { id: id.into(), from, to, expected: None }).map(Outcome::done)
    }

    /// `CreateBendpointCommand`: a new bendpoint at absolute view position `(x, y)`, inserted at `index`.
    pub fn create_bendpoint(&mut self, connection: &str, index: usize, x: i32, y: i32) -> Result<(), EditError> {
        self.execute(Command::CreateBendpoint { connection: connection.into(), index, x, y }).map(Outcome::done)
    }

    /// `MoveBendpointCommand`: bendpoint `index` to absolute view position `(x, y)`.
    pub fn move_bendpoint(&mut self, connection: &str, index: usize, x: i32, y: i32) -> Result<(), EditError> {
        self.execute(Command::MoveBendpoint { connection: connection.into(), index, x, y }).map(Outcome::done)
    }

    /// `DeleteBendpointCommand`.
    pub fn delete_bendpoint(&mut self, connection: &str, index: usize) -> Result<(), EditError> {
        self.execute(Command::DeleteBendpoint { connection: connection.into(), index }).map(Outcome::done)
    }

    /// Straighten a connection (all bendpoints removed in one step).
    pub fn clear_bendpoints(&mut self, connection: &str) -> Result<(), EditError> {
        self.execute(Command::ClearBendpoints { connection: connection.into() }).map(Outcome::done)
    }

    /// Appearance of diagram objects/connections; `None` = back to the default.
    pub fn set_appearance(&mut self, ids: &[String], key: &str, value: Option<&str>) -> Result<(), EditError> {
        self.execute(Command::SetAppearance { ids: owned(ids), key: key.into(), value: value.map(str::to_string) }).map(Outcome::done)
    }

    /// Archi's "Reset Image Aspect Ratio".
    pub fn reset_aspect_ratio(&mut self, ids: &[String]) -> Result<(), EditError> {
        self.execute(Command::ResetAspectRatio { ids: owned(ids) }).map(Outcome::done)
    }

    /// Delete diagram objects and/or connections from a view; the model is untouched.
    pub fn delete_from_view(&mut self, view: &str, ids: &[String]) -> Result<(), EditError> {
        self.execute(Command::DeleteFromView { view: view.into(), ids: owned(ids) }).map(Outcome::done)
    }

    /// Delete concepts from the model with Archi's cascade.
    pub fn delete_from_model(&mut self, ids: &[String]) -> Result<(), EditError> {
        self.execute(Command::DeleteFromModel { ids: owned(ids) }).map(Outcome::done)
    }

    /// Paste `clip` onto view `view`, moved by (`dx`, `dy`). Returns the new top-level objects.
    pub fn paste(&mut self, view: &str, clip: &Clip, dx: i32, dy: i32) -> Result<Vec<String>, EditError> {
        self.execute(Command::Paste { view: view.into(), clip: clip.clone(), dx, dy }).map(Outcome::ids)
    }

    pub fn align(&mut self, ids: &[String], align: Align) -> Result<(), EditError> {
        self.execute(Command::Align { ids: owned(ids), align }).map(Outcome::done)
    }

    pub fn match_size(&mut self, ids: &[String], what: Match) -> Result<(), EditError> {
        self.execute(Command::MatchSize { ids: owned(ids), what }).map(Outcome::done)
    }

    pub fn distribute(&mut self, ids: &[String], horizontal: bool) -> Result<(), EditError> {
        self.execute(Command::Distribute { ids: owned(ids), horizontal }).map(Outcome::done)
    }

    pub fn default_size(&mut self, ids: &[String]) -> Result<(), EditError> {
        self.execute(Command::DefaultSize { ids: owned(ids) }).map(Outcome::done)
    }

    pub fn reorder(&mut self, ids: &[String], order: Order) -> Result<(), EditError> {
        self.execute(Command::Reorder { ids: owned(ids), order }).map(Outcome::done)
    }

    /// Move the source (`source_end`) or target end of `connection` to diagram object `object`.
    pub fn reconnect(&mut self, connection: &str, object: &str, source_end: bool) -> Result<(), EditError> {
        self.execute(Command::Reconnect { connection: connection.into(), object: object.into(), source_end }).map(Outcome::done)
    }

    /// Set a relationship's source or target concept (jArchi `rel.source = x`).
    pub fn set_relationship_end(&mut self, relationship: &str, concept: &str, source_end: bool) -> Result<(), EditError> {
        self.execute(Command::SetRelationshipEnd { relationship: relationship.into(), concept: concept.into(), source_end }).map(Outcome::done)
    }

    /// New element in a folder (no view). Returns its id.
    pub fn create_concept(&mut self, kind: &str, name: &str, folder: Option<&str>) -> Result<String, EditError> {
        self.execute(Command::CreateConcept { kind: kind.into(), name: name.into(), folder: folder.map(str::to_string) }).map(Outcome::id)
    }

    /// New relationship between two concepts, checked with Archi's rules.
    pub fn create_relationship(&mut self, kind: &str, name: &str, source: &str, target: &str, folder: Option<&str>) -> Result<String, EditError> {
        let command = Command::CreateRelationship {
            kind: kind.into(),
            name: name.into(),
            source: source.into(),
            target: target.into(),
            folder: folder.map(str::to_string),
        };
        self.execute(command).map(Outcome::id)
    }

    /// New, empty ArchiMate view.
    pub fn create_view(&mut self, name: &str, folder: Option<&str>) -> Result<String, EditError> {
        self.execute(Command::CreateView { name: name.into(), folder: folder.map(str::to_string) }).map(Outcome::id)
    }

    /// A new view with what the Visualiser shows for `query` (Archi's Generate View).
    pub fn generate_view(&mut self, query: &VisualQuery, name: &str, viewpoint: &str) -> Result<String, EditError> {
        self.execute(Command::GenerateView { query: query.clone(), name: name.into(), viewpoint: viewpoint.into() }).map(Outcome::id)
    }

    /// New user folder at the end of `parent`'s sub-folders.
    pub fn create_folder(&mut self, parent: &str, name: &str) -> Result<String, EditError> {
        self.execute(Command::CreateFolder { parent: parent.into(), name: name.into() }).map(Outcome::id)
    }

    /// Move a concept, view or user folder into `folder` (same top-level folder).
    pub fn move_to_folder(&mut self, id: &str, folder: &str) -> Result<(), EditError> {
        self.execute(Command::MoveToFolder { id: id.into(), folder: folder.into() }).map(Outcome::done)
    }

    /// Put an element on a view without ARM (jArchi `view.add(element, x, y, w, h)`).
    pub fn add_element_to_view(&mut self, parent: &str, element: &str, b: Bounds) -> Result<String, EditError> {
        self.execute(Command::AddElementToView { parent: parent.into(), element: element.into(), bounds: b }).map(Outcome::id)
    }

    /// Show a relationship on a view between two of its objects (jArchi `view.add(relationship, src, tgt)`).
    pub fn add_relationship_to_view(&mut self, relationship: &str, source: &str, target: &str) -> Result<String, EditError> {
        self.execute(Command::AddRelationshipToView { relationship: relationship.into(), source: source.into(), target: target.into() }).map(Outcome::id)
    }

    pub fn delete_view(&mut self, id: &str) -> Result<(), EditError> {
        self.execute(Command::DeleteView { id: id.into() }).map(Outcome::done)
    }

    /// Delete a user folder with everything in it.
    pub fn delete_folder(&mut self, id: &str) -> Result<(), EditError> {
        self.execute(Command::DeleteFolder { id: id.into() }).map(Outcome::done)
    }

    /// Delete concepts, views and user folders as Archi's model tree does, in one step.
    pub fn delete_model_objects(&mut self, ids: &[String]) -> Result<(), EditError> {
        self.execute(Command::DeleteModelObjects { ids: owned(ids) }).map(Outcome::done)
    }

    /// Move concepts, views and user folders into `folder` as Archi's model tree does, in one step.
    pub fn move_items_to_folder(&mut self, ids: &[String], folder: &str) -> Result<(), EditError> {
        self.execute(Command::MoveItemsToFolder { ids: owned(ids), folder: folder.into() }).map(Outcome::done)
    }

    /// Change the type of elements or relationships, see [`Command::ChangeType`]. Returns the ids of the new concepts.
    pub fn change_type(&mut self, ids: &[String], kind: &str, convert: Option<&[String]>, note: bool) -> Result<Vec<String>, EditError> {
        self.execute(Command::ChangeType { ids: owned(ids), kind: kind.into(), convert: convert.map(owned), note }).map(Outcome::ids)
    }

    /// Delete one diagram object or connection from its view (with attached connections).
    pub fn delete_diagram_component(&mut self, id: &str) -> Result<(), EditError> {
        self.execute(Command::DeleteDiagramComponent { id: id.into() }).map(Outcome::done)
    }

    /// Replace a whole property list (jArchi `prop()` writes).
    pub fn set_properties(&mut self, id: &str, properties: Vec<Property>) -> Result<(), EditError> {
        self.execute(Command::SetProperties { id: id.into(), properties }).map(Outcome::done)
    }

    /// Set or remove any stored attribute (`None` = back to the default).
    pub fn set_attribute(&mut self, id: &str, key: &str, value: Option<&str>) -> Result<(), EditError> {
        self.execute(Command::SetAttribute { id: id.into(), key: key.into(), value: value.map(str::to_string) }).map(Outcome::done)
    }

    /// Set or clear (`""` or `None`) a feature of one object, like Archi's `FeatureCommand`.
    pub fn set_feature(&mut self, id: &str, name: &str, value: Option<&str>) -> Result<(), EditError> {
        self.execute(Command::SetFeature { ids: vec![id.into()], name: name.into(), value: value.map(str::to_string) }).map(Outcome::done)
    }

    /// Access type, influence strength, directed association, junction type or border type on
    /// several objects of one type, one undo step (`None` = the default; edit/attributes.rs).
    pub fn set_attributes(&mut self, ids: &[String], key: &str, value: Option<&str>) -> Result<(), EditError> {
        self.execute(Command::SetAttributes { ids: owned(ids), key: key.into(), value: value.map(str::to_string) }).map(Outcome::done)
    }

    /// New Group on a view or in a container.
    pub fn create_group(&mut self, parent: &str, x: i32, y: i32, width: i32, height: i32) -> Result<String, EditError> {
        self.execute(Command::CreateGroup { parent: parent.into(), x, y, width, height }).map(Outcome::id)
    }

    /// New Note.
    pub fn create_note(&mut self, parent: &str, x: i32, y: i32, width: i32, height: i32, text: &str) -> Result<String, EditError> {
        self.execute(Command::CreateNote { parent: parent.into(), x, y, width, height, text: text.into() }).map(Outcome::id)
    }

    /// New legend of the view.
    pub fn create_legend(&mut self, parent: &str, x: i32, y: i32, width: i32, height: i32) -> Result<String, EditError> {
        self.execute(Command::CreateLegend { parent: parent.into(), x, y, width, height }).map(Outcome::id)
    }

    /// The options of one or more legends.
    pub fn set_legend_options(&mut self, ids: &[String], options: LegendOptions) -> Result<(), EditError> {
        self.execute(Command::SetLegendOptions { ids: owned(ids), options }).map(Outcome::done)
    }

    /// A note's text.
    pub fn set_note_text(&mut self, id: &str, text: &str) -> Result<(), EditError> {
        self.execute(Command::SetNoteText { id: id.into(), text: text.into() }).map(Outcome::done)
    }

    /// Plain connection (no relationship) between two objects of one view.
    pub fn create_plain_connection(&mut self, source: &str, target: &str) -> Result<String, EditError> {
        self.execute(Command::CreatePlainConnection { source: source.into(), target: target.into() }).map(Outcome::id)
    }

    /// Magic Connector to empty space: a new element and a relationship from `source` to it, see
    /// [`Command::CreateElementAndConnection`]. Returns the element and the relationship, each with its figure.
    pub fn create_element_and_connection(
        &mut self,
        parent: &str,
        kind: &str,
        x: i32,
        y: i32,
        source: &str,
        relationship: &str,
    ) -> Result<Vec<Created>, EditError> {
        let command =
            Command::CreateElementAndConnection { parent: parent.into(), kind: kind.into(), x, y, source: source.into(), relationship: relationship.into() };
        self.execute(command).map(Outcome::created_many)
    }

    /// Format Painter: paste `format` (from [`Editor::copy_format`]) onto `target`, see [`Command::PasteFormat`].
    pub fn paste_format(&mut self, format: &FormatSource, target: &str) -> Result<(), EditError> {
        self.execute(Command::PasteFormat { format: format.clone(), target: target.into() }).map(Outcome::done)
    }

    /// Manhattan (`true`) or manual connection routing for a view, see [`Command::SetConnectionRouter`].
    pub fn set_connection_router(&mut self, view: &str, manhattan: bool) -> Result<(), EditError> {
        self.execute(Command::SetConnectionRouter { view: view.into(), manhattan }).map(Outcome::done)
    }

    /// Drop tree items on a view or figure, see [`Command::DropOnView`].
    pub fn drop_on_view(&mut self, parent: &str, items: &[String], x: i32, y: i32, connections: bool) -> Result<Vec<String>, EditError> {
        self.execute(Command::DropOnView { parent: parent.into(), items: owned(items), x, y, connections, relations: Vec::new() }).map(Outcome::ids)
    }

    /// Paste Special: `clip` onto `view` referring to the copied concepts, see [`Command::PasteSpecial`].
    pub fn paste_special(&mut self, view: &str, clip: &Clip, dx: i32, dy: i32) -> Result<Vec<String>, EditError> {
        self.execute(Command::PasteSpecial { view: view.into(), clip: clip.clone(), dx, dy }).map(Outcome::ids)
    }
}
