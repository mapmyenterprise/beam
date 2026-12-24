//! Import with a review (backlog 61): the plan, the matching, the conflicts, the decisions, and the way
//! into local and shared models. `import_review_random.rs` has the property tests.

mod common;
mod sync_net;

use archimate_core::compare::{ComparedField, ComparedKind, Comparison, ObjectChange, ObjectChangeKind};
use archimate_core::csv_import::CsvFiles;
use archimate_core::edit::{Command, EditError, Editor, IdGen, TxKind};
use archimate_core::import_review::{
    ConflictKind, ConflictOutcome, ImportConflict, ImportOutcome, ImportReview, ImportSelection, ImportSource, MatchPair, MatchReason, RejectRule,
    RejectedField, ReviewError, ReviewOptions,
};
use archimate_core::importer::ImportOptions;
use archimate_core::rules::Violation;
use archimate_core::{archive, from_archimate_xml, oef, to_archimate_xml, Bounds, Item, Model, Property};
use sync_net::{Net, BASIC};

fn fixture(name: &str) -> String {
    let path = format!("{}/../../tests/fixtures/{name}", env!("CARGO_MANIFEST_DIR"));
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path}: {e}"))
}

fn read(xml: &str) -> Model {
    from_archimate_xml(xml).unwrap()
}

fn basic() -> Editor {
    Editor::new(read(BASIC), 1)
}

/// The fixture as another model: every id is another one.
fn foreign() -> Editor {
    Editor::new(read(&BASIC.replace("id-", "f-")), 2)
}

fn element(m: &Model, name: &str) -> String {
    m.elements().find(|e| e.common.name.as_deref() == Some(name)).unwrap_or_else(|| panic!("no element {name}")).common.id.clone()
}

fn name_of(m: &Model, id: &str) -> Option<String> {
    m.element(id).and_then(|e| e.common.name.clone())
}

fn updating() -> ReviewOptions {
    ReviewOptions { update: true, ..Default::default() }
}

fn review(ed: &mut Editor, source: &Model, options: ReviewOptions) -> ImportReview {
    ed.review_import(ImportSource::Model(source.clone()), options).unwrap()
}

fn csv(elements: &str, relations: &str, properties: &str) -> ImportSource {
    let table = |header: &str, rows: &str| (!rows.is_empty()).then(|| format!("{header}\n{rows}\n"));
    ImportSource::Csv(CsvFiles {
        elements: table("ID,Type,Name,Documentation,Specialization", elements),
        relations: table("ID,Type,Name,Documentation,Source,Target,Specialization", relations),
        properties: table("ID,Key,Value", properties),
    })
}

fn change<'c>(c: &'c Comparison, id: &str) -> Option<&'c ObjectChange> {
    c.changes.iter().find(|c| c.id == id)
}

/// The conflicts as (kind, outcome, name, what it needs).
fn told(conflicts: &[ImportConflict]) -> Vec<(ConflictKind, ConflictOutcome, Option<&str>, Vec<&str>)> {
    conflicts.iter().map(|c| (c.kind, c.outcome, c.name.as_deref(), c.needs.iter().map(|n| n.name.as_deref().unwrap_or(&n.id)).collect())).collect()
}

fn reject(ids: &[&str]) -> ImportSelection {
    ImportSelection { reject: ids.iter().map(|id| id.to_string()).collect(), ..Default::default() }
}

fn property(key: &str, value: &str) -> Property {
    Property { key: Some(key.into()), value: Some(value.into()) }
}

// ───────────────────────── the plan, and Archi's import ─────────────────────────

/// Everything accepted, matched by id: today's import, for each of its fixtures.
#[test]
fn everything_accepted_is_todays_import_of_every_fixture() {
    let models = ["exchange/merge-source.archimate", "notation.archimate", "junctions.archimate", "conn-to-conn.archimate", "conn-from-conn.archimate"];
    let more = ["labels.archimate", "view-references.archimate", "tree-order.archimate", "notation-extras.archimate", "legend-all.archimate"];
    for name in models.into_iter().chain(more) {
        let source = read(&fixture(name));
        for (update, update_all) in [(false, false), (true, false), (true, true)] {
            let mut today = basic();
            let status = today.import_model(&source, ImportOptions { update, update_all }).unwrap();
            let mut ed = basic();
            let options = ReviewOptions { source: name.into(), update, update_all, ..Default::default() };
            let plan = review(&mut ed, &source, options);
            assert_eq!(to_archimate_xml(ed.model()), to_archimate_xml(&read(BASIC)), "{name}: planning changes nothing");
            // Beam does not import sketches and canvases, nor (with a review) references to them.
            let sketches = name.starts_with("view-references");
            assert_eq!((ed.version(), plan.plan().conflicts.is_empty()), (0, !sketches), "{name}");
            assert_eq!(plan.plan().comparison.after.elements as usize, today.model().elements().count());
            let done = ed.apply_import(&plan, &ImportSelection::default()).unwrap();
            assert_eq!(to_archimate_xml(ed.model()) == to_archimate_xml(today.model()), !sketches, "{name}, {update} {update_all}");
            assert_eq!(done.status, status.iter().map(|s| s.message()).collect::<Vec<_>>(), "{name}");
            assert!(done.left_out.is_empty());

            let mut ed = basic();
            let plan = review(&mut ed, &source, ReviewOptions { update, update_all, ..Default::default() });
            ed.apply_import(&plan, &ImportSelection { as_archi: true, ..Default::default() }).unwrap();
            assert_eq!(to_archimate_xml(ed.model()), to_archimate_xml(today.model()), "{name}, as Archi");
        }
    }
}

/// The ids of new rows and specializations are random: they are numbered in the order they come.
fn without_new_ids(m: &Model) -> String {
    let mut xml = to_archimate_xml(m);
    let known = [BASIC, &fixture("exchange/csv-update/elements.csv"), &fixture("exchange/csv-update/relations.csv")].concat();
    let ids: Vec<String> = xml.match_indices("id-").filter_map(|(i, _)| xml.get(i..i + 35)).map(str::to_string).collect();
    for (n, id) in ids.iter().filter(|id| id[3..].chars().all(|c| c.is_ascii_hexdigit()) && !known.contains(*id)).enumerate() {
        xml = xml.replace(id, &format!("new-{n}"));
    }
    xml
}

