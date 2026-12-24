//! Typed ArchiMate model, mirroring Archi's EMF metamodel (`sources/archi/com.archimatetool.model/model/archimate.ecore`).
//!
//! Every type carries `extra_attrs` / `extra_children` for parts of the file format the typed
//! model does not cover yet, so loading and saving an Archi file never drops data.

use serde::{Deserialize, Serialize};

use crate::xml::Node;

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct Property {
    pub key: Option<String>,
    pub value: Option<String>,
}

/// Fields shared by every model object (EMF: Nameable, Identifier, Documentable, Properties).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct Common {
    pub id: String,
    pub name: Option<String>,
    pub documentation: Option<String>,
    pub properties: Vec<Property>,
    /// Attributes not modelled explicitly, e.g. `profiles`, `accessType`, `fillColor`.
    pub extra_attrs: Vec<(String, String)>,
    /// Child elements not modelled explicitly, e.g. `feature`, `metadata`, `content`.
    pub extra_children: Vec<Node>,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Model {
    pub common: Common,
    pub version: Option<String>,
    pub purpose: Option<String>,
    pub folders: Vec<Folder>,
    /// Image bytes by archive path (`images/<name>.png`), from an archive-format file
    /// (knowledge/archi-internals/file-format.md §4). Not part of the XML.
    #[serde(skip)]
    pub images: std::collections::BTreeMap<String, Vec<u8>>,
    /// The ids reading the file had to repair (story 159), for whoever opened it to say so.
    #[serde(skip)]
    pub repaired: crate::ids::Repairs,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct Folder {
    pub common: Common,
    /// Archi `FolderType` literal for top-level folders (`business`, `relations`, `diagrams`, …);
    /// `None` for user-created sub-folders.
    pub kind: Option<String>,
    pub folders: Vec<Folder>,
    pub items: Vec<Item>,
}

/// A folder entry. Boxed, so a folder's list holds pointers: inserting into or removing from a
/// folder of 50,000 entries moves 8 bytes per entry, not the whole objects (backlog 45).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub enum Item {
    Element(Box<Element>),
    Relationship(Box<Relationship>),
    Diagram(Box<Diagram>),
    /// Anything else stored in a folder (sketch models, canvas models, …), kept verbatim.
    Other(Box<Node>),
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct Element {
    pub common: Common,
    /// EClass name without namespace prefix, e.g. `BusinessActor`, `Junction`.
    pub kind: String,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct Relationship {
    pub common: Common,
    /// EClass name, e.g. `CompositionRelationship`.
    pub kind: String,
    pub source: String,
    pub target: String,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct Diagram {
    pub common: Common,
    pub viewpoint: Option<String>,
    pub children: Vec<DiagramObject>,
}

/// Archi stores `-1` for width/height meaning "use the figure's default size".
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct Bounds {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

impl Default for Bounds {
    fn default() -> Self {
        Bounds { x: 0, y: 0, width: -1, height: -1 }
    }
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct DiagramObject {
    pub common: Common,
    /// EClass name, e.g. `DiagramObject`, `Group`, `Note`, `DiagramModelReference` (xsi:type names).
    pub kind: String,
    /// Referenced ArchiMate element id (only for `DiagramObject`).
    pub archimate_element: Option<String>,
    /// Bounds relative to the parent object (or the diagram for top-level objects).
    pub bounds: Option<Bounds>,
    pub children: Vec<DiagramObject>,
    pub source_connections: Vec<Connection>,
    /// Ids of connections ending here, in Archi's list order (`targetConnections`). Archi appends
    /// on connect, so after edits this is not document order; the connection ops maintain it.
    pub target_connections: Vec<String>,
}

/// Bendpoint stored as offsets from the connection's source and target anchors.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct Bendpoint {
    pub start_x: i32,
    pub start_y: i32,
    pub end_x: i32,
    pub end_y: i32,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct Connection {
    pub common: Common,
    /// EClass name: `Connection` (ArchiMate relationship) or `DiagramModelConnection` (plain line).
    pub kind: String,
    /// Diagram object ids.
    pub source: String,
    pub target: String,
    pub archimate_relationship: Option<String>,
    pub bendpoints: Vec<Bendpoint>,
    /// Connections attached to this connection (`targetConnections`), in Archi's list order.
    pub target_connections: Vec<String>,
}

impl Item {
    /// The item's id (`None` for a kept-verbatim item without one).
    pub fn id(&self) -> Option<&str> {
        match self {
            Item::Element(e) => Some(&e.common.id),
            Item::Relationship(r) => Some(&r.common.id),
            Item::Diagram(d) => Some(&d.common.id),
            Item::Other(n) => n.attr("id"),
        }
    }
}

/// Default figure size Archi uses when width/height are `-1`.
pub const DEFAULT_FIGURE_SIZE: (i32, i32) = (120, 55);

impl Model {
    /// Depth-first iterator over all folders.
    pub fn all_folders(&self) -> Vec<&Folder> {
        fn walk<'a>(f: &'a Folder, out: &mut Vec<&'a Folder>) {
            out.push(f);
            for sub in &f.folders {
                walk(sub, out);
            }
        }
        let mut out = Vec::new();
        for f in &self.folders {
            walk(f, &mut out);
        }
        out
    }

    pub fn elements(&self) -> impl Iterator<Item = &Element> {
        self.all_folders().into_iter().flat_map(|f| f.items.iter()).filter_map(|i| match i {
            Item::Element(e) => Some(e.as_ref()),
            _ => None,
        })
    }

    pub fn relationships(&self) -> impl Iterator<Item = &Relationship> {
        self.all_folders().into_iter().flat_map(|f| f.items.iter()).filter_map(|i| match i {
            Item::Relationship(r) => Some(r.as_ref()),
            _ => None,
        })
    }

    pub fn diagrams(&self) -> impl Iterator<Item = &Diagram> {
        self.all_folders().into_iter().flat_map(|f| f.items.iter()).filter_map(|i| match i {
            Item::Diagram(d) => Some(d.as_ref()),
            _ => None,
        })
    }

    pub fn element(&self, id: &str) -> Option<&Element> {
        self.elements().find(|e| e.common.id == id)
    }

    pub fn element_mut(&mut self, id: &str) -> Option<&mut Element> {
        fn walk<'a>(folders: &'a mut [Folder], id: &str) -> Option<&'a mut Element> {
            for f in folders {
                for item in &mut f.items {
                    if let Item::Element(e) = item {
                        if e.common.id == id {
                            return Some(e);
                        }
                    }
                }
                if let Some(e) = walk(&mut f.folders, id) {
                    return Some(e);
                }
            }
            None
        }
        walk(&mut self.folders, id)
    }
}
