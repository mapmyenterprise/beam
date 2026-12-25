//! Archi's archive format (`ArchiveManager`, knowledge/archi-internals/file-format.md §4): a
//! model with images is a ZIP holding `model.xml` and one `images/<name>` entry per image; a
//! model without images is the plain XML file. Loading accepts both.

use std::io::{Cursor, Read, Write};

use crate::ids::Keep;
use crate::io::read_keeping;
use crate::model::Model;
use crate::{to_archimate_xml, Error};

const ZIP_MAGIC: &[u8] = b"PK\x03\x04";

/// What the files of an archive may take together when unpacked. A small ZIP can hold much more than
/// the memory a browser has.
const MAX_UNPACKED: u64 = 1 << 30;

/// Is `bytes` an archive-format file?
pub fn is_archive(bytes: &[u8]) -> bool {
    bytes.starts_with(ZIP_MAGIC)
}

/// Load a `.archimate` file: plain XML, or a ZIP with `model.xml` and `images/*`.
pub fn load(bytes: &[u8]) -> Result<Model, Error> {
    load_within(bytes, MAX_UNPACKED, Keep::Last)
}

/// [`load`] for a model whose files take at most `max` bytes unpacked; a larger one is [`Error::TooLarge`],
/// found out before it is read.
pub fn load_at_most(bytes: &[u8], max: u64) -> Result<Model, Error> {
    if !is_archive(bytes) && bytes.len() as u64 > max {
        return Err(Error::TooLarge);
    }
    load_within(bytes, max.min(MAX_UNPACKED), Keep::Last)
}

/// What the model's files take unpacked: its XML and every loaded image.
pub fn unpacked_size(model: &Model) -> usize {
    to_archimate_xml(model).len() + model.images.values().map(Vec::len).sum::<usize>()
}

/// Load a state Beam kept together with the changes made after it (a working copy, a model on the
/// server). It can be older than story 159: an id that is there twice stays with the object those
/// changes meant.
pub fn load_kept(bytes: &[u8]) -> Result<Model, Error> {
    load_within(bytes, MAX_UNPACKED, Keep::First)
}

fn load_within(bytes: &[u8], max_unpacked: u64, keep: Keep) -> Result<Model, Error> {
    if !is_archive(bytes) {
        let text = std::str::from_utf8(bytes).map_err(|e| Error::Format(format!("not UTF-8: {e}")))?;
        return read_keeping(text, keep);
    }
    let mut zip = zip::ZipArchive::new(Cursor::new(bytes)).map_err(|e| Error::Format(format!("bad archive: {e}")))?;
    let mut xml = None;
    let mut images = std::collections::BTreeMap::new();
    let mut left = max_unpacked;
    for i in 0..zip.len() {
        let entry = zip.by_index(i).map_err(|e| Error::Format(format!("bad archive entry: {e}")))?;
        let name = entry.name().to_string();
        let mut data = Vec::new();
        // The size an entry states can be wrong: count what comes out.
        entry.take(left + 1).read_to_end(&mut data).map_err(|e| Error::Format(format!("{name}: {e}")))?;
        left = left.checked_sub(data.len() as u64).ok_or(Error::TooLarge)?;
        if name == "model.xml" {
            xml = Some(String::from_utf8(data).map_err(|e| Error::Format(format!("model.xml: {e}")))?);
        } else if name.starts_with("images/") {
            images.insert(name, data);
        }
    }
    let mut model = read_keeping(&xml.ok_or_else(|| Error::Format("archive has no model.xml".into()))?, keep)?;
    model.images = images;
    Ok(model)
}

/// Image paths the model refers to (`imagePath` on profiles, image objects, iconic figures), in
/// document order, each once.
pub fn referenced_images(xml: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for part in xml.split("imagePath=\"").skip(1) {
        if let Some(end) = part.find('"') {
            let path = part[..end].to_string();
            if !out.contains(&path) {
                out.push(path);
            }
        }
    }
    out
}

/// The model with every loaded image, also those nothing refers to (an undo can bring a reference
/// back): what a working copy keeps in the browser (backlog 52). `load` reads it.
pub fn save_with_all_images(model: &Model) -> Vec<u8> {
    let xml = to_archimate_xml(model);
    if model.images.is_empty() {
        return xml.into_bytes();
    }
    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let opts = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    zip.start_file("model.xml", opts).expect("zip in memory");
    zip.write_all(xml.as_bytes()).expect("zip in memory");
    for (path, bytes) in &model.images {
        zip.start_file(path.as_str(), opts).expect("zip in memory");
        zip.write_all(bytes).expect("zip in memory");
    }
    zip.finish().expect("zip in memory").into_inner()
}

/// Save as Archi does: a ZIP if any referenced image is loaded, else the plain XML.
pub fn save(model: &Model) -> Vec<u8> {
    let xml = to_archimate_xml(model);
    let images: Vec<(String, &Vec<u8>)> = referenced_images(&xml).into_iter().filter_map(|p| model.images.get(&p).map(|b| (p, b))).collect();
    if images.is_empty() {
        return xml.into_bytes();
    }
    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let opts = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    zip.start_file("model.xml", opts).expect("zip in memory");
    zip.write_all(xml.as_bytes()).expect("zip in memory");
    for (path, bytes) in images {
        zip.start_file(path, opts).expect("zip in memory");
        zip.write_all(bytes).expect("zip in memory");
    }
    zip.finish().expect("zip in memory").into_inner()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_archive_that_unpacks_to_too_much_is_refused() {
        let mut model = crate::from_archimate_xml(r#"<archimate:model xmlns:archimate="http://www.archimatetool.com/archimate" name="m" id="m"/>"#).unwrap();
        // Nothing but zeros: much smaller packed than unpacked.
        model.images.insert("images/a.png".into(), vec![0; 100_000]);
        let bytes = save_with_all_images(&model);
        assert!(bytes.len() < 2_000);
        assert_eq!(load_within(&bytes, 200_000, Keep::Last).unwrap().images["images/a.png"].len(), 100_000);
        assert!(matches!(load_at_most(&bytes, 90_000), Err(Error::TooLarge)));
        assert!(matches!(load_at_most(b"<plain/>", 7), Err(Error::TooLarge)));
        assert_eq!(unpacked_size(&model), 100_000 + to_archimate_xml(&model).len());
    }
}
