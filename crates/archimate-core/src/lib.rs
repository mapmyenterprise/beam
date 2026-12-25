//! ArchiMate model core: typed model plus lossless read/write of Archi's native `.archimate` format.
//!
//! Reference implementation is Archi (`sources/archi`, see `knowledge/archi-internals/`).

pub mod analysis;
pub mod anchors;
pub mod archive;
pub mod arm;
pub mod batch;
pub mod catalog;
pub mod compare;
pub mod csv;
pub mod csv_import;
pub mod edit;
pub mod graph_query;
pub mod ids;
pub mod import_review;
pub mod importer;
pub mod index;
pub mod labels;
pub mod legend;
pub mod listing;
pub mod magic;
pub mod manhattan;
pub mod markdown;
pub mod merge3;
pub mod model;
pub mod oef;
pub mod query;
pub mod rules;
pub mod script;
pub mod snap;
pub mod sync;
pub mod tables;
pub mod template;
pub mod text;
pub mod tree;
pub mod validator;
pub mod view;
pub mod viewpoints;
pub mod visualiser;
pub mod xlsx;
pub mod xml;

mod io;
mod nesting;

pub use io::{from_archimate_xml, to_archimate_xml};
pub use model::*;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("XML error: {0}")]
    Xml(String),
    #[error("not an Archi model: {0}")]
    Format(String),
    /// More than [`archive::load_at_most`] was to take.
    #[error("the model is too large")]
    TooLarge,
}
