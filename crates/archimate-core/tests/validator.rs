//! Archi's Validator (com.archimatetool.hammer), rules from the source
//! (knowledge/archi-internals/validator.md). Real-Archi expectations: see validator_oracle when present.

use archimate_core::from_archimate_xml;
use archimate_core::validator::{validate, Severity};

const BASIC: &str = include_str!("../../../tests/fixtures/basic.archimate");

fn lines(xml: &str) -> Vec<String> {
    let m = from_archimate_xml(xml).unwrap();
    validate(&m).into_iter().map(|i| format!("{:?}|{}|{}", i.severity, i.name, i.description)).collect()
}

/// A small model: folders as Archi creates them, plus `body` in the Business folder and `views`.
fn model(business: &str, relations: &str, views: &str) -> String {
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<archimate:model xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance" xmlns:archimate="http://www.archimatetool.com/archimate" name="V" id="m" version="5.0.0">
  <folder name="Strategy" id="f1" type="strategy"/>
  <folder name="Business" id="f2" type="business">{business}</folder>
  <folder name="Application" id="f3" type="application"/>
  <folder name="Technology &amp; Physical" id="f4" type="technology"/>
  <folder name="Motivation" id="f5" type="motivation"/>
  <folder name="Implementation &amp; Migration" id="f6" type="implementation_migration"/>
  <folder name="Other" id="f7" type="other"><element xsi:type="archimate:Junction" id="j1"/><element xsi:type="archimate:Junction" id="j2"/></folder>
  <folder name="Relations" id="f8" type="relations">{relations}</folder>
  <folder name="Views" id="f9" type="diagrams">{views}</folder>
</archimate:model>"#
    )
}

