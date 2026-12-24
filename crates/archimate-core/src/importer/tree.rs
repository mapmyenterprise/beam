//! The target of an import as flat lists: finding an object by id and moving it to another folder
//! take the same short time whatever the size of the model.

use std::collections::HashMap;

use crate::catalog;
use crate::model::*;

use super::item_kind;

/// A place in one of the lists; the number says which move of the object it belongs to.
type Listed = (u32, u32);

/// What an id names in the target.
pub(super) enum Known {
    Model,
    Folder(u32),
    Item(u32),
    /// A figure or connection on a view.
    Drawn,
}

pub(super) struct FolderSlot {
    /// Without its contents.
    pub folder: Folder,
    parent: Option<u32>,
    moves: u32,
    folders: Vec<Listed>,
    items: Vec<Listed>,
}

pub(super) struct ItemSlot {
    pub item: Item,
    folder: u32,
    moves: u32,
}

impl ItemSlot {
    pub fn id(&self) -> &str {
        self.item.id().unwrap_or_default()
    }
}

pub(super) struct Tree<'a> {
    /// Without its folders.
    pub model: Model,
    pub folders: Vec<FolderSlot>,
    tops: Vec<Listed>,
    pub items: Vec<ItemSlot>,
    pub known: HashMap<&'a str, Known>,
}

impl<'a> Tree<'a> {
    pub fn new(model: &'a Model) -> Self {
        let Model { common, version, purpose, folders, images, repaired: _ } = model;
        let bare = Model {
            common: common.clone(),
            version: version.clone(),
            purpose: purpose.clone(),
            folders: Vec::new(),
            images: images.clone(),
            repaired: Default::default(),
        };
        let known = HashMap::from([(common.id.as_str(), Known::Model)]);
        let mut tree = Tree { model: bare, folders: Vec::new(), tops: Vec::new(), items: Vec::new(), known };
        for f in folders {
            tree.copy(f, None);
        }
        for d in model.diagrams() {
            tree.add_drawn(&d.children);
        }
        tree
    }

    fn copy(&mut self, folder: &'a Folder, parent: Option<u32>) {
        let me = self.add_folder(&folder.common.id, Folder { common: folder.common.clone(), kind: folder.kind.clone(), ..Default::default() }, parent);
        for item in &folder.items {
            self.add_item(item.id(), item.clone(), me);
        }
        for f in &folder.folders {
            self.copy(f, Some(me));
        }
    }

    pub fn add_folder(&mut self, id: &'a str, folder: Folder, parent: Option<u32>) -> u32 {
        let me = self.folders.len() as u32;
        self.known.entry(id).or_insert(Known::Folder(me));
        self.folders.push(FolderSlot { folder, parent, moves: 0, folders: Vec::new(), items: Vec::new() });
        match parent {
            Some(p) => self.folders[p as usize].folders.push((me, 0)),
            None => self.tops.push((me, 0)),
        }
        me
    }

    pub fn add_item(&mut self, id: Option<&'a str>, item: Item, folder: u32) -> u32 {
        let me = self.items.len() as u32;
        if let Some(id) = id {
            self.known.entry(id).or_insert(Known::Item(me));
        }
        self.items.push(ItemSlot { item, folder, moves: 0 });
        self.folders[folder as usize].items.push((me, 0));
        me
    }

    /// Note the ids of figures and connections.
    pub fn add_drawn(&mut self, objects: &'a [DiagramObject]) {
        crate::edit::walk_objects(objects, &mut |o| {
            for id in std::iter::once(&o.common.id).chain(o.source_connections.iter().map(|c| &c.common.id)) {
                self.known.entry(id).or_insert(Known::Drawn);
            }
        });
    }

    /// The class of the object with `id` (`eClass().getName()`); of a figure nothing any concept or
    /// folder has.
    pub fn class(&self, id: &str) -> Option<&str> {
        Some(match self.known.get(id)? {
            Known::Model => "ArchimateModel",
            Known::Folder(_) => "Folder",
            Known::Item(i) => item_kind(&self.items[*i as usize].item),
            Known::Drawn => "",
        })
    }

