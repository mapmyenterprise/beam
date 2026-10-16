//! The compiled matrix must agree with real Archi on every cell.
//! Oracle: tests/fixtures/relationship-matrix.csv from tests/build-fixture-relationship-matrix.ajs.

use archimate_core::rules::{allowed_relationships, CONCEPTS, RELATIONSHIPS};

const ORACLE: &str = include_str!("../../../tests/fixtures/relationship-matrix.csv");

/// A concrete relationship type stands in for the `Relationship` pseudo concept.
fn as_kind(concept: &str) -> &str {
    if concept == "Relationship" {
        "AssociationRelationship"
    } else {
        concept
    }
}

#[test]
fn matrix_matches_archi_on_every_cell() {
    let mut cells = 0;
    let mut mismatches = Vec::new();
    for line in ORACLE.lines().skip(1).filter(|l| !l.trim().is_empty()) {
        let mut parts = line.trim_end_matches('\r').splitn(3, ',');
        let (s, t, archi) = (parts.next().unwrap(), parts.next().unwrap(), parts.next().unwrap_or(""));
        let archi: Vec<&str> = archi.split('|').filter(|x| !x.is_empty()).collect();
        let ours = allowed_relationships(as_kind(s), as_kind(t));
        if ours != archi {
            mismatches.push(format!("{s} -> {t}: archi {archi:?}, ours {ours:?}"));
        }
        cells += 1;
    }
    assert_eq!(cells, CONCEPTS.len() * CONCEPTS.len(), "oracle must cover the full matrix");
    assert!(mismatches.is_empty(), "{} mismatches:\n{}", mismatches.len(), mismatches.join("\n"));
    assert_eq!(RELATIONSHIPS.len(), 11);
}

mod concept_level {
    use std::collections::HashMap;

    use archimate_core::from_archimate_xml;
    use archimate_core::rules::{validate, Rules, Violation};

    const MODEL: &str = include_str!("../../../tests/fixtures/junctions.archimate");
    const CANDIDATES: &str = include_str!("../../../tests/fixtures/junctions-candidates.csv");

    #[test]
    fn junction_and_endpoint_rules_match_archi() {
        let model = from_archimate_xml(MODEL).unwrap();
        let ids: HashMap<String, String> = model
            .elements()
            .map(|e| (e.common.name.clone().unwrap_or_default(), e.common.id.clone()))
            .chain(model.relationships().map(|r| (r.common.name.clone().unwrap_or_default(), r.common.id.clone())))
            .collect();
        let rules = Rules::new(&model);
        let mut mismatches = Vec::new();
        let mut count = 0;
        for line in CANDIDATES.lines().skip(1).filter(|l| !l.trim().is_empty()) {
            let f: Vec<&str> = line.trim_end_matches('\r').split(',').collect();
            let result = rules.check(&ids[f[0]], &ids[f[1]], f[2]);
            let ours = if result.is_ok() { "allowed" } else { "rejected" };
            if ours != f[3] {
                mismatches.push(format!("{} -[{}]-> {}: archi {}, ours {:?}", f[0], f[2], f[1], f[3], result));
            }
            count += 1;
        }
        assert_eq!(count, 16);
        assert!(mismatches.is_empty(), "{}", mismatches.join("\n"));
    }

    #[test]
    fn archi_written_models_have_no_issues() {
        for xml in [MODEL, include_str!("../../../tests/fixtures/basic.archimate")] {
            let issues = validate(&from_archimate_xml(xml).unwrap());
            assert!(issues.is_empty(), "{issues:?}");
        }
    }

    #[test]
    fn flags_forged_invalid_relationships() {
        // Archi loads such files without complaint (no rule check on load).
        let xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<archimate:model xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance" xmlns:archimate="http://www.archimatetool.com/archimate" name="forged" id="m" version="5.0.0">
  <folder name="Business" id="f1" type="business">
    <element xsi:type="archimate:BusinessObject" name="Obj" id="obj"/>
    <element xsi:type="archimate:BusinessActor" name="Actor" id="actor"/>
  </folder>
  <folder name="Relations" id="f2" type="relations">
    <element xsi:type="archimate:TriggeringRelationship" id="bad" source="obj" target="actor"/>
    <element xsi:type="archimate:AssignmentRelationship" id="dangling" source="actor" target="nowhere"/>
    <element xsi:type="archimate:AssociationRelationship" id="ok" source="obj" target="actor"/>
  </folder>
</archimate:model>"#;
        let issues = validate(&from_archimate_xml(xml).unwrap());
        let by_id: HashMap<&str, &Violation> = issues.iter().map(|i| (i.relationship_id.as_str(), &i.violation)).collect();
        assert_eq!(by_id.len(), 2, "{issues:?}");
        assert_eq!(by_id["bad"], &Violation::NotAllowed);
        assert_eq!(by_id["dangling"], &Violation::DanglingReference { id: "nowhere".into() });
    }
}