#[test]
fn everything_accepted_is_todays_csv_import() {
    let dir = "exchange/csv-update";
    let files = CsvFiles {
        elements: Some(fixture(&format!("{dir}/elements.csv"))),
        relations: Some(fixture(&format!("{dir}/relations.csv"))),
        properties: Some(fixture(&format!("{dir}/properties.csv"))),
    };
    let mut today = basic();
    today.import_csv(&files).unwrap();
    for as_archi in [false, true] {
        let mut ed = basic();
        let plan = ed.review_import(ImportSource::Csv(files.clone()), ReviewOptions::default()).unwrap();
        assert!(plan.plan().conflicts.is_empty() && !plan.plan().comparison.changes.is_empty());
        ed.apply_import(&plan, &ImportSelection { as_archi, ..Default::default() }).unwrap();
        assert_eq!(without_new_ids(ed.model()), without_new_ids(today.model()));
        // What a CSV file cannot say is no change: only the objects of its rows are.
        assert!(plan.plan().comparison.views.is_empty());
    }
}

#[test]
fn an_open_exchange_file_can_be_reviewed_too() {
    let mut ed = basic();
    let source = oef::import_oef(&fixture("exchange/merge-source.xml"), &mut IdGen::new(3)).unwrap();
    let options = ReviewOptions { source: "other.xml".into(), ..updating() };
    let plan = ed.review_import(ImportSource::OpenExchange(source), options).unwrap();
    // The exchange format keeps the ids of concepts: they are found again.
    assert!(plan.plan().matched_by_id > 20, "{}", plan.plan().matched_by_id);
    assert!(plan
        .plan()
        .comparison
        .changes
        .iter()
        .any(|c| c.change == ObjectChangeKind::Added && c.after.as_ref().unwrap().name.as_deref() == Some("Payment Gateway")));
    ed.apply_import(&plan, &ImportSelection::default()).unwrap();
    assert_eq!(ed.history().undo.as_deref(), Some("Import Open Exchange File: other.xml"));
}

#[test]
fn the_plan_tells_each_field_before_and_after() {
    let mut source = basic();
    let customer = element(source.model(), "Customer");
    source.rename(&customer, "Client").unwrap();
    source.set_documentation(&customer, "New text").unwrap();
    let mut ed = basic();
    let plan = review(&mut ed, source.model(), updating());
    assert_eq!(plan.plan().comparison.changes.len(), 1);
    let c = &plan.plan().comparison.changes[0];
    assert_eq!((c.id.as_str(), c.object, c.change), (customer.as_str(), ComparedKind::Element, ObjectChangeKind::Changed));
    let fields: Vec<_> = c.fields.iter().map(|f| (f.field, f.before.as_deref(), f.after.as_deref())).collect();
    assert_eq!(fields[0], (ComparedField::Name, Some("Customer"), Some("Client")));
    assert_eq!((fields[1].0, fields[1].2), (ComparedField::Documentation, Some("New text")));
    // Without "update" Archi leaves what exists alone.
    assert!(review(&mut ed, source.model(), ReviewOptions::default()).plan().comparison.changes.is_empty());
}

#[test]
fn an_import_is_one_step_named_after_its_file() {
    let mut ed = basic();
    let source = read(&fixture("exchange/merge-source.archimate"));
    for (name, label) in [("crm.archimate", "Import Model: crm.archimate"), ("", "Import Model"), ("a\nb\u{0}", "Import Model: ab")] {
        let plan = review(&mut ed, &source, ReviewOptions { source: name.into(), ..updating() });
        assert_eq!(plan.plan().label, label);
    }
    // Never longer than a shared model takes.
    let plan = review(&mut ed, &source, ReviewOptions { source: "€".repeat(300), ..updating() });
    assert!(plan.plan().label.len() <= 200 && plan.plan().label.ends_with('€'));
    let before = ed.model().clone();
    ed.apply_import(&plan, &ImportSelection::default()).unwrap();
    assert_eq!((ed.version(), ed.log()[0].label.as_str(), ed.log()[0].kind), (1, plan.plan().label.as_str(), TxKind::Replace));
    let added = element(ed.model(), "Payment Gateway");
    assert_eq!(ed.object_history(&added)[0].label, plan.plan().label);
    ed.undo().unwrap();
    assert!(*ed.model() == before);
}

// ───────────────────────── matching ─────────────────────────

#[test]
fn a_model_from_elsewhere_is_matched_by_type_and_name_and_says_why() {
    let mut source = foreign();
    let customer = element(source.model(), "Customer");
    let new = source.create_concept("BusinessRole", "Auditor", None).unwrap();
    source.create_relationship("AssociationRelationship", "", &new, &customer, None).unwrap();
    source.set_documentation(&customer, "From elsewhere").unwrap();
    let mut ed = basic();
    let plain = review(&mut ed, source.model(), updating());
    assert_eq!((plain.plan().matched_by_id, plain.plan().comparison.after.elements), (0, 13 + 14));

    let plan = review(&mut ed, source.model(), ReviewOptions { by_name: true, ..updating() });
    let p = plan.plan();
    let here = element(ed.model(), "Customer");
    let found = p.matches.iter().find(|m| m.imported == customer).unwrap();
    assert_eq!((found.existing.as_str(), found.reason, found.name.as_deref()), (here.as_str(), MatchReason::Name, Some("Customer")));
    let of = |reason| p.matches.iter().filter(|m| m.reason == reason).count();
    // 12 named elements and 2 views; the relationships by their ends, but for the one at the junction,
    // which has no name.
    assert_eq!((of(MatchReason::Name), of(MatchReason::Ends)), (14, 8), "{:#?}", p.matches);
    assert_eq!(change(&p.comparison, &here).unwrap().fields[0].after.as_deref(), Some("From elsewhere"));
    ed.apply_import(&plan, &ImportSelection::default()).unwrap();
    // The new relationship leads to the customer that was here.
    let r = ed.model().relationships().find(|r| r.source == new).unwrap();
    assert_eq!(r.target, here);
    assert_eq!(ed.model().elements().filter(|e| e.common.name.as_deref() == Some("Customer")).count(), 1);
}

#[test]
fn folders_and_relationships_on_relationships_are_matched() {
    let build = |ed: &mut Editor| {
        let business = ed.model().folders[1].common.id.clone();
        let folder = ed.create_folder(&business, "Partners").unwrap();
        let inner = ed.create_folder(&folder, "Banks").unwrap();
        let bank = ed.create_concept("BusinessActor", "Bank", Some(&inner)).unwrap();
        let shop = element(ed.model(), "Shop App");
        let first = ed.create_relationship("AssociationRelationship", "", &bank, &shop, None).unwrap();
        ed.create_relationship("AssociationRelationship", "about", &element(ed.model(), "Buyer"), &first, None).unwrap()
    };
    let (mut ed, mut source) = (basic(), foreign());
    let second = build(&mut ed);
    let theirs = build(&mut source);
    let source = read(&to_archimate_xml(source.model()).replace(&theirs, "x-second"));
    let plan = review(&mut ed, &source, ReviewOptions { by_name: true, ..updating() });
    let folders: Vec<_> = plan.plan().matches.iter().filter(|m| m.reason == MatchReason::Folder).map(|m| m.name.as_deref().unwrap()).collect();
    assert_eq!(folders, ["Partners", "Banks"]);
    assert!(plan.plan().matches.iter().any(|m| m.imported == "x-second" && m.existing == second && m.reason == MatchReason::Ends));
    // The junction has no name, so it and its relationship are new; no folder is.
    assert!(plan.plan().comparison.changes.iter().all(|c| c.object != ComparedKind::Folder));
}

