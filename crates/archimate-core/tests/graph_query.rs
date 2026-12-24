//! Graph queries (backlog 23): what the language accepts, what its parts mean, the errors with their
//! places, the limits, and the examples of docs/query-language.md. That patterns find the right rows
//! in the right order is in `graph_query_random.rs`.

mod common;

use archimate_core::edit::Editor;
use archimate_core::graph_query::{run, run_indexed, Code, GraphCell, GraphNumber, GraphQueryError, GraphQueryOptions, MAX_DEPTH, MAX_PARTS, MAX_TEXT};
use archimate_core::index::ModelIndex;
use archimate_core::{from_archimate_xml, Model};
use common::{Rng, FIXTURES};

/// Id, type, name, properties.
type E<'a> = (&'a str, &'a str, &'a str, &'a [(&'a str, &'a str)]);
/// Id, type, name, source, target.
type R<'a> = (&'a str, &'a str, &'a str, &'a str, &'a str);

/// A model in a few lines, also one that Archi would not make. Views: id, name, and the concepts on
/// them; the first figure owns the connections.
fn model(elements: &[E], relationships: &[R], views: &[(&str, &str, &[&str])]) -> Model {
    let mut xml = String::from(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<archimate:model xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance" xmlns:archimate="http://www.archimatetool.com/archimate" name="T" id="model" version="5.0.0">
<folder name="Elements" id="fe" type="business">"#,
    );
    for (id, kind, name, properties) in elements {
        xml += &format!(r#"<element xsi:type="archimate:{kind}" name="{name}" id="{id}">"#);
        for (key, value) in *properties {
            xml += &format!(r#"<property key="{key}" value="{value}"/>"#);
        }
        xml += "</element>";
    }
    xml += r#"</folder><folder name="Relations" id="fr" type="relations">"#;
    for (id, kind, name, source, target) in relationships {
        xml += &format!(r#"<element xsi:type="archimate:{kind}Relationship" name="{name}" id="{id}" source="{source}" target="{target}"/>"#);
    }
    xml += r#"</folder><folder name="Views" id="fv" type="diagrams">"#;
    for (id, name, shown) in views {
        xml += &format!(r#"<element xsi:type="archimate:ArchimateDiagramModel" name="{name}" id="{id}">"#);
        let is_relationship = |c: &str| relationships.iter().any(|r| r.0 == c);
        let figures: Vec<&&str> = shown.iter().filter(|c| !is_relationship(c)).collect();
        for (i, concept) in figures.iter().enumerate() {
            xml +=
                &format!(r#"<child xsi:type="archimate:DiagramObject" id="{id}-{i}" archimateElement="{concept}"><bounds x="0" y="0" width="1" height="1"/>"#);
            for r in shown.iter().filter(|c| i == 0 && is_relationship(c)) {
                xml += &format!(
                    r#"<sourceConnection xsi:type="archimate:Connection" id="{id}-{r}" source="{id}-0" target="{id}-1" archimateRelationship="{r}"/>"#
                );
            }
            xml += "</child>";
        }
        xml += "</element>";
    }
    xml += "</folder></archimate:model>";
    from_archimate_xml(&xml).unwrap()
}

/// The model of docs/query-language.md, "The example model".
fn shop() -> Model {
    model(
        &[
            ("customer", "BusinessActor", "Customer", &[]),
            ("sell", "BusinessProcess", "Sell", &[]),
            ("ship", "BusinessProcess", "Ship", &[]),
            ("web", "ApplicationComponent", "Web Shop", &[("Owner", "Sales"), ("Cost", "1200")]),
            ("orders", "ApplicationComponent", "Order System", &[("Owner", "IT"), ("Owner", "Sales"), ("Cost", "5000")]),
            ("fax", "ApplicationComponent", "Fax Gateway", &[]),
            ("service", "ApplicationService", "Order Service", &[]),
            ("server", "Node", "Server", &[]),
            ("fast", "Goal", "Fast delivery", &[]),
        ],
        &[
            ("r1", "Assignment", "", "customer", "sell"),
            ("r2", "Serving", "", "web", "sell"),
            ("r3", "Flow", "orders", "web", "orders"),
            ("r4", "Realization", "", "orders", "service"),
            ("r5", "Serving", "", "service", "ship"),
            ("r6", "Serving", "", "server", "web"),
            ("r7", "Serving", "", "server", "orders"),
            ("r8", "Association", "", "fast", "r3"),
        ],
        &[("v1", "Applications", &["web", "orders", "r3"]), ("v2", "Processes", &["sell", "ship", "service", "web"])],
    )
}

/// A loop, parallel relationships, a circle, a relationship at a relationship, names in other
/// scripts, and what is not there.
fn odd() -> Model {
    model(
        &[
            ("a", "BusinessActor", "Ä", &[("k", "2"), ("k", "10"), ("empty", "")]),
            ("b", "BusinessActor", "ß 日本", &[("k", "x")]),
            ("c", "BusinessRole", "", &[]),
        ],
        &[
            ("loop", "Association", "", "a", "a"),
            ("ab1", "Flow", "", "a", "b"),
            ("ab2", "Flow", "", "a", "b"),
            ("bc", "Triggering", "", "b", "c"),
            ("ca", "Triggering", "", "c", "a"),
            ("on", "Association", "", "c", "ab1"),
            ("nowhere", "Flow", "", "a", "gone"),
        ],
        &[],
    )
}

fn show(cell: &GraphCell) -> String {
    match cell {
        GraphCell::Null => "null".into(),
        GraphCell::Bool { value } => value.to_string(),
        GraphCell::Number { value: GraphNumber::Whole(n) } => n.to_string(),
        GraphCell::Number { value: GraphNumber::Fraction(n) } => format!("{n:?}"),
        GraphCell::Text { value } => value.clone(),
        GraphCell::List { items } => format!("[{}]", items.iter().map(show).collect::<Vec<_>>().join(", ")),
        GraphCell::Concept { id, name, .. } => if name.is_empty() { id } else { name }.clone(),
        GraphCell::View { name, .. } => name.clone(),
        GraphCell::InView { concept, view } => format!("{concept}@{view}"),
        GraphCell::Path { nodes, .. } => nodes.iter().map(show).collect::<Vec<_>>().join(" – "),
    }
}

/// The rows, cells joined with a comma.
fn rows(m: &Model, query: &str) -> Vec<String> {
    let result = run(m, query, &GraphQueryOptions::default()).unwrap_or_else(|e| panic!("{query}\n{e:?}"));
    assert!(!result.truncated);
    result.rows.iter().map(|row| row.iter().map(show).collect::<Vec<_>>().join(", ")).collect()
}

/// The value of an expression.
fn value(m: &Model, expression: &str) -> String {
    rows(m, &format!("RETURN {expression}")).remove(0)
}

fn error(query: &str) -> GraphQueryError {
    match run(&shop(), query, &GraphQueryOptions::default()) {
        Err(e) => e,
        Ok(r) => panic!("{query}\nis accepted: {r:?}"),
    }
}

// ── the reference ──

fn table(m: &Model, query: &str) -> String {
    let result = run(m, query, &GraphQueryOptions::default()).unwrap_or_else(|e| panic!("{query}\n{e:?}"));
    let mut lines: Vec<Vec<String>> = vec![result.columns];
    lines.extend(result.rows.iter().map(|row| row.iter().map(show).collect()));
    let width = |c: usize| lines.iter().map(|l| l[c].chars().count()).max().unwrap_or(0);
    let widths: Vec<usize> = (0..lines[0].len()).map(width).collect();
    let line = |cells: &Vec<String>| {
        let cells: Vec<String> = cells.iter().zip(&widths).map(|(cell, width)| format!("{cell:<width$}")).collect();
        cells.join(" | ").trim_end().to_string() + "\n"
    };
    lines.iter().map(line).collect()
}

#[test]
fn the_examples_of_the_reference_give_what_it_says() {
    let text = include_str!("../../../docs/query-language.md");
    let m = shop();
    let mut blocks = text.split("```").skip(1).step_by(2);
    let mut count = 0;
    while let Some(block) = blocks.next() {
        let Some(query) = block.strip_prefix("cypher\n") else { continue };
        let expected = blocks.next().and_then(|b| b.strip_prefix("text\n")).unwrap_or_else(|| panic!("no result after\n{query}"));
        let found = table(&m, query);
        assert!(found == expected, "{query}\ngives\n{found}\nnot\n{expected}");
        count += 1;
    }
    assert!(count >= 12, "{count} examples");
}

// ── parts of the language ──

#[test]
fn layers_labels_and_types() {
    let m = shop();
    assert_eq!(rows(&m, "MATCH (n:TechnologyLayer|BusinessLayer) RETURN n"), ["Customer", "Sell", "Ship", "Server"]);
    assert_eq!(rows(&m, "MATCH (n:Element) RETURN count(n)"), ["9"]);
    assert_eq!(rows(&m, "MATCH (n:Relationship) RETURN count(n)"), ["8"]);
    assert_eq!(rows(&m, "MATCH (n) RETURN count(n)"), ["19"]);
    assert_eq!(rows(&m, "MATCH (n:View) RETURN n, n.type, labels(n)"), ["Applications, View, [View]", "Processes, View, [View]"]);
    assert_eq!(rows(&m, "MATCH (n:Flow) RETURN n.type, labels(n), type(n)"), ["FlowRelationship, [FlowRelationship, Relationship], FlowRelationship"]);
    assert_eq!(rows(&m, "MATCH (n) WHERE n.id = 'server' RETURN labels(n)"), ["[Node, TechnologyLayer, Element]"]);
    assert_eq!(rows(&m, "MATCH ()-[r]->() WHERE r:Flow|Realization RETURN r"), ["orders", "r4"]);
    assert_eq!(rows(&m, "MATCH ()-[r:ServingRelationship]->() RETURN r"), rows(&m, "MATCH ()-[r:Serving]->() RETURN r"));
    assert_eq!(rows(&m, "MATCH ()-[r:Serving|:Flow]->() RETURN count(r)"), ["5"]);
    // Physical elements are in the technology layer too, as in Archi's folders.
    let m = model(&[("e", "Equipment", "E", &[]), ("n", "Node", "N", &[]), ("j", "Junction", "J", &[])], &[], &[]);
    assert_eq!(rows(&m, "MATCH (n:TechnologyLayer) RETURN n"), ["E", "N"]);
    assert_eq!(rows(&m, "MATCH (n:PhysicalLayer) RETURN n, labels(n)"), ["E, [Equipment, TechnologyLayer, PhysicalLayer, Element]"]);
    assert_eq!(rows(&m, "MATCH (n:Element) RETURN n"), ["E", "N", "J"]);
}

#[test]
fn an_untyped_step_does_not_go_to_views() {
    let m = shop();
    assert_eq!(rows(&m, "MATCH (e)--(v:View) RETURN e"), [""; 0]);
    assert_eq!(rows(&m, "MATCH (e)-[:Relationship]-(v:View) RETURN e"), [""; 0]);
    assert_eq!(
        rows(&m, "MATCH (e)-[i:IN_VIEW]->(v:View {name: 'Applications'}) RETURN e, i, type(i), i.name"),
        ["Web Shop, web@v1, IN_VIEW, null", "Order System, orders@v1, IN_VIEW, null", "orders, r3@v1, IN_VIEW, null"]
    );
    // On the same view; each membership once, so nobody is with itself.
    assert_eq!(
        rows(&m, "MATCH (a:ApplicationComponent)-[:IN_VIEW]->(v)<-[:IN_VIEW]-(b:Element) RETURN a, b, v"),
        [
            "Web Shop, Order System, Applications",
            "Web Shop, Sell, Processes",
            "Web Shop, Ship, Processes",
            "Web Shop, Order Service, Processes",
            "Order System, Web Shop, Applications"
        ]
    );
    assert_eq!(
        rows(&m, "MATCH p = shortestPath((a {id: 'orders'})-[:IN_VIEW*]-(b {id: 'ship'})) RETURN p, startNode(relationships(p)[0])"),
        ["Order System – Applications – Web Shop – Processes – Ship, Order System"]
    );
}

#[test]
fn loops_circles_and_parallel_relationships() {
    let m = odd();
    // A loop is one relationship in any direction, and is not used twice.
    for step in ["-[r]->", "<-[r]-", "-[r]-"] {
        assert_eq!(rows(&m, &format!("MATCH (a){step}(a) RETURN r.id")), ["loop"]);
    }
    assert_eq!(rows(&m, "MATCH (a)-[r]->(a)-[s]->(a) RETURN r"), [""; 0]);
    assert_eq!(rows(&m, "MATCH (a)-[r:Flow]->(b) RETURN r.id"), ["ab1", "ab2"]);
    assert_eq!(
        rows(&m, "MATCH (a)-[r:Flow]-(b)-[s:Flow]-(c) RETURN r.id, s.id, a.id = c.id"),
        ["ab1, ab2, true", "ab2, ab1, true", "ab1, ab2, true", "ab2, ab1, true"]
    );
    // Without an upper length a circle still ends.
    assert_eq!(
        rows(&m, "MATCH (a {id: 'a'})-[r*]->(b) RETURN size(r), b.id"),
        [
            "1, a", "2, b", "3, c", "4, a", "5, b", "4, ab1", "2, b", "3, c", "4, a", "5, b", "4, ab1", "1, b", "2, c", "3, a", "4, a", "5, b", "4, b",
            "3, ab1", "1, b", "2, c", "3, a", "4, a", "5, b", "4, b", "3, ab1"
        ]
    );
    // Exactly none: the node itself.
    assert_eq!(rows(&m, "MATCH (a:BusinessRole)-[r]->{0}(b) RETURN b.id, r"), ["c, []"]);
    // A relationship whose end is missing leads nowhere, but it is there.
    assert_eq!(rows(&m, "MATCH (r {id: 'nowhere'}) RETURN r, startNode(r)"), ["nowhere, null"]);
}

#[test]
fn relationships_as_nodes() {
    let m = odd();
    assert_eq!(rows(&m, "MATCH (x)-[r]->(flow:Flow) RETURN x.id, r.id, flow.id"), ["c, on, ab1"]);
    assert_eq!(rows(&m, "MATCH (x)-[flow:Flow]->(y) MATCH (flow)<--(z) RETURN flow.id, z.id"), ["ab1, c"]);
    assert_eq!(rows(&m, "MATCH (flow:Flow) MATCH (x)-[flow]->(y) RETURN flow.id, x.id, y.id"), ["ab1, a, b", "ab2, a, b"]);
    assert_eq!(rows(&m, "MATCH (flow:Flow), (x)-[flow]-(y) RETURN flow.id, x.id, y.id"), ["ab1, a, b", "ab1, b, a", "ab2, a, b", "ab2, b, a"]);
    assert_eq!(rows(&m, "MATCH (a)-[r:Flow]->(b) WHERE (r)<--() RETURN r.id, startNode(r).id, endNode(r).id"), ["ab1, a, b"]);
    assert_eq!(rows(&m, "MATCH (r)-[r]->(b) RETURN r"), [""; 0]);
    assert_eq!(rows(&m, "MATCH (a)-[r]->(r) RETURN r"), [""; 0]);
    // A list out of which one is taken.
    assert_eq!(
        rows(&m, "MATCH (:BusinessRole)-[r*2]->(x) WITH r[-1] AS last MATCH (y)-[last]->(z) RETURN last.id, y.id, z.id"),
        ["loop, a, a", "ab1, a, b", "ab2, a, b"]
    );
}

#[test]
fn properties_and_missing_values() {
    let m = odd();
    let all = |expression: &str| rows(&m, &format!("MATCH (n:BusinessLayer) RETURN {expression}"));
    assert_eq!(all("n.name"), ["Ä", "ß 日本", "null"]);
    assert_eq!(all("n.prop['k']"), ["2", "x", "null"]);
    assert_eq!(all("n.props['k']"), ["[2, 10]", "[x]", "[]"]);
    assert_eq!(all("n.prop['empty'] IS NULL"), ["false", "true", "true"]);
    assert_eq!(all("n.prop['empty'] = ''"), ["true", "null", "null"]);
    assert_eq!(all("toInteger(n.prop['k'])"), ["2", "null", "null"]);
    assert_eq!(all("n.documentation"), ["null", "null", "null"]);
    assert_eq!(all("n.name CONTAINS '日'"), ["false", "true", "null"]);
    assert_eq!(all("size(n.name)"), ["1", "4", "null"]);
    assert_eq!(all("toLower(n.name) = 'ä'"), ["true", "false", "null"]);
    assert_eq!(all("coalesce(n.name, n.id)"), ["Ä", "ß 日本", "c"]);
    assert_eq!(rows(&m, "MATCH (n:BusinessLayer) WHERE n.name <> 'Ä' RETURN n.id"), ["b"]);
    assert_eq!(rows(&m, "MATCH (n:BusinessLayer) WHERE NOT n.name = 'Ä' RETURN n.id"), ["b"]);
    assert_eq!(rows(&m, "MATCH (`große Rolle`:BusinessRole) RETURN `große Rolle`.id"), ["c"]);
    // Specializations are named by the model.
    let m = from_archimate_xml(include_str!("../../../tests/fixtures/notation-extras.archimate")).unwrap();
    assert_eq!(
        rows(&m, "MATCH (n) WHERE n.specialization IS NOT NULL RETURN n.type, n.specialization"),
        ["BusinessActor, Customer", "ServingRelationship, Owner"]
    );
}

#[test]
fn unknown_is_neither_true_nor_false() {
    let m = shop();
    for (expression, expected) in [
        ("null = null", "null"),
        ("null <> 1", "null"),
        ("null AND false", "false"),
        ("null AND true", "null"),
        ("null OR true", "true"),
        ("null OR false", "null"),
        ("null XOR true", "null"),
        ("true XOR false XOR true", "false"),
        ("NOT null", "null"),
        ("null IS NULL", "true"),
        ("1 IS NOT NULL", "true"),
        ("null IN []", "false"),
        ("null IN [1]", "null"),
        ("1 IN [null]", "null"),
        ("1 IN [null, 1]", "true"),
        ("'a' IN ['b', 'a']", "true"),
        ("'a' IN ['b']", "false"),
        ("null IN ['b']", "null"),
        ("1 IN null", "null"),
        ("[1, null] = [1, null]", "null"),
        ("[1, null] = [2, null]", "false"),
        ("[1] = [1, null]", "false"),
        ("[1, 2] = [1.0, 2]", "true"),
        ("null + 1", "null"),
        ("null STARTS WITH 'a'", "null"),
        ("coalesce(null, null)", "null"),
    ] {
        assert_eq!(value(&m, expression), expected, "{expression}");
    }
}

#[test]
fn values_and_functions() {
    let m = shop();
    for (expression, expected) in [
        ("1 + 2 * 3 - 4", "3"),
        ("(1 + 2) * 3", "9"),
        ("-2 - -3", "1"),
        ("-(2 + 3)", "-5"),
        ("7 / 2", "3"),
        ("7 / 2.0", "3.5"),
        ("-7 % 3", "-1"),
        ("1 / 0", "null"),
        ("1.0 / 0", "null"),
        ("9223372036854775807 + 1", "null"),
        ("1e3", "1000.0"),
        ("1 < 1.5 AND 2 >= 2.0", "true"),
        ("'a' < 'b' AND 'B' < 'a'", "true"),
        ("NOT 1 = 2 AND 3 <> 4", "true"),
        ("1 = 2 OR 1 = 1 AND 2 = 2", "true"),
        ("'a' + 1 + true + 1.5", "a1true1.5"),
        ("[1] + [2, 'x']", "[1, 2, x]"),
        ("[1, 2, 3][0]", "1"),
        ("[1, 2, 3][-1]", "3"),
        ("[1, 2, 3][3]", "null"),
        ("size([1, [2, 3]])", "2"),
        ("toInteger(' 12 ')", "12"),
        ("toInteger('12.9')", "12"),
        ("toInteger('12 EUR')", "null"),
        ("toInteger('inf')", "null"),
        ("toFloat('1e2')", "100.0"),
        ("toFloat('nan')", "null"),
        ("toString(1.0)", "1.0"),
        ("TOUPPER('straße')", "STRASSE"),
        ("'Straße' ENDS WITH 'ße'", "true"),
        ("'abc' =~ 'b'", "false"),
        ("'abc' =~ '.b.'", "true"),
        ("'Web Shop' =~ '(?i)web.*'", "true"),
        ("'a|b' =~ 'a|b'", "false"),
        (
            r#""ä\n\\" = 'ä
\\'"#,
            "true",
        ),
        ("'it\\'s'", "it's"),
        ("3 /* three */ + 1 // and one", "4"),
    ] {
        assert_eq!(value(&m, expression), expected, "{expression}");
    }
}

#[test]
fn groups_and_their_functions() {
    let m = shop();
    assert_eq!(
        rows(&m, "MATCH (n:Goal)-->(m:Element) RETURN count(*), count(m), collect(m), min(m.name), max(m.name), sum(1), avg(1)"),
        ["0, 0, [], null, null, 0, null"]
    );
    assert_eq!(rows(&m, "MATCH (n:Goal)-->(m:Element) RETURN n, count(*)"), [""; 0]);
    assert_eq!(
        rows(&m, "MATCH (n:ApplicationComponent) RETURN count(*), count(n.prop['Owner']), count(DISTINCT n.type), avg(toInteger(n.prop['Cost']))"),
        ["3, 2, 1, 3100.0"]
    );
    assert_eq!(
        rows(&m, "MATCH (n:Element)--() RETURN n.type AS t, count(DISTINCT n) AS n ORDER BY n DESC, t LIMIT 2"),
        ["ApplicationComponent, 2", "BusinessProcess, 2"]
    );
    // Groups come in the order of their first row; what stands beside an aggregate is a group's key.
    assert_eq!(
        rows(&m, "MATCH (n:ApplicationLayer) RETURN n.type, 'of ' + n.type + ': ' + count(*)"),
        ["ApplicationComponent, of ApplicationComponent: 3", "ApplicationService, of ApplicationService: 1"]
    );
    assert_eq!(rows(&m, "MATCH (n:ApplicationLayer) RETURN sum(0.5), sum(1.5) + sum(1)"), ["2.0, 10.0"]);
    // null is a group, 1 and 1.0 are one.
    assert_eq!(rows(&m, "MATCH (n:ApplicationComponent) RETURN n.prop['Owner'], count(*)"), ["Sales, 1", "IT, 1", "null, 1"]);
    assert_eq!(rows(&m, "MATCH (n:ApplicationComponent) RETURN DISTINCT coalesce(toInteger(n.prop['Nr']), 1.0) = 1 AS x"), ["true"]);
    assert_eq!(rows(&m, "MATCH (n:ApplicationComponent) WITH n, count(*) AS c RETURN *"), ["Web Shop, 1", "Order System, 1", "Fax Gateway, 1"]);
}

#[test]
fn sorting_skipping_and_names() {
    let m = shop();
    assert_eq!(rows(&m, "MATCH (n:ApplicationComponent) RETURN n.prop['Owner'] AS o ORDER BY o"), ["IT", "Sales", "null"]);
    assert_eq!(rows(&m, "MATCH (n:ApplicationComponent) RETURN n.prop['Owner'] AS o ORDER BY o DESC"), ["null", "Sales", "IT"]);
    // Equal ones stay in model order, also downwards.
    assert_eq!(rows(&m, "MATCH (n:ApplicationLayer) RETURN n ORDER BY n.type DESC"), ["Order Service", "Web Shop", "Order System", "Fax Gateway"]);
    assert_eq!(rows(&m, "MATCH (n:ApplicationLayer) RETURN n.name ORDER BY n.name SKIP 1 LIMIT 2"), ["Order Service", "Order System"]);
    assert_eq!(rows(&m, "MATCH (n:ApplicationLayer) RETURN n.name OFFSET 3"), ["Order Service"]);
    assert_eq!(rows(&m, "MATCH (n:ApplicationLayer) RETURN n LIMIT 0"), [""; 0]);
    assert_eq!(rows(&m, "MATCH (n:ApplicationLayer) RETURN DISTINCT n.type ORDER BY n.type"), ["ApplicationComponent", "ApplicationService"]);
    // The alias wins over the variable of the same name, and an item can be repeated as written.
    assert_eq!(rows(&m, "MATCH (n:ApplicationComponent) RETURN n.name AS n ORDER BY n"), ["Fax Gateway", "Order System", "Web Shop"]);
    assert_eq!(rows(&m, "MATCH (n:ApplicationLayer) RETURN n.type, count(*) ORDER BY count(*)"), ["ApplicationService, 1", "ApplicationComponent, 3"]);
    // WHERE after WITH sees the sorted and cut rows.
    assert_eq!(rows(&m, "MATCH (n:ApplicationLayer) WITH n ORDER BY n.name LIMIT 2 WHERE n.name STARTS WITH 'Order' RETURN n"), ["Order Service"]);
    let columns = run(&m, "MATCH (n:Goal), (m:Node) RETURN *, n.name, m.name AS `der Name`", &Default::default()).unwrap().columns;
    assert_eq!(columns, ["n", "m", "n.name", "der Name"]);
    // Values of different kinds have an order too.
    assert_eq!(
        rows(&m, "MATCH (n:Goal) WITH [n, [1], 'a', true, 2, null] AS l MATCH (x:Element) WITH l, count(x) AS c RETURN l[5], l[4], l[0]"),
        ["null, 2, Fast delivery"]
    );
}

#[test]
fn optional_match_keeps_the_row() {
    let m = shop();
    assert_eq!(
        rows(&m, "MATCH (n:ApplicationComponent) OPTIONAL MATCH (n)-[r:Serving]->(p) RETURN n, r, p"),
        ["Web Shop, r2, Sell", "Order System, null, null", "Fax Gateway, null, null"]
    );
    // Its WHERE belongs to the pattern; a WHERE that removes rows comes after WITH.
    assert_eq!(
        rows(&m, "MATCH (n:ApplicationComponent) OPTIONAL MATCH (n)-->(p) WHERE n.name = 'Order System' RETURN n, p"),
        ["Web Shop, null", "Order System, Order Service", "Fax Gateway, null"]
    );
    assert_eq!(rows(&m, "MATCH (n:ApplicationComponent) OPTIONAL MATCH (n)-->(p) WITH n, p WHERE p IS NULL RETURN n"), ["Fax Gateway"]);
    // null goes nowhere.
    for next in ["(p)-->(q)", "(q)-->(p)", "(p)-[*1..2]-(q)", "(q)-[r]-(q), (p)", "(q)-[*]-(p)"] {
        assert_eq!(rows(&m, &format!("MATCH (n {{id: 'fax'}}) OPTIONAL MATCH (n)-->(p) MATCH {next} RETURN q")), [""; 0], "{next}");
        assert_eq!(rows(&m, &format!("MATCH (n {{id: 'fax'}}) OPTIONAL MATCH (n)-->(p) OPTIONAL MATCH {next} RETURN n, q")), ["Fax Gateway, null"], "{next}");
    }
    assert_eq!(rows(&m, "MATCH (n {id: 'fax'}) OPTIONAL MATCH (n)-[r]->() OPTIONAL MATCH (x)-[r]->(y) RETURN r, x, y"), ["null, null, null"]);
    assert_eq!(rows(&m, "OPTIONAL MATCH p = (n:Gap)-->() RETURN n, p, length(p), nodes(p)"), ["null, null, null, null"]);
}

#[test]
fn paths() {
    let m = shop();
    assert_eq!(
        rows(&m, "MATCH p = (:Node)-->(:ApplicationComponent)-[:Flow]->(x) RETURN length(p), nodes(p), relationships(p)[1].name"),
        ["2, [Server, Web Shop, Order System], orders"]
    );
    assert_eq!(rows(&m, "MATCH p = (x:Goal) RETURN p, length(p)"), ["Fast delivery, 0"]);
    // Against the arrows, and as written from left to right whatever end it starts at.
    assert_eq!(
        rows(&m, "MATCH p = (x)<-[r*2]-(:Node) RETURN p, r"),
        ["Sell – Web Shop – Server, [r2, r6]", "Order System – Web Shop – Server, [orders, r6]", "Order Service – Order System – Server, [r4, r7]"]
    );
    // By way of a relationship at a relationship.
    assert_eq!(rows(&m, "MATCH p = shortestPath((:Goal)-[*]-(x:Node)) RETURN p"), [""; 0]);
    assert_eq!(rows(&m, "MATCH p = shortestPath((:Goal)-[*]-(x)) RETURN x"), ["orders"]);
    let p = "MATCH (a:BusinessActor), (b {id: 'ship'})";
    assert_eq!(
        rows(&m, &format!("{p} MATCH p = allShortestPaths((a)-[*]-(b)) RETURN p")),
        ["Customer – Sell – Web Shop – Order System – Order Service – Ship"]
    );
    assert_eq!(rows(&m, &format!("{p} MATCH p = shortestPath((a)-[*..4]-(b)) RETURN p")), [""; 0]);
    assert_eq!(rows(&m, "MATCH p = shortestPath((a:Node)-->(b)) RETURN p"), ["Server – Web Shop", "Server – Order System"]);
    let path = run(&m, "MATCH p = (:Goal)-->()  RETURN p", &Default::default()).unwrap().rows.remove(0).remove(0);
    let json = serde_json::to_value(&path).unwrap();
    assert_eq!(
        json,
        serde_json::json!({
            "kind": "path",
            "nodes": [{ "kind": "concept", "id": "fast", "name": "Fast delivery", "type": "Goal" }, { "kind": "concept", "id": "r3", "name": "orders", "type": "FlowRelationship" }],
            "relationships": [{ "kind": "concept", "id": "r8", "name": "", "type": "AssociationRelationship" }],
        })
    );
}

#[test]
fn starting_at_ids_and_several_clauses() {
    let m = shop();
    assert_eq!(rows(&m, "MATCH (n) WHERE n.id IN ['ship', 'nobody', 'sell', 'v1', 'ship'] RETURN n"), ["Sell", "Ship", "Applications"]);
    assert_eq!(rows(&m, "MATCH (n) WHERE id(n) = 'r3' RETURN n.name"), ["orders"]);
    assert_eq!(rows(&m, "MATCH (n) WHERE n.id = ['ship'][0] RETURN n"), ["Ship"]);
    assert_eq!(rows(&m, "MATCH (n) WHERE [n.id] = ['ship'] RETURN n"), ["Ship"]);
    assert_eq!(rows(&m, "MATCH (a:Goal) MATCH (b {id: a.id}) RETURN b"), ["Fast delivery"]);
    assert_eq!(rows(&m, "MATCH (a:Node) WITH collect(a.id) AS ids MATCH (b) WHERE b.id IN ids RETURN b"), ["Server"]);
    assert_eq!(rows(&m, "MATCH (a:Goal {name: 'Fast delivery', type: 'Goal'}) RETURN a.id;"), ["fast"]);
    // Uniqueness is within one MATCH.
    assert_eq!(rows(&m, "MATCH (a:Goal)-[r]->(b) MATCH (a)-[s]->(c) RETURN r = s"), ["true"]);
    assert_eq!(rows(&m, "MATCH (a:Goal)-[r]->(b), (a)-[s]->(c) RETURN r = s"), [""; 0]);
    assert_eq!(rows(&m, "return 1 as x"), ["1"]);
}

#[test]
fn exists_can_look_further() {
    let m = shop();
    let who = |condition: &str| rows(&m, &format!("MATCH (n:ApplicationComponent) WHERE {condition} RETURN n"));
    assert_eq!(who("EXISTS { (n)-->(m) WHERE m.name = 'Sell' }"), ["Web Shop"]);
    assert_eq!(who("NOT EXISTS { MATCH (n)-[*1..2]->(m:BusinessProcess) }"), ["Fax Gateway"]);
    assert_eq!(who("EXISTS { (n)--(m) WHERE EXISTS { (m)--(o:Goal) } } OR (n)<--(:Goal)"), [""; 0]);
    assert_eq!(who("EXISTS { (n)-[f]-() WHERE (f)--(:Goal) }"), ["Web Shop", "Order System"]);
    assert_eq!(who("(n)-[:Flow]->() XOR (n)<-[:Flow]-()"), ["Web Shop", "Order System"]);
    assert_eq!(rows(&m, "MATCH (n:ApplicationComponent) RETURN n, (n)--() AS used"), ["Web Shop, true", "Order System, true", "Fax Gateway, false"]);
    // Names from inside are gone outside.
    assert_eq!(error("MATCH (n) WHERE EXISTS { (n)-->(m) } RETURN m").code, Code::UnknownName);
    // Sorting by something with a pattern.
    assert_eq!(
        rows(&m, "MATCH (n:ApplicationComponent) RETURN n.name ORDER BY EXISTS { (n)-->(x:BusinessLayer) } DESC, n.name"),
        ["Web Shop", "Fax Gateway", "Order System"]
    );
}

// ── errors ──

/// The marked part of the query is where the error is: `«` and `»` around it.
fn check_error(marked: &str, code: Code, message: &str) -> GraphQueryError {
    let query = marked.replace(['«', '»'], "");
    let e = error(&query);
    let found = format!("{}«{}»{}", &query[..e.bytes.start], &query[e.bytes.clone()], &query[e.bytes.end..]);
    assert_eq!((found.as_str(), e.code), (marked, code), "{e:?}");
    assert!(e.message.contains(message), "{marked}: {}", e.message);
    let units = |t: &str| t.encode_utf16().count();
    assert_eq!((e.offset, e.length), (units(&query[..e.bytes.start]), units(&query[e.bytes.clone()])));
    e
}

#[test]
fn errors_say_what_and_where() {
    use Code::*;
    for (query, code, message) in [
        ("«»", Syntax, "Expected a query"),
        ("MATCH (n)«»", Syntax, "RETURN"),
        ("MATCH (n) WHERE n.name = «»", Syntax, "Expected a value"),
        ("MATCH «n» RETURN n", Syntax, "round brackets"),
        ("MATCH (n «RETURN» n", Syntax, "Expected “)”"),
        ("MATCH (n)-[r]«(»m) RETURN n", Syntax, "Expected “-”"),
        ("MATCH (a)-[«*»1..2]->{1,2}(b) RETURN a", Syntax, ""),
        ("MATCH (a)«-[*3..2]->»(b) RETURN a", Syntax, "smaller"),
        ("MATCH (n) RETURN «»", Syntax, "Expected a value"),
        ("MATCH (n) RETURN n «MATCH» (m)", Syntax, "end of the query"),
        ("MATCH (n) RETURN «order»", Syntax, "keyword"),
        ("MATCH (n) WITH «n.name» RETURN 1", Syntax, "AS"),
        ("MATCH (n) RETURN n.name, «n.name»", Syntax, "Two columns"),
        ("RETURN «*»", Syntax, ""),
        ("RETURN «\"»abc", Syntax, "no end"),
        ("RETURN 1 «/*» x", Syntax, "no end"),
        ("RETURN «99999999999999999999»", Syntax, "too large"),
        ("RETURN «1a»", Syntax, "digit"),
        ("RETURN '«\\q»'", Syntax, "escape"),
        ("RETURN 1 «?» 2", Syntax, "no meaning"),
        ("RETURN 1 «!=» 2", Syntax, "<>"),
        ("MATCH (n) RETURN n LIMIT «-»1", Syntax, "whole number"),
        ("RETURN 'a' =~ «'('»", Syntax, "regular expression"),
        ("MATCH (n) WHERE «count(n)» > 1 RETURN n", Syntax, "WITH"),
        ("MATCH (n) RETURN count(«count(n)»)", Syntax, "WITH"),
        ("MATCH (n) RETURN n, count(n) ORDER BY «max(n)»", Syntax, "item"),
        ("RETURN «size()»", Syntax, "takes 1 value"),
        ("MATCH ()-[r]->(), ()-[«r»]->() RETURN r", Syntax, "already used"),
        ("MATCH p = (n), «p» = (m) RETURN p", Syntax, "already used"),
        ("«CREATE» (n) RETURN n", ReadOnly, "only read"),
        ("MATCH (n) «SET» n.name = 'x'", ReadOnly, "only read"),
        ("MATCH (n) WHERE n.name = 'x' «DETACH» DELETE n", ReadOnly, "only read"),
        ("MATCH (n) RETURN n «delete» n", ReadOnly, "only read"),
        ("«merge» (n) RETURN n", ReadOnly, "only read"),
        ("«UNWIND» [1] AS x RETURN x", Unsupported, "UNWIND"),
        ("RETURN 1 AS x «UNION» RETURN 2 AS x", Unsupported, "UNION"),
        ("RETURN «$»x", Unsupported, "Parameters"),
        ("RETURN «CASE» WHEN true THEN 1 END", Unsupported, "CASE"),
        ("RETURN «{»a: 1}", Unsupported, "Maps"),
        ("RETURN [x IN [1] «|» x]", Unsupported, "Lists built"),
        ("RETURN any(x IN [1] «WHERE» x = 1)", Unsupported, "over lists"),
        ("RETURN 1 < 2 «<» 3", Unsupported, "chained"),
        ("RETURN 2 «^» 3", Unsupported, "Powers"),
        ("RETURN 'a' «||» 'b'", Unsupported, "+"),
        ("MATCH (n:Node«&»Element) RETURN n", Unsupported, "alternatives"),
        ("MATCH (n:«!»Node) RETURN n", Unsupported, "NOT"),
        ("MATCH («(»a)-->(b)){1,2} RETURN a", Unsupported, "only one relationship"),
        ("MATCH (n «WHERE» n.name = 'x') RETURN n", Unsupported, "after the pattern"),
        ("MATCH «ALL» (a)-->(b) RETURN a", Unsupported, "SHORTEST"),
        ("MATCH «shortestPath((a)-->(b)-->(c))» RETURN a", Unsupported, "one relationship"),
        ("MATCH (n) WHERE exists«(»n.name) RETURN n", Unsupported, "IS NOT NULL"),
        ("MATCH (n) RETURN «COUNT» { (n)--() }", Unsupported, "EXISTS"),
        ("MATCH (n) WHERE n.name =~ «n.id» RETURN n", Unsupported, "quotes"),
        ("MATCH (n) RETURN n ORDER BY n «NULLS» FIRST", Unsupported, "last"),
        ("MATCH (n) RETURN «m»", UnknownName, "no variable"),
        ("MATCH (n) WHERE (n)-->(«m») RETURN n", UnknownName, "no variable"),
        ("MATCH (n), (m {name: «n».name}) RETURN n", UnknownName, "no variable"),
        ("MATCH (n) WITH n.name AS x RETURN «n»", UnknownName, "no variable"),
        ("MATCH (n) RETURN «n».name + count(*)", UnknownName, "item"),
        ("MATCH (n) RETURN n.«owner»", UnknownName, "n.prop[\"owner\"]"),
        ("MATCH (n {«owner»: 'x'}) RETURN n", UnknownName, "n.prop[\"owner\"]"),
        ("RETURN «foo»(1)", UnknownName, "no function"),
        ("MATCH (n)-[:«BusinessActor»]-() RETURN n", UnknownName, "label for nodes"),
        ("MATCH (n:«IN_VIEW») RETURN n", UnknownName, "relationship, not a node"),
        ("MATCH (n) WHERE «n.prop['Cost'] > 5» RETURN n", Type, "toInteger"),
        ("MATCH (n) WHERE «n.name = 5» RETURN n", Type, "never true"),
        ("MATCH (n) WHERE n.name IN ['a', «5»] RETURN n", Type, "never true"),
        ("MATCH (n) WHERE «n.name» RETURN n", Type, "true or false"),
        ("MATCH (n) WHERE «n < n» RETURN n", Type, "compared"),
        ("MATCH (n)-[r*]-() RETURN «r».name", Type, "a list"),
        ("MATCH (n)-[r*]-(), («r») RETURN n", Type, "not a node"),
        ("RETURN «true + 1»", Type, "calculates"),
        ("RETURN -«'a'»", Type, "number"),
        ("MATCH (n) RETURN sum(«n.prop['Cost']»)", Type, "toFloat"),
        ("RETURN length(«[1]»)", Type, "a path"),
        ("RETURN 1 IN «2»", Type, "a list"),
    ] {
        if message.is_empty() {
            assert_eq!(error(&query.replace(['«', '»'], "")).code, code, "{query}");
        } else {
            check_error(query, code, message);
        }
    }
}

#[test]
fn errors_suggest_the_nearest_name() {
    for (query, suggestion) in [
        ("MATCH (n:«ApplicationComponnent») RETURN n", Some("ApplicationComponent")),
        ("MATCH (n:«businessactor») RETURN n", Some("BusinessActor")),
        ("MATCH (n:«Businesslayer») RETURN n", Some("BusinessLayer")),
        ("MATCH (n:«Xyz») RETURN n", None),
        ("MATCH ()-[:«Servng»]-() RETURN 1", Some("Serving")),
        ("MATCH ()-[:«in_view»]-() RETURN 1", Some("IN_VIEW")),
        ("MATCH ()-[:«TriggeringRelatonship»]-() RETURN 1", None),
        ("MATCH (n) RETURN n.«nmae»", Some("name")),
        ("MATCH (node) RETURN «nod»", Some("node")),
        ("RETURN «tolowr»('x')", Some("toLower")),
    ] {
        let e = check_error(query, Code::UnknownName, "");
        assert_eq!(e.suggestion.as_deref(), suggestion, "{query}");
    }
    assert_eq!(check_error("MATCH (n) «WHRE» n.name = 'x' RETURN n", Code::Syntax, "").suggestion.as_deref(), Some("WHERE"));
}

#[test]
fn places_are_counted_as_javascript_counts() {
    // An emoji is two UTF-16 units and four bytes.
    let e = check_error("MATCH (n) WHERE n.name = '😀ä' AND n.«nam» = '日' RETURN n", Code::UnknownName, "");
    assert_eq!((e.offset, e.length, e.bytes.start), (37, 3, 40));
    let json = serde_json::to_value(&e).unwrap();
    assert_eq!(json["code"], "unknown-name");
    assert_eq!((&json["offset"], &json["length"], &json["suggestion"]), (&37.into(), &3.into(), &"name".into()));
    assert!(json.get("bytes").is_none());
}

/// Whatever the text is: an answer or an error whose place is in the text, and no panic.
#[test]
fn no_text_makes_it_panic() {
    let m = odd();
    let index = ModelIndex::build(&m);
    let at = archimate_core::index::Indexed { model: &m, index: &index };
    let options = GraphQueryOptions { max_rows: 50, max_steps: 20_000, max_values: 5_000 };
    let pieces: Vec<&str> = "MATCH OPTIONAL WHERE WITH RETURN ORDER BY SKIP LIMIT AS DISTINCT AND OR XOR NOT IN IS NULL true false STARTS ENDS CONTAINS EXISTS ANY ALL SHORTEST \
        shortestPath allShortestPaths count collect sum size nodes coalesce labels n m r p a.name n.id .prop :Element :Flow :IN_VIEW :View :Goal ( ) ( ) [ ] { } , . .. ; | + - * / % = < > <> <= \
        >= =~ -- --> <-- -[r]-> -[*]- -[*0..2]-> (n) (m) (n)--() 0 1 2 9223372036854775807 1.5 'a' \"ä\" '😀 ` $ & ! // /* */ \\ \u{0} ü 😀 (?i"
        .split_whitespace()
        .collect();
    let seeds = [
        "MATCH (a:BusinessLayer {name: 'Ä'})-[r:Flow|Triggering*1..3]->(b), (b)-->(c) WHERE a.prop['k'] = '2' AND NOT (a)<--(:Goal) RETURN a, collect(b.name) AS n ORDER BY n DESC SKIP 1 LIMIT 5",
        "MATCH p = shortestPath((a)-[*..4]-(b:Flow)) WITH p, length(p) AS l WHERE l > 1 RETURN nodes(p)[0].name, l, 'x' + toString(l) =~ 'x\\\\d'",
        "OPTIONAL MATCH ALL SHORTEST (a)-[]->{1,2}(b) WHERE EXISTS { (a)--(c) WHERE c.id IN ['a', 'b'] } RETURN DISTINCT *, count(*) + sum(1.5), -a.prop['k']",
    ];
    let mut rng = Rng(0x5EED);
    let mut accepted = 0;
    for round in 0..40_000 {
        let query = if round % 3 == 0 {
            (0..1 + rng.below(25)).map(|_| pieces[rng.below(pieces.len())]).collect::<Vec<_>>().join(if rng.below(4) == 0 { "" } else { " " })
        } else {
            let mut chars: Vec<char> = seeds[rng.below(seeds.len())].chars().collect();
            if round % 5 == 0 {
                chars.truncate(rng.below(chars.len()));
            }
            for _ in 0..rng.below(4) {
                let at = rng.below(chars.len() + 1);
                let to = (at + rng.below(6)).min(chars.len());
                let piece = pieces[rng.below(pieces.len())].chars();
                match rng.below(3) {
                    0 => drop(chars.drain(at..to)),
                    1 => drop(chars.splice(at..at, piece)),
                    _ => drop(chars.splice(at..to, piece)),
                }
            }
            chars.into_iter().collect()
        };
        match run_indexed(at, &query, &options) {
            Ok(result) => {
                accepted += 1;
                assert!(result.rows.len() <= 50 && result.rows.iter().all(|r| r.len() == result.columns.len()), "{query}");
            }
            Err(e) => {
                assert!(e.bytes.start <= e.bytes.end && e.bytes.end <= query.len(), "{query}: {e:?}");
                assert!(!e.message.is_empty());
            }
        }
    }
    assert!(accepted > 2_000, "only {accepted} were accepted");
}

// ── limits ──

/// Runs it on a small stack. A WASM module has 1 MB; an optimised build needs less than a quarter of
/// it, a debug build much more.
fn on_a_small_stack(query: String) -> Result<usize, Code> {
    let run = move || run(&shop(), &query, &GraphQueryOptions::default()).map(|r| r.rows.len()).map_err(|e| e.code);
    std::thread::Builder::new().stack_size(if cfg!(debug_assertions) { 4 << 20 } else { 256 << 10 }).spawn(run).unwrap().join().unwrap()
}

#[test]
fn deep_queries_are_refused_before_the_stack_ends() {
    let deep = MAX_DEPTH as usize - 6;
    type Nested = fn(usize) -> String;
    let nested: [Nested; 9] = [
        |n| format!("RETURN {}1{}", "(".repeat(n), ")".repeat(n)),
        |n| format!("RETURN {}{}", "[".repeat(n), "]".repeat(n)),
        |n| format!("RETURN {}true", "NOT ".repeat(n)),
        |n| format!("RETURN {}1", "- ".repeat(n)),
        |n| format!("RETURN 1{}", " + 1".repeat(n)),
        |n| format!("RETURN {}1{}", "coalesce(".repeat(n), ")".repeat(n)),
        |n| format!("WITH [1] AS x RETURN x{}", "[0]".repeat(n)),
        |n| format!("MATCH (n:Goal) RETURN {}true{}", "EXISTS { (n) WHERE ".repeat(n / 3), " }".repeat(n / 3)),
        |n| format!("MATCH (n:Goal {{name: {}'x'{}}}) RETURN n", "(".repeat(n), ")".repeat(n)),
    ];
    for (i, query) in nested.iter().enumerate() {
        assert!(!matches!(on_a_small_stack(query(deep)), Err(Code::Limit | Code::Syntax | Code::Unsupported)), "{i}");
        assert_eq!(on_a_small_stack(query(20_000)), Err(Code::Limit), "{i}");
    }
    // Long is not deep.
    assert_eq!(on_a_small_stack(format!("RETURN true{}", " AND true".repeat(10_000))), Ok(1));
    let ids = format!("MATCH (n) WHERE n.id IN ['ship'{}] RETURN n", ", 'id-0123456789abcdef'".repeat(5_000));
    assert_eq!(on_a_small_stack(ids), Ok(1));
    // The longest pattern, and one longer.
    let chain = |n: usize| format!("MATCH (:Element){} RETURN 1", "--()".repeat(n));
    assert_eq!(on_a_small_stack(chain((MAX_PARTS - 3) / 2)), Ok(0));
    assert_eq!(on_a_small_stack(chain(MAX_PARTS)), Err(Code::Limit));
    assert_eq!(on_a_small_stack(format!("RETURN 1{}", ", 1".repeat(MAX_PARTS))), Err(Code::Limit));
    assert_eq!(on_a_small_stack(format!("RETURN '{}'", "x".repeat(MAX_TEXT))), Err(Code::Limit));
    assert_eq!(on_a_small_stack(format!("{}RETURN 1", "WITH 1 AS x ".repeat(MAX_PARTS))), Err(Code::Limit));
}

/// Everything connected with everything: 40 elements, 1,560 relationships.
fn dense() -> Model {
    let ids: Vec<String> = (0..40).map(|i| format!("e{i}")).collect();
    let elements: Vec<E> = ids.iter().map(|id| (id.as_str(), "BusinessRole", id.as_str(), &[][..])).collect();
    let pairs: Vec<(String, usize, usize)> = (0..40).flat_map(|a| (0..40).filter(move |b| *b != a).map(move |b| (format!("r{a}-{b}"), a, b))).collect();
    let relationships: Vec<R> = pairs.iter().map(|(id, a, b)| (id.as_str(), "Flow", "", ids[*a].as_str(), ids[*b].as_str())).collect();
    model(&elements, &relationships, &[])
}

#[test]
fn queries_that_explode_end() {
    let m = dense();
    let double = |n: usize, by: &str| format!("WITH {by} AS x {}RETURN size(x)", "WITH x + x AS x ".repeat(n));
    for query in [
        "MATCH (a)-[*]-(b) RETURN count(*)".to_string(),
        "MATCH (a)-[*]->(b) RETURN DISTINCT b".into(),
        "MATCH (a), (b), (c), (d) RETURN count(*)".into(),
        "MATCH (a)-->(b)-->(c)-->(d)-->(e)-->(f) RETURN count(*)".into(),
        "MATCH (a)-->(b)-->(c)-->(d) RETURN a, b, c, d ORDER BY d".into(),
        "MATCH (a)-->(b)-->(c)-->(d) RETURN collect([a, b, c, d])".into(),
        "MATCH (a)-->(b)-->(c)-->(d) RETURN a, b, c, d, count(*)".into(),
        "MATCH (a)-->(b)-->(c)-->(d) WHERE d.name + a.name = 'x' RETURN a".into(),
        "MATCH (a:Element) WHERE NOT EXISTS { (a)-[*]->(b:Goal) } RETURN a".into(),
        "MATCH p = allShortestPaths((a)-[*]-(b)) MATCH q = allShortestPaths((c)-[*]-(d)) RETURN count(*)".into(),
        "MATCH p = (a)-[*]-(b) WHERE length(p) > 30 RETURN p".into(),
        double(90, "'0123456789'"),
        double(90, "[1, 2, 3]"),
        format!("WITH [1] AS x {}RETURN x", "WITH [x, x] AS x ".repeat(90)),
        format!("WITH [1] AS x {}RETURN x = x", "WITH [x, x, x, x, x, x, x, x] AS x ".repeat(12)),
    ] {
        let start = std::time::Instant::now();
        let e = run(&m, &query, &GraphQueryOptions { max_steps: 2_000_000, max_values: 300_000, ..Default::default() }).expect_err(&query);
        assert_eq!(e.code, Code::Limit, "{query}: {e:?}");
        assert!(e.length > 0, "{query}: the clause is named");
        assert!(start.elapsed().as_secs() < 20, "{query}: {:?}", start.elapsed());
        // a debug build on a busy machine
    }
}

#[test]
fn too_many_rows_are_cut_and_the_result_says_so() {
    let m = dense();
    let ask = |query: &str, max_rows| run(&m, query, &GraphQueryOptions { max_rows, ..Default::default() }).unwrap();
    let all = ask("MATCH (a)-->(b) RETURN a, b ORDER BY b.name", 10_000);
    assert_eq!((all.rows.len(), all.truncated), (1560, false));
    let cut = ask("MATCH (a)-->(b) RETURN a, b ORDER BY b.name", 100);
    assert_eq!((&cut.rows[..], cut.truncated), (&all.rows[..100], true));
    assert!(!ask("MATCH (a)-->(b) RETURN a, b LIMIT 100", 100).truncated);
    assert!(!ask("MATCH (a)-->(b) RETURN a, b", 1560).truncated);
    // It stops there: this pattern has more than a million matches of three steps alone.
    let cut = ask("MATCH (a)-[*]->(b) RETURN a, b", 100);
    assert!(cut.truncated && cut.rows.len() == 100 && cut.steps < 20_000, "{}", cut.steps);
    let first = ask("MATCH (a)-[*]->(b) WITH a, b LIMIT 3 MATCH (b)-->(c) RETURN count(*)", 100);
    assert!(!first.truncated && first.steps < 20_000, "{}", first.steps);
    assert_eq!(show(&first.rows[0][0]), "117");
}

/// A regular expression cannot take exponential time, nor grow without end.
#[test]
fn regular_expressions_stay_small() {
    let long = "a".repeat(50_000);
    let m = model(&[("a", "Goal", &long, &[])], &[], &[]);
    assert_eq!(rows(&m, "MATCH (n:Goal) RETURN n.name =~ '(a+)+b'"), ["false"]);
    assert_eq!(error("RETURN 'a' =~ '((a{1,1000}){1,1000}){1,1000}'").code, Code::Syntax);
    assert_eq!(error(r"RETURN 'a' =~ '(a)\\1'").code, Code::Syntax);
}

// ── files that are not in order ──

#[test]
fn an_id_twice_is_repaired_before_a_query() {
    // Reading the file gives the first two new ids; the relationship ends at the last one (story 159).
    let mut elements: Vec<E> = vec![("x", "Goal", "first", &[]), ("x", "Goal", "second", &[]), ("y", "Goal", "y", &[]), ("x", "Node", "third", &[])];
    let ids: Vec<String> = (0..40).map(|i| format!("e{i}")).collect();
    elements.extend(ids.iter().map(|id| (id.as_str(), "BusinessRole", "e", &[][..])));
    let m = model(&elements, &[("r", "Flow", "", "y", "x"), ("s", "Flow", "", "e1", "e2")], &[]);
    assert_eq!(rows(&m, "MATCH (n:Goal) RETURN n"), ["first", "second", "y"]);
    assert_eq!(rows(&m, "MATCH (n:Element) RETURN count(n)"), ["44"]);
    assert_eq!(rows(&m, "MATCH (a:Element)-[r]-(b) RETURN r.id, a.name, b.name"), ["r, y, third", "r, third, y", "s, e, e", "s, e, e"]);
}

#[test]
fn the_fixtures_can_be_asked() {
    for xml in FIXTURES {
        let ed = Editor::new(from_archimate_xml(xml).unwrap(), 1);
        let ask = |q: &str| run_indexed(ed.indexed(), q, &GraphQueryOptions::default()).unwrap().rows;
        let elements: Vec<String> = ask("MATCH (n:Element) RETURN n.id").iter().map(|r| show(&r[0])).collect();
        assert_eq!(elements, ed.model().elements().map(|e| e.common.id.clone()).collect::<Vec<_>>());
        let ends: Vec<String> = ask("MATCH (a)-[r]->(b) RETURN r.id, a.id, b.id ORDER BY r").iter().map(|r| r.iter().map(show).collect()).collect();
        assert_eq!(ends, ed.model().relationships().map(|r| [&*r.common.id, &r.source, &r.target].concat()).collect::<Vec<_>>());
    }
}
