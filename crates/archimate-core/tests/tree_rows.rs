//! The model tree in parts (story 54): the rows the UI fetches folder by folder are those of the
//! whole tree (`model_tree`), and a change says which rows, problems and property keys it can
//! affect. Also what now goes through the index instead of a walk: views and the inspector.

mod common;

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::Path;

use archimate_core::edit::Editor;
use archimate_core::query;
use archimate_core::tree::{self, TreeNode, TreeRow};
use archimate_core::view::{render_view, render_view_indexed};
use archimate_core::viewpoints::{greyed_in_tree, is_greyed};
use archimate_core::{from_archimate_xml, rules, Diagram, DiagramObject, Model};
use common::{pools, step, Rng, FIXTURES};

/// Every model fixture Archi wrote (plain XML files).
fn fixtures() -> Vec<(String, Model)> {
    fn collect(dir: &Path, out: &mut Vec<(String, Model)>) {
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                collect(&path, out);
            } else if path.extension().is_some_and(|e| e == "archimate") {
                if let Some(m) = std::fs::read_to_string(&path).ok().and_then(|xml| from_archimate_xml(&xml).ok()) {
                    out.push((path.display().to_string(), m));
                }
            }
        }
    }
    let mut out = Vec::new();
    collect(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures"), &mut out);
    assert!(out.len() > 10, "only {} fixtures found", out.len());
    out
}

/// The rows of the whole tree with their folder and position, top down.
fn flat(nodes: &[TreeNode], parent: Option<&str>, out: &mut Vec<TreeRow>) {
    let (mut folders, mut items) = (0, 0);
    for n in nodes {
        let at = if n.kind == "folder" { &mut folders } else { &mut items };
        out.push(TreeRow {
            id: n.id.clone(),
            name: n.name.clone(),
            label: n.label.clone(),
            ends: n.ends.clone(),
            unused: n.unused,
            kind: n.kind.clone(),
            folder_type: n.folder_type.clone(),
            top: n.top,
            parent: parent.map(str::to_string),
            at: *at,
            count: n.children.len(),
        });
        *at += 1;
        flat(&n.children, Some(&n.id), out);
    }
}

fn whole(ed: &Editor) -> Vec<TreeRow> {
    let mut out = Vec::new();
    flat(&tree::model_tree(ed), None, &mut out);
    out
}

/// Positions count kept-verbatim items, which the tree does not show: only their order matters.
fn without_position(rows: impl IntoIterator<Item = TreeRow>) -> Vec<TreeRow> {
    rows.into_iter().map(|r| TreeRow { at: 0, ..r }).collect()
}

fn check_rows(ed: &Editor, context: &str) {
    let all = whole(ed);
    let is_folder = |r: &&TreeRow| r.kind == "folder";
    assert_eq!(tree::folders(ed), all.iter().filter(is_folder).cloned().collect::<Vec<_>>(), "{context}: folders");
    for f in all.iter().filter(is_folder) {
        let items = tree::items(ed, &f.id);
        assert!(items.windows(2).all(|w| w[0].at < w[1].at), "{context}: positions in {}", f.label);
        let expected = all.iter().filter(|r| r.kind != "folder" && r.parent.as_ref() == Some(&f.id)).cloned();
        assert_eq!(without_position(items), without_position(expected), "{context}: items of {}", f.label);
    }
    assert_eq!(without_position(tree::views(ed)), without_position(all.iter().filter(|r| r.kind == "view").cloned()), "{context}: views");
    let mut ids: Vec<String> = all.iter().map(|r| r.id.clone()).collect();
    ids.push("no-such-id".into());
    ids.push(ed.model().common.id.clone());
    let single = tree::rows(ed, &ids);
    assert_eq!(without_position(single.clone()), without_position(all.iter().cloned()), "{context}: single rows");
    for r in &single {
        assert_eq!(tree::position(ed, &r.id), Some(r.at), "{context}: position of {}", r.label);
    }
}

#[test]
fn the_tree_in_parts_is_the_whole_tree() {
    for (name, m) in fixtures() {
        check_rows(&Editor::new(m, 1), &name);
    }
}