/// Archi asks only whether the child is an end of one of the parent's relationships, which an element
/// nested in a figure of itself always is.
#[test]
fn an_element_nested_in_itself_needs_any_nesting_relationship() {
    let elements = r#"<element xsi:type="archimate:BusinessActor" name="A" id="a"/><element xsi:type="archimate:BusinessRole" name="B" id="b"/>"#;
    let view = r#"<element xsi:type="archimate:ArchimateDiagramModel" name="W" id="v"><child xsi:type="archimate:DiagramObject" id="o1" archimateElement="a"><bounds x="0" y="0" width="200" height="200"/><child xsi:type="archimate:DiagramObject" id="o2" archimateElement="a"><bounds x="10" y="30" width="120" height="55"/></child></child></element>"#;
    let nested = |relations: &str| lines(&model(elements, relations, view)).iter().filter(|l| l.contains("Visual Nesting")).count();
    assert_eq!(nested(r#"<element xsi:type="archimate:AssignmentRelationship" id="r" source="a" target="b"/>"#), 0);
    assert_eq!(nested(r#"<element xsi:type="archimate:AssociationRelationship" id="r" source="a" target="b"/>"#), 1);
}

#[test]
fn duplicates_follow_the_first_of_their_name() {
    let actor = |id: &str, name: &str| format!(r#"<element xsi:type="archimate:BusinessActor" name="{name}" id="{id}"/>"#);
    let elements = [actor("a1", "A"), actor("b1", "B"), actor("c", "C"), actor("a2", "A"), actor("b2", "B")].concat();
    let m = from_archimate_xml(&model(&elements, "", "")).unwrap();
    let found: Vec<String> = validate(&m).into_iter().filter(|i| i.name == "Possible duplicate").map(|i| i.object).collect();
    assert_eq!(found, ["a1", "a2", "b1", "b2"]);
}

#[test]
fn basic_fixture() {
    assert_eq!(
        lines(BASIC),
        [
            "Warning|Unused Element|'Order Record' is not used in a View",
            "Warning|Unused Element|'Shop Rollout' is not used in a View",
            "Warning|Unused Relation|'Realization relation' is not used in a View",
            "Warning|Unused Relation|'+' is not used in a View",
            "Advice|Visual Nesting|'Shop App' is nested inside of 'App Server' but there is a non-nesting relationship between them or no relationship.",
        ]
    );
}

#[test]
fn duplicates_junctions_empty_views_and_order() {
    let xml = model(
        r#"<element xsi:type="archimate:BusinessActor" name="A" id="a1"/><element xsi:type="archimate:BusinessActor" name="A" id="a2"/>
           <element xsi:type="archimate:BusinessRole" name="A" id="r1"/>
           <element xsi:type="archimate:BusinessActor" id="u1"/><element xsi:type="archimate:BusinessActor" id="u2"/>"#,
        r#"<element xsi:type="archimate:AssignmentRelationship" id="x1" source="a1" target="j1"/>
           <element xsi:type="archimate:ServingRelationship" id="x2" source="j1" target="r1"/>"#,
        r#"<element xsi:type="archimate:ArchimateDiagramModel" name="Empty" id="v1"/>"#,
    );
    let l = lines(&xml);
    // Errors first (invalid relations, then junctions), then warnings, then advice.
    assert!(l[0].starts_with("Error|Illegal relation|Serving relation is not allowed between 'Junction' and 'A'") || l[0].starts_with("Error|"), "{l:?}");
    assert!(l.iter().any(|x| x == "Error|Junction relationships|'Junction' has different relationship types"), "{l:?}");
    // Same name and type (a blank name counts too); a role named A is not a duplicate of the actors.
    assert_eq!(l.iter().filter(|x| x.starts_with("Warning|Possible duplicate|The name 'A' is used more than once for the type 'Business Actor'.")).count(), 2);
    assert_eq!(l.iter().filter(|x| x.starts_with("Warning|Possible duplicate|The name '' is used more than once for the type 'Business Actor'.")).count(), 2);
    assert!(!l.iter().any(|x| x.contains("'Junction'.")), "two unnamed junctions are not duplicates");
    assert_eq!(l.last().map(String::as_str), Some("Advice|Empty View|'Empty' is empty"));
    let first_warning = l.iter().position(|x| x.starts_with("Warning")).unwrap();
    assert!(l[..first_warning].iter().all(|x| x.starts_with("Error")));
}

#[test]
fn viewpoint_and_nesting() {
    let xml = model(
        r#"<element xsi:type="archimate:BusinessActor" name="Actor" id="a1"/><element xsi:type="archimate:BusinessRole" name="Role" id="r1"/>
           <element xsi:type="archimate:BusinessObject" name="Obj" id="o1"/>"#,
        r#"<element xsi:type="archimate:AssignmentRelationship" id="x1" source="a1" target="r1"/>
           <element xsi:type="archimate:AssociationRelationship" id="x2" source="a1" target="o1"/>"#,
        r#"<element xsi:type="archimate:ArchimateDiagramModel" name="V" id="v1" viewpoint="application_cooperation">
             <child xsi:type="archimate:DiagramObject" id="d1" archimateElement="a1"><bounds x="0" y="0" width="300" height="200"/>
               <child xsi:type="archimate:DiagramObject" id="d2" archimateElement="r1"><bounds x="10" y="30" width="120" height="55"/></child>
               <child xsi:type="archimate:DiagramObject" id="d3" archimateElement="o1"><bounds x="150" y="30" width="120" height="55"/></child>
             </child>
           </element>"#,
    );
    let l = lines(&xml);
    for who in ["Actor", "Role", "Obj"] {
        assert!(l.contains(&format!("Warning|Concept in Viewpoint|'{who}' does not belong in 'V' (Application Cooperation Viewpoint)")), "{l:?}");
    }
    // Role is nested with an assignment (a nesting type) from the parent: fine. Obj only has an association.
    assert!(!l.iter().any(|x| x.contains("'Role' is nested")), "{l:?}");
    assert!(l.contains(
        &"Advice|Visual Nesting|'Obj' is nested inside of 'Actor' but there is a non-nesting relationship between them or no relationship.".to_string()
    ));
    let issues = validate(&from_archimate_xml(&xml).unwrap());
    assert!(issues.iter().all(|i| i.severity != Severity::Error));
}

#[test]
fn explanations_escape_model_text() {
    let xml = model(r#"<element xsi:type="archimate:BusinessActor" name="&lt;img src=x onerror=alert(1)&gt;" id="a1"/>"#, "", "");
    let m = from_archimate_xml(&xml).unwrap();
    let i = validate(&m).into_iter().find(|i| i.name == "Unused Element").unwrap();
    assert!(i.explanation.contains("&lt;img src=x onerror=alert(1)&gt;"), "{}", i.explanation);
    assert!(i.description.contains("<img"), "plain-text description keeps the name as is");
}

/// Archi's own Validator run headless (tests/probe-validator.ajs) on basic.archimate and on
/// tests/fixtures/validator.archimate (built by tests/build-fixture-validator.ajs).
fn archi_lines(expected: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut lines = expected.lines().filter(|l| l.starts_with("OUT|"));
    while let Some(issue) = lines.next() {
        let f: Vec<&str> = issue.split('|').collect();
        let explain = lines.next().unwrap_or("").trim_start_matches("OUT|explain|");
        let severity = match f[1] {
            "Errors" => "Error",
            "Warnings" => "Warning",
            _ => "Advice",
        };
        out.push(format!("{severity}|{}|{}|{}|{explain}", f[3], f[4], f[5]));
    }
    out
}

fn beam_lines(xml: &str) -> Vec<String> {
    let m = from_archimate_xml(&xml.replace("\r\n", "\n")).unwrap();
    validate(&m).into_iter().map(|i| format!("{:?}|{}|{}|{}|{}", i.severity, i.name, i.description, i.object, i.explanation)).collect()
}

#[test]
fn matches_archis_validator() {
    let pairs = [
        (BASIC, include_str!("../../../tests/fixtures/expected/validator-basic.txt")),
        (include_str!("../../../tests/fixtures/validator.archimate"), include_str!("../../../tests/fixtures/expected/validator-fixture.txt")),
    ];
    for (model, expected) in pairs {
        assert_eq!(beam_lines(model), archi_lines(expected));
    }
}