    pub fn folder(&self, id: &str) -> Option<u32> {
        match self.known.get(id) {
            Some(Known::Folder(f)) => Some(*f),
            _ => None,
        }
    }

    pub fn item(&self, id: &str) -> Option<u32> {
        match self.known.get(id) {
            Some(Known::Item(i)) => Some(*i),
            _ => None,
        }
    }

    /// The type of a concept.
    pub fn concept(&self, id: &str) -> Option<&str> {
        match &self.items[self.item(id)? as usize].item {
            Item::Element(e) => Some(&e.kind),
            Item::Relationship(r) => Some(&r.kind),
            _ => None,
        }
    }

    pub fn relationship(&self, item: u32) -> Option<&Relationship> {
        match &self.items[item as usize].item {
            Item::Relationship(r) => Some(r),
            _ => None,
        }
    }

    /// The top-level folder of this type.
    pub fn top_folder(&self, kind: Option<&str>) -> Option<u32> {
        let mut tops = self.tops.iter().filter(|(f, moves)| self.folders[*f as usize].moves == *moves).map(|(f, _)| *f);
        tops.find(|f| self.folders[*f as usize].folder.kind.as_deref() == kind)
    }

    /// Does an item of this sort belong into the top-level folder that `folder` is in?
    pub fn takes(&self, folder: u32, item: &Item) -> bool {
        let mut top = folder;
        while let Some(parent) = self.folders[top as usize].parent {
            top = parent;
        }
        let kind = self.folders[top as usize].folder.kind.as_deref().unwrap_or_default();
        match item {
            Item::Element(_) => kind != catalog::FOLDER_RELATIONS && kind != catalog::FOLDER_DIAGRAMS,
            Item::Relationship(_) => kind == catalog::FOLDER_RELATIONS,
            Item::Diagram(_) | Item::Other(_) => kind == catalog::FOLDER_DIAGRAMS,
        }
    }

    /// Move an item to the end of another folder (no-op if it is there).
    pub fn move_item(&mut self, item: u32, folder: u32) {
        let slot = &mut self.items[item as usize];
        if slot.folder != folder {
            slot.folder = folder;
            slot.moves += 1;
            let listed = (item, slot.moves);
            self.folders[folder as usize].items.push(listed);
        }
    }

    /// Move a folder to the end of another folder's sub-folders (no-op if it is already there, or
    /// would come to be in itself).
    pub fn move_folder(&mut self, folder: u32, parent: u32) {
        if self.folders[folder as usize].parent == Some(parent) {
            return;
        }
        let mut up = Some(parent);
        while let Some(f) = up {
            if f == folder {
                return;
            }
            up = self.folders[f as usize].parent;
        }
        let slot = &mut self.folders[folder as usize];
        slot.parent = Some(parent);
        slot.moves += 1;
        let listed = (folder, slot.moves);
        self.folders[parent as usize].folders.push(listed);
    }

    pub fn into_model(self) -> Model {
        let Tree { mut model, folders, tops, items, .. } = self;
        let mut parts = Parts { folders: folders.into_iter().map(Some).collect(), items: items.into_iter().map(Some).collect() };
        model.folders = parts.folders(&tops);
        model
    }
}

/// The lists while they are put together again: each object is taken where it is now.
struct Parts {
    folders: Vec<Option<FolderSlot>>,
    items: Vec<Option<ItemSlot>>,
}

impl Parts {
    fn folders(&mut self, listed: &[Listed]) -> Vec<Folder> {
        let mut out = Vec::with_capacity(listed.len());
        for (at, moves) in listed {
            let Some(slot) = self.folders[*at as usize].take_if(|f| f.moves == *moves) else { continue };
            let mut folder = slot.folder;
            folder.items = slot.items.iter().filter_map(|(i, moves)| self.items[*i as usize].take_if(|i| i.moves == *moves)).map(|i| i.item).collect();
            folder.folders = self.folders(&slot.folders);
            out.push(folder);
        }
        out
    }
}