#[test]
fn a_property_serves_as_the_key() {
    let mut ed = basic();
    let (customer, buyer) = (element(ed.model(), "Customer"), element(ed.model(), "Buyer"));
    for (id, key) in [(&customer, "C-1"), (&buyer, "C-2")] {
        ed.set_properties(id, vec![property("CMDB", key)]).unwrap();
    }
    let mut source = Editor::new(archimate_core::edit::empty_model(&mut IdGen::new(80), None), 99);
    let make = |source: &mut Editor, kind: &str, name: &str, key: &str| {
        let id = source.create_concept(kind, name, None).unwrap();
        source.set_properties(&id, vec![property("CMDB", key)]).unwrap();
        id
    };
    let renamed = make(&mut source, "BusinessActor", "Client", "C-1");
    let other_type = make(&mut source, "Node", "Buyer", "C-2");
    let unknown = make(&mut source, "Node", "Server", "C-3");
    let again = make(&mut source, "BusinessActor", "Client again", "C-1");
    let options = ReviewOptions { key_property: Some("CMDB".into()), ..updating() };
    let plan = review(&mut ed, source.model(), options.clone());
    let p = plan.plan();
    assert_eq!(
        p.matches.iter().map(|m| (m.imported.as_str(), m.existing.as_str(), m.reason)).collect::<Vec<_>>(),
        [(renamed.as_str(), customer.as_str(), MatchReason::Property)]
    );
    let find = |kind| p.conflicts.iter().find(|c| c.kind == kind).unwrap_or_else(|| panic!("{kind:?} in {:#?}", p.conflicts));
    let c = find(ConflictKind::DifferentType);
    assert_eq!((c.id.as_str(), c.existing.as_deref(), c.outcome), (other_type.as_str(), Some(buyer.as_str()), ConflictOutcome::AddedAsNew));
    // Two imported objects that would be the same one here: the first is, the second is new.
    let c = find(ConflictKind::DuplicateMatch);
    assert_eq!((c.id.as_str(), c.existing.as_deref(), c.needs[0].id.as_str()), (again.as_str(), Some(customer.as_str()), renamed.as_str()));
    ed.apply_import(&plan, &ImportSelection::default()).unwrap();
    assert_eq!(name_of(ed.model(), &customer).as_deref(), Some("Client"));
    assert_eq!(ed.model().elements().count(), 13 + 3);
    assert!(ed.model().element(&unknown).is_some());

    // The user can say that the key lies.
    let plan = review(&mut ed, source.model(), ReviewOptions { apart: vec![renamed.clone()], ..options });
    assert!(plan.plan().matches.iter().all(|m| m.imported != renamed));
}

#[test]
fn a_name_that_is_there_several_times_is_not_guessed() {
    let mut ed = basic();
    let twins = [0, 1].map(|_| ed.create_concept("Node", "Twin", None).unwrap());
    let mut source = foreign();
    let twin = source.create_concept("Node", "Twin", None).unwrap();
    let options = ReviewOptions { by_name: true, ..updating() };
    let plan = review(&mut ed, source.model(), options.clone());
    let c = plan.plan().conflicts.iter().find(|c| c.kind == ConflictKind::AmbiguousMatch).unwrap();
    assert_eq!((c.id.as_str(), c.parts, c.outcome), (twin.as_str(), 2, ConflictOutcome::AddedAsNew));
    assert_eq!(c.needs.iter().map(|n| n.id.as_str()).collect::<Vec<_>>(), twins);
    // The user says which one it is.
    let confirmed = vec![MatchPair { imported: twin.clone(), existing: twins[1].clone() }];
    let plan = ed.review_again(&plan, ReviewOptions { confirmed, ..options }).unwrap();
    assert!(plan.plan().conflicts.iter().all(|c| c.kind != ConflictKind::AmbiguousMatch));
    assert!(plan.plan().matches.iter().any(|m| m.imported == twin && m.existing == twins[1] && m.reason == MatchReason::Confirmed));
}

#[test]
fn similar_names_are_suggested_and_never_applied() {
    let mut ed = basic();
    let here = [("ApplicationComponent", "Customer Portal"), ("ApplicationComponent", "Server 1"), ("Node", "Customer Portal")];
    let ids = here.map(|(kind, name)| ed.create_concept(kind, name, None).unwrap());
    let mut source = Editor::new(archimate_core::edit::empty_model(&mut IdGen::new(80), None), 99);
    let named = ["customer-portal", "Costumer Portal", "Server 2", "Something else", "Kundenportal"];
    let theirs = named.map(|name| source.create_concept("ApplicationComponent", name, None).unwrap());
    let options = ReviewOptions { similar_names: true, ..updating() };
    let plan = review(&mut ed, source.model(), options.clone());
    let p = plan.plan();
    let suggested: Vec<_> = p.suggestions.iter().map(|s| (s.name.as_str(), s.similar.iter().map(|x| x.id.as_str()).collect::<Vec<_>>())).collect();
    assert_eq!(suggested, [("customer-portal", vec![ids[0].as_str()]), ("Costumer Portal", vec![ids[0].as_str()])]);
    assert_eq!(p.suggestions[0].similar[0].percent, 100);
    assert!((60..100).contains(&p.suggestions[1].similar[0].percent), "{}", p.suggestions[1].similar[0].percent);
    assert!(p.matches.is_empty() && p.comparison.counts[0].added == 5, "a suggestion is not a match");

    let confirm = |i: usize| MatchPair { imported: theirs[i].clone(), existing: ids[0].clone() };
    let plan = ed.review_again(&plan, ReviewOptions { confirmed: vec![confirm(1)], ..options.clone() }).unwrap();
    assert_eq!(plan.plan().matches.len(), 1);
    assert_eq!(change(&plan.plan().comparison, &ids[0]).unwrap().fields[0].after.as_deref(), Some("Costumer Portal"));
    // Confirmed twice for one object: the first counts, the other is a conflict.
    let plan = ed.review_again(&plan, ReviewOptions { confirmed: vec![confirm(1), confirm(0)], ..options.clone() }).unwrap();
    assert_eq!((plan.plan().matches.len(), plan.plan().conflicts[0].kind), (1, ConflictKind::DuplicateMatch));
    let wrong = MatchPair { imported: "nobody".into(), existing: ids[0].clone() };
    let refused = ed.review_again(&plan, ReviewOptions { confirmed: vec![wrong], ..options });
    assert_eq!(refused.err(), Some(ReviewError::UnknownMatch { id: "nobody".into() }));
}