/// What listeners keep from change to change stays right when they only refresh what it names.
#[test]
fn a_change_names_the_rows_problems_and_keys_it_affects() {
    for (f, xml) in FIXTURES.iter().enumerate() {
        for seed in 1..=10u64 {
            let mut ed = Editor::new(from_archimate_xml(xml).unwrap(), seed);
            let mut rng = Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ f as u64);
            let map = |ed: &Editor| -> BTreeMap<String, TreeRow> { without_position(whole(ed)).into_iter().map(|r| (r.id.clone(), r)).collect() };
            let issues = |ed: &Editor| rules::validate_with(&ed.rules()).iter().map(|i| i.relationship_id.clone()).collect::<BTreeSet<_>>();
            let mut kept = map(&ed);
            let (mut problems, mut keys, mut version) = (issues(&ed), query::property_keys(ed.model()), ed.version());
            for i in 0..120 {
                let what = step(&mut ed, &mut rng);
                let context = format!("fixture {f}, seed {seed}, step {i}: {what}");
                for change in ed.changes_since(version) {
                    for id in &change.rows {
                        kept.remove(id);
                    }
                    for row in without_position(tree::affected(&ed, &change.rows)) {
                        kept.insert(row.id.clone(), row);
                    }
                    if change.rules {
                        problems = issues(&ed);
                    }
                    if change.keys {
                        keys = query::property_keys(ed.model());
                    }
                }
                version = ed.version();
                assert_eq!(kept, map(&ed), "{context}");
                assert_eq!(problems, issues(&ed), "{context}: problems");
                assert_eq!(keys, query::property_keys(ed.model()), "{context}: property keys");
                if i % 20 == 19 {
                    check_rows(&ed, &context);
                }
            }
        }
    }
}

#[test]
fn a_view_drawn_with_the_index_is_the_same() {
    let same = |ed: &Editor, context: &str| {
        for d in ed.model().diagrams() {
            let walked = serde_json::to_value(render_view(ed.model(), d)).unwrap();
            let indexed = serde_json::to_value(render_view_indexed(ed.indexed(), d, &HashMap::new())).unwrap();
            assert_eq!(walked, indexed, "{context}: {:?}", d.common.name);
        }
    };
    for (name, m) in fixtures() {
        same(&Editor::new(m, 1), &name);
    }
    let mut ed = Editor::new(from_archimate_xml(FIXTURES[0]).unwrap(), 5);
    let mut rng = Rng(5);
    for i in 0..200 {
        let what = step(&mut ed, &mut rng);
        same(&ed, &format!("step {i}: {what}"));
    }
}

/// The inspector's relations and views against a walk over the model, in its order.
#[test]
fn the_inspector_lists_relations_and_views_in_model_order() {
    fn shows(list: &[DiagramObject], id: &str) -> bool {
        list.iter().any(|o| {
            o.archimate_element.as_deref() == Some(id)
                || o.source_connections.iter().any(|c| c.archimate_relationship.as_deref() == Some(id))
                || shows(&o.children, id)
        })
    }
    for (f, xml) in FIXTURES.iter().enumerate() {
        let mut ed = Editor::new(from_archimate_xml(xml).unwrap(), 3);
        let mut rng = Rng(3 + f as u64);
        for i in 0..150 {
            step(&mut ed, &mut rng);
            if i % 15 != 14 {
                continue;
            }
            let m = ed.model();
            let p = pools(m);
            for id in p.elements.iter().chain(&p.relationships) {
                let seen = query::inspect_indexed(ed.indexed(), id).unwrap();
                let relations: Vec<(String, &str)> = m
                    .relationships()
                    .filter(|r| r.source == *id || r.target == *id)
                    .map(|r| (r.common.id.clone(), if r.source == *id { "out" } else { "in" }))
                    .collect();
                assert_eq!(seen.relations.iter().map(|r| (r.id.clone(), r.direction)).collect::<Vec<_>>(), relations, "fixture {f}, step {i}: {id}");
                let views: Vec<&str> = m.diagrams().filter(|d: &&Diagram| shows(&d.children, id)).map(|d| d.common.id.as_str()).collect();
                assert_eq!(seen.views.iter().map(|v| v.id.as_str()).collect::<Vec<_>>(), views, "fixture {f}, step {i}: {id}");
            }
            for (id, _, _) in &p.all {
                assert_eq!(query::inspect_indexed(ed.indexed(), id).map(|i| i.id).as_ref(), Some(id));
            }
        }
    }
}

#[test]
fn greying_single_rows_is_greying_the_tree() {
    for (name, m) in fixtures() {
        let ed = Editor::new(m, 1);
        for viewpoint in ["", "application_cooperation", "motivation", "no-such-viewpoint"] {
            let greyed: BTreeSet<String> = greyed_in_tree(ed.model(), viewpoint).into_iter().collect();
            let single = whole(&ed).into_iter().map(|r| r.id).filter(|id| is_greyed(ed.indexed(), viewpoint, id)).collect::<BTreeSet<_>>();
            assert_eq!(greyed, single, "{name}: {viewpoint}");
        }
    }
}
