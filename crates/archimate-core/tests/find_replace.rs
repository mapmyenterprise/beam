//! Find / Replace (backlog 90c), Archi's rules from its source (no headless oracle: Archi's
//! Find/Replace is a dialog only; knowledge/archi-internals/commands-and-editing.md §4.7). The cases
//! follow Archi's own tests (`AbstractFindReplaceProviderTests`, `TreeModelViewerFindReplaceProviderTests`).

use archimate_core::edit::{Command, EditError, Editor, FindQuery, Outcome};
use archimate_core::{from_archimate_xml, Property};

const BASIC: &str = include_str!("../../../tests/fixtures/basic.archimate");

fn editor() -> Editor {
    Editor::new(from_archimate_xml(BASIC).unwrap(), 5)
}

fn query(text: &str) -> FindQuery {
    FindQuery { text: text.into(), ..Default::default() }
}

fn names(ed: &Editor, q: &FindQuery) -> Vec<String> {
    ed.find(q).into_iter().map(|m| format!("{}:{}", m.field, m.text)).collect()
}

#[test]
fn finds_names_case_insensitive_in_tree_order() {
    let mut ed = editor();
    let business = ed.model().folders[1].common.id.clone();
    ed.create_folder(&business, "Archive").unwrap();
    // Elements and views, not relationships or folders by default; model order (the tree's).
    assert_eq!(names(&ed, &query("order")), ["name:Place Order", "name:Order", "name:Order Service", "name:Order Record"]);
    assert_eq!(names(&ed, &FindQuery { case_sensitive: true, ..query("order") }), Vec::<String>::new());
    // Whole word: "Order" alone, not inside another word.
    assert_eq!(names(&ed, &FindQuery { whole_word: true, ..query("Orde") }), Vec::<String>::new());
    // Views are names too; the model's name is found as well.
    assert_eq!(names(&ed, &query("view")), ["name:Main View", "name:Second View"]);
    assert_eq!(names(&ed, &query("fixture")), ["name:Fixture Basic"]);
    // Relationships only with "Include Relations"; top-level folders never, user folders with "Include Folders".
    assert!(names(&ed, &query("perform")).is_empty());
    assert_eq!(names(&ed, &FindQuery { include_relations: true, ..query("perform") }), ["name:performs"]);
    assert!(names(&ed, &FindQuery { include_folders: true, ..query("Business") }).is_empty(), "top-level folder");
    assert!(names(&ed, &query("Archive")).is_empty());
    assert_eq!(names(&ed, &FindQuery { include_folders: true, ..query("Archive") }), ["name:Archive"]);
    assert!(ed.find(&query("")).is_empty());
}

#[test]
fn documentation_and_properties_beyond_archi() {
    let mut ed = editor();
    let customer = ed.model().elements().find(|e| e.common.name.as_deref() == Some("Customer")).unwrap().common.id.clone();
    ed.set_properties(&customer, vec![Property { key: Some("Owner".into()), value: Some("Line Manager".into()) }]).unwrap();
    assert!(names(&ed, &query("line")).is_empty(), "Archi looks at names only");
    let both = FindQuery { in_documentation: true, in_properties: true, ..query("line") };
    assert_eq!(names(&ed, &both), ["documentation:Line one\nLine two & <special> \"chars\"", "property:Line Manager"]);
    // Replace All in all three fields: one undo step.
    let Outcome::Ids(changed) = ed.execute(Command::Replace { query: both.clone(), replacement: "Row".into(), ids: None }).unwrap() else { panic!() };
    assert_eq!(changed, vec![customer.clone()]);
    let c = ed.indexed().element(&customer).unwrap().clone();
    assert_eq!(c.common.documentation.as_deref(), Some("Row one\nRow two & <special> \"chars\""));
    assert_eq!(c.common.properties[0].value.as_deref(), Some("Row Manager"));
    ed.undo();
    assert_eq!(ed.indexed().element(&customer).unwrap().common.properties[0].value.as_deref(), Some("Line Manager"));
}

#[test]
fn replace_all_is_one_rename_step() {
    let mut ed = editor();
    let before = ed.model().clone();
    let Outcome::Ids(changed) = ed.execute(Command::Replace { query: query("order"), replacement: "Purchase".into(), ids: None }).unwrap() else { panic!() };
    assert_eq!(changed.len(), 4);
    assert_eq!(ed.history().undo.as_deref(), Some("Rename"));
    let found = names(&ed, &query("purchase"));
    assert_eq!(found, ["name:Place Purchase", "name:Purchase", "name:Purchase Service", "name:Purchase Record"]);
    ed.undo();
    assert_eq!(ed.model(), &before);
}

#[test]
fn replace_on_selected_objects_only_and_archis_quirks_fixed() {
    let mut ed = editor();
    let service = ed.model().elements().find(|e| e.common.name.as_deref() == Some("Order Service")).unwrap().common.id.clone();
    // Archi's Replace: only the selected object.
    ed.execute(Command::Replace { query: query("order"), replacement: "Sales".into(), ids: Some(vec![service.clone()]) }).unwrap();
    assert_eq!(ed.indexed().element(&service).unwrap().common.name.as_deref(), Some("Sales Service"));
    assert_eq!(names(&ed, &query("order")).len(), 3);
    // Every occurrence in a name; the replacement is literal ($ is no group reference).
    ed.rename(&service, "Order to order").unwrap();
    ed.execute(Command::Replace { query: query("ORDER"), replacement: "$1".into(), ids: Some(vec![service.clone()]) }).unwrap();
    assert_eq!(ed.indexed().element(&service).unwrap().common.name.as_deref(), Some("$1 to $1"));
    // A match that would not change is skipped (Archi cancels the whole Replace All then).
    assert_eq!(ed.execute(Command::Replace { query: query("Order"), replacement: "Order".into(), ids: None }), Err(EditError::Empty));
    let r = ed.execute(Command::Replace { query: FindQuery { case_sensitive: false, ..query("order") }, replacement: "Order".into(), ids: None });
    assert!(r.is_err(), "all four already read Order");
    // Whole word limits the replacement too (Archi would turn "Car Carpet" into "Bus Buspet").
    ed.rename(&service, "Car Carpet").unwrap();
    ed.execute(Command::Replace { query: FindQuery { whole_word: true, ..query("car") }, replacement: "Bus".into(), ids: None }).unwrap();
    assert_eq!(ed.indexed().element(&service).unwrap().common.name.as_deref(), Some("Bus Carpet"));
    // Archi's own test: " (copy)" replaced by nothing.
    ed.rename(&service, "Business Actor (copy)").unwrap();
    ed.execute(Command::Replace { query: query(" (copy)"), replacement: String::new(), ids: None }).unwrap();
    assert_eq!(ed.indexed().element(&service).unwrap().common.name.as_deref(), Some("Business Actor"));
}
