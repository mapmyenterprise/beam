//! Archi's Magic Connector (`MagicConnectionCreationTool`, story 90a): what it offers when a
//! connection from a concept ends on empty space (a new element and a relationship to it) or on
//! another concept (the relationships both ways). The command that creates a new element with its
//! relationship is [`crate::edit::Command::CreateElementAndConnection`].
//!
//! Checked against real Archi: `tests/build-fixture-magic-connector.ajs` (`tests/magic_oracle.rs`).
//! See knowledge/archi-internals/canvas.md, "Magic Connector".

use serde::Serialize;

use crate::rules::{Rules, RELATIONSHIPS};

/// The element groups of the tool's menus, in its order (`ArchimateModelUtils.get…Classes`).
/// "Other" is `getOtherClasses()` + `getConnectorClasses()`. The palette and the model tree group
/// Physical with Technology; the Magic Connector keeps it apart.
pub const GROUPS: [(&str, &[&str]); 8] = [
    ("Strategy", &["Resource", "Capability", "ValueStream", "CourseOfAction"]),
    (
        "Business",
        &[
            "BusinessActor",
            "BusinessRole",
            "BusinessCollaboration",
            "BusinessInterface",
            "BusinessProcess",
            "BusinessFunction",
            "BusinessInteraction",
            "BusinessEvent",
            "BusinessService",
            "BusinessObject",
            "Contract",
            "Representation",
            "Product",
        ],
    ),
    (
        "Application",
        &[
            "ApplicationComponent",
            "ApplicationCollaboration",
            "ApplicationInterface",
            "ApplicationFunction",
            "ApplicationInteraction",
            "ApplicationProcess",
            "ApplicationEvent",
            "ApplicationService",
            "DataObject",
        ],
    ),
    (
        "Technology",
        &[
            "Node",
            "Device",
            "SystemSoftware",
            "TechnologyCollaboration",
            "TechnologyInterface",
            "Path",
            "CommunicationNetwork",
            "TechnologyFunction",
            "TechnologyProcess",
            "TechnologyInteraction",
            "TechnologyEvent",
            "TechnologyService",
            "Artifact",
        ],
    ),
    ("Physical", &["Equipment", "Facility", "DistributionNetwork", "Material"]),
    ("Motivation", &["Stakeholder", "Driver", "Assessment", "Goal", "Outcome", "Principle", "Requirement", "Constraint", "Meaning", "Value"]),
    ("Implementation & Migration", &["WorkPackage", "Deliverable", "ImplementationEvent", "Plateau", "Gap"]),
    ("Other", &["Location", "Grouping", "Junction"]),
];

/// One group of new element types under a relationship type.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct MagicGroup {
    /// "Strategy", "Business", …, "Other" (the tool's menu texts).
    pub label: String,
    pub kinds: Vec<String>,
}

/// A relationship type the tool offers from a source to a new element, with the element types.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct MagicRelation {
    pub kind: String,
    /// Non-empty groups only.
    pub groups: Vec<MagicGroup>,
}

/// The relationship-first menu for a connection from concept `source` to empty space
/// (`addConnectionActions(menu, source)`): every relationship type that may start at `source`,
/// each with the element types a new target may have, in groups. Types and groups with nothing
/// in them are left out, as the tool disposes empty menus. A viewpoint filter is the caller's.
pub fn new_target_menu(rules: &Rules, source: &str) -> Vec<MagicRelation> {
    RELATIONSHIPS
        .iter()
        .filter(|rel| rules.valid_start(source, rel))
        .filter_map(|rel| {
            let groups: Vec<MagicGroup> = GROUPS
                .iter()
                .filter_map(|(label, kinds)| {
                    let kinds: Vec<String> = kinds.iter().filter(|k| rules.check_new_target(source, k, rel).is_ok()).map(|k| k.to_string()).collect();
                    (!kinds.is_empty()).then(|| MagicGroup { label: label.to_string(), kinds })
                })
                .collect();
            (!groups.is_empty()).then(|| MagicRelation { kind: rel.to_string(), groups })
        })
        .collect()
}