// ───────────────────────── conflicts ─────────────────────────

#[test]
fn an_id_of_another_type_is_left_out_with_what_needs_it() {
    let mut source = basic();
    let (customer, shop) = (element(source.model(), "Customer"), element(source.model(), "Shop App"));
    let link = source.create_relationship("AssociationRelationship", "link", &customer, &shop, None).unwrap();
    let source = read(&to_archimate_xml(source.model()).replace(r#"archimate:BusinessActor" name="Customer""#, r#"archimate:Node" name="Customer""#));
    let mut ed = basic();
    // Archi refuses the whole file.
    let error = ed.import_model(&source, ImportOptions::default()).unwrap_err().to_string();
    assert_eq!(error, format!("Found object with same id but different class: {customer}"));
    let plan = review(&mut ed, &source, ReviewOptions::default());
    let as_archi = ed.apply_import(&plan, &ImportSelection { as_archi: true, ..Default::default() });
    assert_eq!(as_archi, Err(ReviewError::Import { message: error }));
    assert_eq!(
        told(&plan.plan().conflicts),
        [
            (ConflictKind::DifferentType, ConflictOutcome::LeftOut, Some("Customer"), vec![]),
            (ConflictKind::DanglingReference, ConflictOutcome::LeftOut, Some("link"), vec!["Customer"]),
        ]
    );
    let c = &plan.plan().conflicts;
    assert_eq!((c[0].imported.as_deref(), c[0].existing.as_deref()), (Some(customer.as_str()), Some(customer.as_str())));
    assert_eq!((c[1].id.as_str(), c[1].needs[0].id.as_str()), (link.as_str(), customer.as_str()));
    assert!(plan.plan().comparison.changes.is_empty());
}

#[test]
fn what_archi_would_refuse_to_draw_is_left_out() {
    let mut ed = basic();
    let (customer, shop) = (element(ed.model(), "Customer"), element(ed.model(), "Shop App"));
    let mut source = basic();
    let wrong = source.create_relationship("AssociationRelationship", "wrong", &customer, &shop, None).unwrap();
    let on_it = source.create_relationship("AssociationRelationship", "on it", &element(ed.model(), "Buyer"), &wrong, None).unwrap();
    let source = read(
        &to_archimate_xml(source.model()).replace(r#"archimate:AssociationRelationship" name="wrong""#, r#"archimate:CompositionRelationship" name="wrong""#),
    );
    let plan = review(&mut ed, &source, ReviewOptions::default());
    assert_eq!(
        told(&plan.plan().conflicts),
        [
            (ConflictKind::DanglingReference, ConflictOutcome::LeftOut, Some("on it"), vec!["wrong"]),
            (ConflictKind::InvalidRelationship, ConflictOutcome::LeftOut, Some("wrong"), vec![]),
        ]
    );
    assert_eq!(plan.plan().conflicts[1].violation, Some(Violation::NotAllowed));
    assert!(plan.plan().comparison.changes.is_empty());
    // Archi's importer does not ask its rules.
    ed.apply_import(&plan, &ImportSelection { as_archi: true, ..Default::default() }).unwrap();
    assert!([&wrong, &on_it].iter().all(|id| ed.model().relationships().any(|r| r.common.id == **id)));
}

#[test]
fn a_junction_keeps_one_type_and_a_changed_relationship_its_ends() {
    let mut ed = basic();
    let junction = ed.model().elements().find(|e| e.kind == "Junction").unwrap().common.id.clone();
    let process = element(ed.model(), "Place Order");
    // A triggering relationship leads to the junction here; the file has a flow from it.
    let mut other = basic();
    let xml = to_archimate_xml(other.model()).replace("TriggeringRelationship", "FlowRelationship");
    other = Editor::new(read(&xml), 4);
    let flow = other.create_relationship("FlowRelationship", "flow", &junction, &process, None).unwrap();
    let fitting = read(&to_archimate_xml(other.model()).replace(r#"FlowRelationship" id="id-91d8"#, r#"TriggeringRelationship" id="id-91d8"#));
    let plan = review(&mut ed, &fitting, updating());
    assert_eq!(told(&plan.plan().conflicts), [(ConflictKind::InvalidRelationship, ConflictOutcome::LeftOut, Some("flow"), vec![])]);
    // The relationship itself is not in the plan: the conflict names what it connects.
    let ends: Vec<_> = plan.plan().conflicts[0].ends.iter().map(|e| (e.id.as_str(), e.name.as_deref())).collect();
    assert_eq!(ends, [(junction.as_str(), Some("")), (process.as_str(), Some("Place Order"))]);
    assert!(matches!(&plan.plan().conflicts[0].violation, Some(Violation::JunctionMixedTypes { junction: j, .. }) if *j == junction));
    assert!(!plan.plan().comparison.changes.iter().any(|c| c.id == flow));

    // An existing relationship that would get ends Archi does not allow keeps its own; its name comes in.
    let mut source = basic();
    let assigned = source.model().relationships().find(|r| r.common.name.as_deref() == Some("performs")).unwrap().common.id.clone();
    source.rename(&assigned, "does").unwrap();
    let goal = element(source.model(), "Grow Revenue");
    let from = source.model().relationships().find(|r| r.common.id == assigned).unwrap().target.clone();
    let mut m = source.model().clone();
    m.folders.iter_mut().flat_map(|f| &mut f.items).for_each(|i| {
        if let Item::Relationship(r) = i {
            if r.common.id == assigned {
                r.target = goal.clone();
            }
        }
        if let Item::Diagram(d) = i {
            d.children.clear();
        }
    });
    let plan = review(&mut ed, &m, updating());
    assert_eq!(told(&plan.plan().conflicts), [(ConflictKind::InvalidRelationship, ConflictOutcome::EndsKept, Some("does"), vec![])]);
    ed.apply_import(&plan, &ImportSelection::default()).unwrap();
    let r = ed.model().relationships().find(|r| r.common.id == assigned).unwrap();
    assert_eq!((r.common.name.as_deref(), r.target.as_str()), (Some("does"), from.as_str()));
}

#[test]
fn references_to_nothing_in_the_file_are_conflicts() {
    let mut source = basic();
    let view = source.create_view("Broken", None).unwrap();
    let node = source.create_concept("Node", "New node", None).unwrap();
    let figure = source.add_element_to_view(&view, &node, Bounds::default()).unwrap();
    let shown = source.add_element_to_view(&view, &element(source.model(), "Customer"), Bounds::default()).unwrap();
    source.create_plain_connection(&shown, &figure).unwrap();
    // The node itself is not in the file.
    let xml = to_archimate_xml(source.model());
    let line = xml.lines().find(|l| l.contains("New node")).unwrap();
    let source = read(&xml.replace(line, ""));
    let mut ed = basic();
    assert!(ed.import_model(&source, ImportOptions::default()).unwrap_err().to_string().starts_with("Could not find concept in target"));
    let plan = review(&mut ed, &source, ReviewOptions::default());
    let c = &plan.plan().conflicts[0];
    assert_eq!((c.kind, c.outcome, c.id.as_str(), c.parts), (ConflictKind::DanglingReference, ConflictOutcome::PartsLeftOut, view.as_str(), 2));
    assert_eq!(c.needs[0].id, node);
    ed.apply_import(&plan, &ImportSelection::default()).unwrap();
    let d = ed.model().diagrams().find(|d| d.common.id == view).unwrap();
    assert_eq!((d.children.len(), d.children[0].source_connections.len(), d.children[0].common.id.as_str()), (1, 0, shown.as_str()));
}

#[test]
fn csv_rows_are_matched_and_their_conflicts_told() {
    let mut ed = basic();
    let (customer, order) = (element(ed.model(), "Customer"), element(ed.model(), "Order"));
    let source = csv(
        &format!(",BusinessActor,Customer,Without an id,\n{order},Node,Order,,\nnew,Node,New,,\nnew,Node,Newer,,"),
        &format!("r1,AssociationRelationship,,,new,nowhere,\nr2,CompositionRelationship,,,new,{customer},\nr3,AssociationRelationship,ok,,new,{customer},"),
        "gone,a,b\nnew,owner,me",
    );
    let archi = ed.review_import(source.clone(), ReviewOptions::default()).unwrap();
    // By id only, the row without one is a second customer.
    assert_eq!(archi.plan().comparison.after.elements, 13 + 2);
    let as_archi = ed.apply_import(&archi, &ImportSelection { as_archi: true, ..Default::default() });
    assert!(matches!(as_archi, Err(ReviewError::Import { message }) if message.starts_with("Found concept with same id but different class")));

    let plan = ed.review_import(source, ReviewOptions { by_name: true, ..Default::default() }).unwrap();
    let p = plan.plan();
    assert_eq!((p.matches.len(), p.matches[0].existing.as_str(), p.matches[0].reason), (1, customer.as_str(), MatchReason::Name));
    assert_eq!(change(&p.comparison, &customer).unwrap().fields[0].after.as_deref(), Some("Without an id"));
    assert_eq!(
        told(&p.conflicts),
        [
            (ConflictKind::DifferentType, ConflictOutcome::LeftOut, Some("Order"), vec![]),
            (ConflictKind::DuplicateMatch, ConflictOutcome::LaterWins, Some("Newer"), vec![]),
            (ConflictKind::DanglingReference, ConflictOutcome::LeftOut, None, vec!["gone"]),
            (ConflictKind::DanglingReference, ConflictOutcome::LeftOut, None, vec!["nowhere"]),
            (ConflictKind::InvalidRelationship, ConflictOutcome::LeftOut, None, vec![]),
        ]
    );
    let ends = |i: usize| p.conflicts[i].ends.iter().map(|e| e.name.as_deref()).collect::<Vec<_>>();
    assert_eq!((ends(0), ends(3), ends(4)), (vec![], vec![Some("Newer"), None], vec![Some("Newer"), Some("Customer")]));
    ed.apply_import(&plan, &ImportSelection::default()).unwrap();
    assert_eq!(name_of(ed.model(), "new").as_deref(), Some("Newer"));
    assert_eq!(ed.model().relationships().filter(|r| r.common.id.starts_with('r')).map(|r| r.common.id.as_str()).collect::<Vec<_>>(), ["r3"]);
    // What cannot be read at all still ends the import, in Archi's words.
    let broken = ed.review_import(csv("x,Nonsense,X,,", "", ""), ReviewOptions::default());
    assert_eq!(broken.err(), Some(ReviewError::Import { message: "Type should be of ArchiMate element type".into() }));
}

/// A relationship in a sub-folder gets other ends by CSV: Archi makes a new object with its id, and
/// that one's ends count (csv-format.md §4.4).
#[test]
fn a_csv_row_gives_a_relationship_in_a_sub_folder_other_ends() {
    let mut ed = basic();
    let relations = ed.model().folders.iter().find(|f| f.kind.as_deref() == Some("relations")).unwrap().common.id.clone();
    let folder = ed.create_folder(&relations, "Sub").unwrap();
    let (customer, shop, buyer) = (element(ed.model(), "Customer"), element(ed.model(), "Shop App"), element(ed.model(), "Buyer"));
    let r = ed.create_relationship("AssociationRelationship", "r", &customer, &shop, Some(&folder)).unwrap();
    let ImportSource::Csv(files) = csv("", &format!("{r},AssociationRelationship,r,,{customer},{buyer},"), "") else { unreachable!() };
    ed.import_csv(&files).unwrap();
    let now = ed.model().relationships().find(|x| x.common.id == r).unwrap();
    assert_eq!((now.source.as_str(), now.target.as_str()), (customer.as_str(), buyer.as_str()));
    assert_eq!(ed.indexed().parent(&r), Some(relations.as_str()));
}

#[test]
fn with_a_base_the_plan_says_who_changed_what() {
    let mut ed = basic();
    let file = ed.model().clone();
    let names = ["Customer", "Buyer", "Order", "Place Order", "Sales"];
    let ids = names.map(|n| element(ed.model(), n));
    // In the file since then.
    let mut theirs = Editor::new(file, 5);
    theirs.rename(&ids[0], "Client").unwrap();
    theirs.rename(&ids[1], "Purchaser").unwrap();
    theirs.set_documentation(&ids[3], "Changed there").unwrap();
    // Here since then.
    ed.rename(&ids[0], "Consumer").unwrap();
    ed.rename(&ids[2], "Purchase").unwrap();
    ed.delete_from_model(&[ids[3].clone(), ids[4].clone()]).unwrap();
    let kinds = |review: &ImportReview| {
        let mut out: Vec<_> = review.plan().conflicts.iter().filter(|c| c.object == ComparedKind::Element).map(|c| (c.kind, c.id.clone(), c.field)).collect();
        out.sort();
        out
    };
    let plan = review(&mut ed, theirs.model(), updating());
    assert!(kinds(&plan).is_empty(), "without a base nobody can tell");
    let plan = ed.review_again(&plan, ReviewOptions { base_version: Some(0), ..updating() }).unwrap();
    assert_eq!(
        kinds(&plan),
        [
            (ConflictKind::ChangedHere, ids[2].clone(), Some(ComparedField::Name)),
            (ConflictKind::ChangedOnBoth, ids[0].clone(), Some(ComparedField::Name)),
            (ConflictKind::DeletedHere, ids[4].clone(), None),
            (ConflictKind::DeletedHereChangedThere, ids[3].clone(), None),
        ]
    );
    // Only a hint: the plan is the same, and it can be applied.
    ed.apply_import(&plan, &ImportSelection::default()).unwrap();
    assert_eq!(name_of(ed.model(), &ids[0]).as_deref(), Some("Client"));
    let refused = ed.review_again(&plan, ReviewOptions { base_version: Some(99), ..updating() });
    assert_eq!(refused.err(), Some(ReviewError::NoBase));
}

// ───────────────────────── deciding ─────────────────────────

/// A source that changes the customer in several ways, and adds a folder with a role in it, a
/// relationship between the two, and a view that shows them.
struct Case {
    source: Model,
    customer: String,
    folder: String,
    role: String,
    link: String,
    view: String,
}

fn case() -> Case {
    let mut ed = basic();
    let customer = element(ed.model(), "Customer");
    ed.rename(&customer, "Client").unwrap();
    ed.set_documentation(&customer, "Theirs").unwrap();
    ed.set_properties(&customer, vec![property("a", "1"), property("b", "2")]).unwrap();
    let business = ed.model().folders[1].common.id.clone();
    let folder = ed.create_folder(&business, "New folder").unwrap();
    let role = ed.create_concept("BusinessRole", "New role", Some(&folder)).unwrap();
    let link = ed.create_relationship("AssignmentRelationship", "new link", &customer, &role, None).unwrap();
    let view = ed.create_view("New view", None).unwrap();
    let [a, b] = [&customer, &role].map(|e| ed.add_element_to_view(&view, e, Bounds::default()).unwrap());
    ed.add_relationship_to_view(&link, &a, &b).unwrap();
    Case { source: ed.model().clone(), customer, folder, role, link, view }
}

fn decided(case: &Case, selection: ImportSelection) -> (Editor, ImportOutcome) {
    let mut ed = basic();
    let plan = review(&mut ed, &case.source, updating());
    assert!(plan.plan().conflicts.is_empty());
    let checked = ed.check_import(&plan, &selection).unwrap();
    let outcome = ed.apply_import(&plan, &selection).unwrap();
    assert_eq!(checked, outcome);
    (ed, outcome)
}

#[test]
fn a_rejected_element_takes_what_needs_it_along_and_says_so() {
    let c = case();
    let (ed, outcome) = decided(&c, reject(&[&c.role]));
    let at = ed.indexed();
    assert!(at.element(&c.role).is_none() && at.relationship(&c.link).is_none());
    assert_eq!(at.diagram(&c.view).unwrap().children.len(), 1);
    assert_eq!(
        told(&outcome.left_out),
        [
            (ConflictKind::DanglingReference, ConflictOutcome::LeftOut, Some("new link"), vec!["New role"]),
            (ConflictKind::DanglingReference, ConflictOutcome::PartsLeftOut, Some("New view"), vec!["New role", "new link"]),
        ]
    );
    assert_eq!(outcome.left_out[1].parts, 2);
    // The rest came in.
    assert_eq!(name_of(ed.model(), &c.customer).as_deref(), Some("Client"));
}

#[test]
fn a_rejected_folder_gives_its_contents_to_the_one_around_it() {
    let c = case();
    let (ed, outcome) = decided(&c, reject(&[&c.folder]));
    let business = ed.model().folders[1].common.id.as_str();
    assert!(outcome.left_out.is_empty() && ed.indexed().folder(&c.folder).is_none());
    assert_eq!(ed.indexed().parent(&c.role), Some(business));
}

#[test]
fn single_fields_can_be_rejected() {
    let c = case();
    let before = basic();
    let old = before.model().element(&c.customer).unwrap().common.clone();
    let field = |field, key: Option<&str>| RejectedField { id: c.customer.clone(), field, key: key.map(str::to_string) };
    let fields = vec![field(ComparedField::Name, None), field(ComparedField::Property, Some("b"))];
    let (ed, _) = decided(&c, ImportSelection { fields, ..Default::default() });
    let now = &ed.model().element(&c.customer).unwrap().common;
    assert_eq!((&now.name, now.documentation.as_deref()), (&old.name, Some("Theirs")));
    let keys: Vec<_> = now.properties.iter().map(|p| p.key.as_deref().unwrap()).collect();
    assert!(keys.contains(&"a") && !keys.contains(&"b"), "{keys:?}");
    // Every field rejected is the object rejected.
    let plan = review(&mut basic(), &c.source, updating());
    let fields = change(&plan.plan().comparison, &c.customer).unwrap().fields.iter().map(|f| field(f.field, f.key.as_deref())).collect();
    let (ed, _) = decided(&c, ImportSelection { fields, ..Default::default() });
    assert_eq!(ed.model().element(&c.customer).unwrap().common, old);
    // Of a new object: it comes without them.
    let role = |field| RejectedField { id: c.role.clone(), field, key: None };
    let (ed, _) = decided(&c, ImportSelection { fields: vec![role(ComparedField::Folder)], ..Default::default() });
    assert_eq!(ed.indexed().parent(&c.role), Some(ed.model().folders[1].common.id.as_str()));
}

#[test]
fn kinds_of_changes_can_be_rejected_with_exceptions() {
    let c = case();
    let rule = |object, change, field| RejectRule { object, change, field };
    let with = |rules: Vec<RejectRule>, accept: Vec<String>| decided(&c, ImportSelection { rules, accept, ..Default::default() }).0;
    let ed = with(vec![rule(None, Some(ObjectChangeKind::Added), None)], vec![]);
    assert_eq!((ed.model().elements().count(), name_of(ed.model(), &c.customer).as_deref()), (13, Some("Client")));
    let ed = with(vec![rule(None, Some(ObjectChangeKind::Added), None)], vec![c.role.clone()]);
    assert!(ed.model().element(&c.role).is_some() && ed.indexed().relationship(&c.link).is_none());
    let ed = with(vec![rule(Some(ComparedKind::Element), Some(ObjectChangeKind::Changed), None)], vec![]);
    assert_eq!((name_of(ed.model(), &c.customer).as_deref(), ed.indexed().relationship(&c.link).is_some()), (Some("Customer"), true));
    let ed = with(vec![rule(None, None, Some(ComparedField::Documentation))], vec![]);
    let customer = ed.model().element(&c.customer).unwrap();
    assert_ne!(customer.common.documentation.as_deref(), Some("Theirs"));
    assert_eq!(customer.common.name.as_deref(), Some("Client"));
    let ed = with(vec![RejectRule::default()], vec![]);
    assert_eq!((ed.version(), ed.history().undo), (0, None), "nothing accepted, no step");
}

#[test]
fn a_view_can_keep_its_drawing() {
    let mut source = basic();
    let view = source.model().diagrams().next().unwrap().common.id.clone();
    source.rename(&view, "Main").unwrap();
    let figure = source.model().diagrams().next().unwrap().children[0].common.id.clone();
    source.set_bounds(&[(figure.clone(), Bounds { x: 1, y: 2, width: 3, height: 4 })]).unwrap();
    let bounds = |ed: &Editor| ed.indexed().object(&figure).unwrap().1.bounds;
    let old = bounds(&basic());
    let by_view = ImportSelection { drawings: vec![view.clone()], ..Default::default() };
    let by_rule = ImportSelection { rules: vec![RejectRule { object: Some(ComparedKind::Figure), ..Default::default() }], ..Default::default() };
    for selection in [by_view, by_rule, reject(&[&figure])] {
        let mut ed = basic();
        let plan = review(&mut ed, source.model(), updating());
        ed.apply_import(&plan, &selection).unwrap();
        assert_eq!((ed.indexed().diagram(&view).unwrap().common.name.as_deref(), bounds(&ed)), (Some("Main"), old), "{selection:?}");
    }
    let mut ed = basic();
    let plan = review(&mut ed, source.model(), updating());
    ed.apply_import(&plan, &reject(&[&view])).unwrap();
    assert_eq!(ed.version(), 0);
}

#[test]
fn a_relationship_left_out_for_another_one_can_be_asked_for() {
    let mut ed = basic();
    let shop = element(ed.model(), "Shop App");
    let process = element(ed.model(), "Place Order");
    let mut source = basic();
    let junction = source.create_concept("Junction", "", None).unwrap();
    let first = source.create_relationship("TriggeringRelationship", "first", &process, &junction, None).unwrap();
    let second = source.create_relationship("TriggeringRelationship", "second", &junction, &shop, None).unwrap();
    let source = read(&to_archimate_xml(source.model()).replace(r#"TriggeringRelationship" name="second""#, r#"FlowRelationship" name="second""#));
    let plan = review(&mut ed, &source, ReviewOptions::default());
    assert_eq!(told(&plan.plan().conflicts), [(ConflictKind::InvalidRelationship, ConflictOutcome::LeftOut, Some("second"), vec![])]);
    let has = |ed: &Editor| [&first, &second].map(|r| ed.indexed().relationship(r).is_some());
    let mut one = basic();
    one.apply_import(&plan, &reject(&[&first])).unwrap();
    assert_eq!(has(&one), [false, false], "what the plan does not show does not happen");
    let mut other = basic();
    other.apply_import(&plan, &ImportSelection { accept: vec![second.clone()], ..reject(&[&first]) }).unwrap();
    assert_eq!(has(&other), [false, true]);
    // Both do not go together, whoever asks.
    let left = ed.apply_import(&plan, &ImportSelection { accept: vec![second.clone()], ..Default::default() }).unwrap();
    assert_eq!(has(&ed), [true, false]);
    assert!(left.left_out.is_empty(), "the plan told it already");
}

// ───────────────────────── a model that moved on, and shared models ─────────────────────────

#[test]
fn a_plan_is_refused_when_what_it_showed_is_not_true_any_more() {
    let c = case();
    let mut ed = basic();
    let plan = review(&mut ed, &c.source, updating());
    // Something else changed: the plan holds, and the change stays.
    let buyer = element(ed.model(), "Buyer");
    ed.set_documentation(&c.customer, "Mine").unwrap();
    ed.undo().unwrap();
    ed.create_concept("Node", "Mine", None).unwrap();
    let selection = ImportSelection { fields: vec![RejectedField { id: buyer.clone(), field: ComparedField::Name, key: None }], ..Default::default() };
    let mut meanwhile = Editor::new(ed.model().clone(), 3);
    let version = ed.version();
    ed.apply_import(&plan, &selection).unwrap();
    assert_eq!(ed.version(), version + 1);
    assert!(name_of(ed.model(), &element(ed.model(), "Mine")).is_some() && name_of(ed.model(), &c.customer).as_deref() == Some("Client"));

    // The field the import changes changed: what the user saw as "before" is gone.
    meanwhile.rename(&c.customer, "Consumer").unwrap();
    let before = to_archimate_xml(meanwhile.model());
    assert_eq!(meanwhile.apply_import(&plan, &ImportSelection::default()), Err(ReviewError::Outdated));
    assert_eq!(to_archimate_xml(meanwhile.model()), before);
    // Not if that object is not imported.
    meanwhile.check_import(&plan, &reject(&[&c.customer])).unwrap();
    // Planned again it shows the new value.
    let plan = meanwhile.review_again(&plan, plan.options().clone()).unwrap();
    let name = &change(&plan.plan().comparison, &c.customer).unwrap().fields[0];
    assert_eq!((name.before.as_deref(), name.after.as_deref()), (Some("Consumer"), Some("Client")));
    meanwhile.apply_import(&plan, &ImportSelection::default()).unwrap();

    let mut other = Editor::new(read(&fixture("notation.archimate")), 1);
    assert_eq!(other.apply_import(&plan, &ImportSelection::default()), Err(ReviewError::OtherModel));
}

#[test]
fn a_reviewed_import_is_one_shared_change() {
    let c = case();
    let mut net = Net::new(BASIC, &["anna", "bob"]);
    let options = ReviewOptions { source: "case.archimate".into(), ..updating() };
    let plan = net.local(0, |ed| review(ed, &c.source, options));
    let before = to_archimate_xml(net.server.model());
    // Bob works on; the plan still holds.
    let order = net.element(1, "Order");
    net.exec(1, Command::Rename { id: order.clone(), name: "Purchase".into() }).unwrap();
    net.settle();
    net.local(0, |ed| ed.apply_import(&plan, &reject(&[&c.role]))).unwrap();
    net.settle();
    net.assert_converged();
    let m = net.server.model();
    assert_eq!((name_of(m, &order).as_deref(), name_of(m, &c.customer).as_deref()), (Some("Purchase"), Some("Client")));
    assert!(m.element(&c.role).is_none());
    assert_eq!(net.server.editor().log().last().unwrap().label, "Import Model: case.archimate");
    assert_eq!(net.undo(0).as_deref(), Some("Import Model: case.archimate"));
    net.settle();
    net.exec(1, Command::Rename { id: order, name: "Order".into() }).unwrap();
    net.settle();
    net.assert_converged();
    assert_eq!(to_archimate_xml(net.server.model()), before);
    // Too large for the server: refused, nothing changed.
    net.max_message = Some(1000);
    net.disconnect(0, true);
    net.settle();
    let refused = net.local(0, |ed| ed.apply_import(&plan, &ImportSelection::default()));
    assert!(matches!(refused, Err(ReviewError::Refused(EditError::TooLarge { .. }))), "{refused:?}");
    assert_eq!(net.xml(0), before);
}

// ───────────────────────── images ─────────────────────────

fn with_images() -> Model {
    let path = format!("{}/../../tests/fixtures/expected/specializations.archimate", env!("CARGO_MANIFEST_DIR"));
    archive::load(&std::fs::read(path).unwrap()).unwrap()
}

/// Bug 62: the images of an archive come in with what shows them.
#[test]
fn the_images_of_an_archive_are_merged() {
    let source = with_images();
    let mut ed = basic();
    ed.import_model(&source, ImportOptions { update: true, update_all: false }).unwrap();
    assert_eq!(ed.model().images, source.images);
    let saved = archive::load(&archive::save(ed.model())).unwrap();
    assert_eq!(saved.images, source.images);
    ed.undo().unwrap();
    assert!(ed.model().images.is_empty());
    // Into a shared model, too, and out again.
    let mut net = Net::new(BASIC, &["anna", "bob"]);
    net.local(0, |ed| ed.import_model(&source, ImportOptions { update: true, update_all: false })).unwrap();
    net.settle();
    net.assert_converged();
    assert_eq!((&net.server.model().images, &net.clients[1].ed.model().images), (&source.images, &source.images));
    net.undo(0).unwrap();
    net.settle();
    assert!(net.clients[1].ed.model().images.is_empty());
}

#[test]
fn an_image_is_there_once_and_never_replaces_another() {
    let source = with_images();
    let (first, second) = (source.images.keys().next().unwrap().clone(), source.images.keys().nth(1).unwrap().clone());
    let mut m = read(BASIC);
    // The first image is here under another name, and the second name belongs to another image.
    m.images.insert("images/mine.png".into(), source.images[&first].clone());
    m.images.insert(second.clone(), vec![1, 2, 3]);
    let mut ed = Editor::new(m, 1);
    ed.import_model(&source, ImportOptions { update: true, update_all: false }).unwrap();
    let images = &ed.model().images;
    assert_eq!((images.len(), &images[&second]), (3, &vec![1, 2, 3]));
    let xml = to_archimate_xml(ed.model());
    let new = images.keys().find(|p| **p != second && *p != "images/mine.png").unwrap();
    assert_eq!(images[new], source.images[&second]);
    assert!(xml.contains("images/mine.png") && xml.contains(new.as_str()) && !xml.contains(&first) && !xml.contains(&second));
    // An image nobody accepted does not come in.
    let mut ed = basic();
    let plan = review(&mut ed, &source, updating());
    ed.apply_import(&plan, &ImportSelection { rules: vec![RejectRule { object: Some(ComparedKind::View), ..Default::default() }], ..Default::default() })
        .unwrap();
    assert_eq!(ed.model().images.keys().collect::<Vec<_>>(), [&first], "only that of the specialization");
}

// ───────────────────────── large and hostile ─────────────────────────

/// A file with `n` relationships at one junction, a chain of `n` relationships on relationships that
/// starts nowhere, equal names and keys, and connections that all start at the wrong figure. `x`
/// goes before the ids.
fn slow_file(n: usize, x: &str) -> Model {
    let mut out = String::from(r#"<archimate:model xmlns:archimate="http://www.archimatetool.com/archimate" xmlns:xsi="x" name="m" id="m">"#);
    out += r#"<folder name="Business" id="fb" type="business">"#;
    for i in 0..n {
        out += &format!(r#"<element xsi:type="archimate:BusinessProcess" name="Same name" id="{x}e{i}"><property key="k" value="same"/></element>"#);
    }
    out += &format!(r#"</folder><folder name="Other" id="fo" type="other"><element xsi:type="archimate:Junction" id="{x}j"/></folder>"#);
    out += r#"<folder name="Relations" id="fr" type="relations">"#;
    for i in 0..n {
        let kind = ["Triggering", "Flow"][i % 2];
        out += &format!(r#"<element xsi:type="archimate:{kind}Relationship" id="{x}r{i}" source="{x}e{i}" target="{x}j"/>"#);
        let from = if i == 0 { "nowhere".into() } else { format!("{x}c{}", i - 1) };
        out += &format!(r#"<element xsi:type="archimate:AssociationRelationship" id="{x}c{i}" source="{from}" target="{x}e{i}"/>"#);
    }
    out += &format!(r#"</folder><folder name="Views" id="fv" type="diagrams"><element xsi:type="archimate:ArchimateDiagramModel" name="V{x}" id="{x}v">"#);
    out += &format!(
        r#"<child xsi:type="archimate:DiagramObject" id="{x}oj" archimateElement="{x}j"/><child xsi:type="archimate:DiagramObject" id="{x}o0" archimateElement="{x}e0">"#
    );
    for i in 0..n {
        out += &format!(r#"<sourceConnection xsi:type="archimate:Connection" id="{x}l{i}" source="{x}o0" target="{x}oj" archimateRelationship="{x}r{i}"/>"#);
    }
    out += "</child></element></folder></archimate:model>";
    read(&out)
}

/// Work that grows with the square of the file would take minutes here.
#[test]
fn a_file_made_to_be_slow_is_not() {
    const N: usize = 10_000;
    let mut ed = basic();
    let options = ReviewOptions { by_name: true, similar_names: true, key_property: Some("k".into()), ..updating() };
    let plan = review(&mut ed, &slow_file(N, ""), options.clone());
    // One type stays at the junction, and the chain that starts nowhere is out as a whole.
    let out = |kind| plan.plan().conflicts.iter().filter(|c| c.kind == kind && c.outcome == ConflictOutcome::LeftOut).count();
    assert_eq!(out(ConflictKind::DanglingReference), N);
    assert!(out(ConflictKind::InvalidRelationship) >= N / 2);
    ed.apply_import(&plan, &ImportSelection::default()).unwrap();
    // Once more, with every name and key there several times.
    let plan = review(&mut ed, &slow_file(N, "x"), options);
    assert_eq!(plan.plan().conflicts.iter().filter(|c| c.kind == ConflictKind::AmbiguousMatch).count(), N);
    ed.apply_import(&plan, &reject(&["xe1"])).unwrap();
}
