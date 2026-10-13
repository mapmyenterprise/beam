//! ArchiMate element types as Archi knows them: default folder and default figure size.
//!
//! Folder mapping: `ArchimateModel.getDefaultFolderForObject` (knowledge/archi-internals/metamodel.md).
//! Sizes: `…UIProvider#getDefaultSize` (knowledge/archi-internals/diagram-model.md).

use serde::Serialize;

/// Archi `FolderType` literals of the top-level folders.
pub const FOLDER_RELATIONS: &str = "relations";
pub const FOLDER_DIAGRAMS: &str = "diagrams";

#[derive(Debug, Clone, Copy, Serialize)]
pub struct ElementType {
    /// EClass / xsi:type name, e.g. `BusinessActor`.
    pub kind: &'static str,
    /// Top-level folder (`FolderType` literal) new elements of this type go into.
    pub folder: &'static str,
}

macro_rules! types {
    ($folder:literal: $($kind:ident),* $(,)?) => {
        [$(ElementType { kind: stringify!($kind), folder: $folder }),*]
    };
}

const STRATEGY: [ElementType; 4] = types!("strategy": Resource, Capability, ValueStream, CourseOfAction);
const BUSINESS: [ElementType; 13] = types!("business":
    BusinessActor, BusinessRole, BusinessCollaboration, BusinessInterface, BusinessProcess, BusinessFunction,
    BusinessInteraction, BusinessEvent, BusinessService, BusinessObject, Contract, Representation, Product);
const APPLICATION: [ElementType; 9] = types!("application":
    ApplicationComponent, ApplicationCollaboration, ApplicationInterface, ApplicationFunction,
    ApplicationInteraction, ApplicationProcess, ApplicationEvent, ApplicationService, DataObject);
const TECHNOLOGY: [ElementType; 17] = types!("technology":
    Node, Device, SystemSoftware, TechnologyCollaboration, TechnologyInterface, Path, CommunicationNetwork,
    TechnologyFunction, TechnologyProcess, TechnologyInteraction, TechnologyEvent, TechnologyService, Artifact,
    Equipment, Facility, DistributionNetwork, Material);
const MOTIVATION: [ElementType; 10] = types!("motivation":
    Stakeholder, Driver, Assessment, Goal, Outcome, Principle, Requirement, Constraint, Meaning, Value);
const IMPLEMENTATION: [ElementType; 5] = types!("implementation_migration":
    WorkPackage, Deliverable, ImplementationEvent, Plateau, Gap);
const OTHER: [ElementType; 3] = types!("other": Grouping, Location, Junction);

/// All 61 element types (60 ArchiMate elements + Junction), in Archi's palette order per layer.
pub fn element_types() -> impl Iterator<Item = &'static ElementType> {
    STRATEGY.iter().chain(&BUSINESS).chain(&APPLICATION).chain(&TECHNOLOGY).chain(&MOTIVATION)
        .chain(&IMPLEMENTATION).chain(&OTHER)
}

pub fn element_type(kind: &str) -> Option<&'static ElementType> {
    element_types().find(|t| t.kind == kind)
}

/// Default figure size for a new diagram object of an element type (figure type 0).
pub fn default_size(kind: &str) -> (i32, i32) {
    match kind {
        "Junction" => (15, 15),
        "Grouping" => (400, 140),
        _ => (120, 55),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rules::CONCEPTS;

    #[test]
    fn catalog_covers_every_matrix_concept() {
        let kinds: Vec<&str> = element_types().map(|t| t.kind).collect();
        assert_eq!(kinds.len(), 61);
        for c in CONCEPTS.iter().filter(|c| **c != "Relationship") {
            assert!(kinds.contains(c), "{c} missing from catalog");
        }
    }
}
