//! Models in files: read what Beam knows, write so that nothing is ever half written.
//!
//! - **Reading** has a size limit; the core limits what an archive unpacks to and how deep XML nests.
//! - **Writing** goes to a temporary file in the same folder, which then takes the place of the old
//!   one in one step ([`replace`]). Whoever reads the file sees the old one or the new one.
//! - **A [`ModelFile`]** remembers the bytes it was read from. It refuses to save when the file holds
//!   others by now, keeps the previous state as `<name>.bak` like Archi, and reads its own output back
//!   before it replaces anything.

use std::fs::{self, File, OpenOptions};
use std::io::{ErrorKind, Read, Write};
use std::path::{Path, PathBuf};

use archimate_core::csv_import::CsvFiles;
use archimate_core::edit::IdGen;
use archimate_core::text;
use archimate_core::{archive, oef, to_archimate_xml, Model};

/// Larger files are refused: the parsed model takes several times as much memory.
const MAX_FILE: u64 = 512 << 20;

/// What went wrong, for the user: one line, with the path.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileError(pub String);

impl std::fmt::Display for FileError {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

type Res<T> = Result<T, FileError>;

fn fail<T>(path: &Path, what: impl std::fmt::Display) -> Res<T> {
    Err(FileError(format!("{}: {what}", path.display())))
}

trait At<T> {
    fn at(self, path: &Path) -> Res<T>;
}

impl<T, E: std::fmt::Display> At<T> for Result<T, E> {
    fn at(self, path: &Path) -> Res<T> {
        self.or_else(|e| fail(path, e))
    }
}

/// Random bits for ids and temporary names.
pub fn seed() -> u64 {
    let mut b = [0; 8];
    getrandom::fill(&mut b).expect("the operating system's random generator");
    u64::from_le_bytes(b)
}

pub fn read(path: &Path) -> Res<Vec<u8>> {
    if path.is_dir() {
        return fail(path, "is a folder");
    }
    read_all(&mut File::open(path).at(path)?, path)
}

fn read_all(file: &mut File, path: &Path) -> Res<Vec<u8>> {
    let mut bytes = Vec::new();
    // Not the size the file system states: this can be a pipe, or a file that grows.
    file.take(MAX_FILE + 1).read_to_end(&mut bytes).at(path)?;
    if bytes.len() as u64 > MAX_FILE {
        return fail(path, format!("larger than {} MB", MAX_FILE >> 20));
    }
    Ok(bytes)
}

/// Say on standard error which objects of a damaged file got a new id (story 159).
fn tell_repairs(shown: &Path, model: &Model) {
    const SHOWN: usize = 20;
    let repaired = &model.repaired.0;
    if repaired.is_empty() {
        return;
    }
    let what = "had no id, or that of another object, and got a new one (the file itself changes only when it is saved)";
    eprintln!("beam: {}: {} {what}", text::line(&shown.display().to_string()), text::count(repaired.len(), "object"));
    for r in repaired.iter().take(SHOWN) {
        let view = r.view.as_deref().map(|v| format!(" in view {}", text::name(Some(v)))).unwrap_or_default();
        let was = r.was.as_deref().map_or("no id".into(), text::line);
        eprintln!("  {} {}{view}: {was} -> {}", text::line(&r.kind), text::name(Some(&r.name)), r.id);
    }
    if repaired.len() > SHOWN {
        eprintln!("  and {} more", repaired.len() - SHOWN);
    }
}

fn load(bytes: &[u8], shown: &Path) -> Res<Model> {
    let model = archive::load(bytes).at(shown)?;
    tell_repairs(shown, &model);
    Ok(model)
}

/// The formats Beam reads and writes as files.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    /// Archi's `.archimate`, plain or an archive with images.
    Archimate,
    /// The Open Group's exchange format (`.xml`).
    OpenExchange,
}

impl Format {
    /// The format of a file to write, by its name.
    pub fn for_output(path: &Path) -> Option<Format> {
        match path.extension()?.to_str()?.to_ascii_lowercase().as_str() {
            "archimate" => Some(Format::Archimate),
            "xml" => Some(Format::OpenExchange),
            _ => None,
        }
    }
}

/// What a file holds.
pub enum Content {
    Model(Model),
    OpenExchange(Model),
    Csv(CsvFiles),
}

/// Read a model in any format Beam knows, told by its content. CSV: the folder with `elements.csv`,
/// or one of the files (`my-elements.csv`), which brings the others with the same prefix.
pub fn open(path: &Path) -> Res<Content> {
    let is_csv = path.extension().is_some_and(|e| e.eq_ignore_ascii_case("csv"));
    if is_csv || path.is_dir() {
        return read_csv(path).map(Content::Csv);
    }
    let bytes = read(path)?;
    let head = String::from_utf8_lossy(&bytes[..bytes.len().min(4096)]);
    if !archive::is_archive(&bytes) && !head.contains("<archimate:model") && head.contains("www.opengroup.org/xsd/archimate/") {
        let text = String::from_utf8(bytes).at(path)?;
        let model = oef::import_oef(&text, &mut IdGen::new(seed())).at(path)?;
        tell_repairs(path, &model);
        return Ok(Content::OpenExchange(model));
    }
    Ok(Content::Model(load(&bytes, path)?))
}

/// Read a model in any format; CSV files give a new one, named after the file or folder.
pub fn open_model(path: &Path) -> Res<Model> {
    match open(path)? {
        Content::Model(m) | Content::OpenExchange(m) => Ok(m),
        Content::Csv(files) => {
            let mut ids = IdGen::new(seed());
            let name = path.file_stem().map(|n| n.to_string_lossy().into_owned());
            let empty = archimate_core::edit::empty_model(&mut ids, name.as_deref());
            Ok(archimate_core::csv_import::import_csv(&empty, &files, &mut ids).at(path)?.0)
        }
    }
}

fn read_csv(path: &Path) -> Res<CsvFiles> {
    const TABLES: [&str; 3] = ["elements", "relations", "properties"];
    let (folder, prefix) = if path.is_dir() {
        (path, String::new())
    } else {
        let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or_default();
        let Some(prefix) = TABLES.iter().find_map(|t| stem.strip_suffix(t)) else {
            return fail(path, "the name of a CSV file must end with elements.csv, relations.csv or properties.csv");
        };
        (path.parent().unwrap_or(Path::new("")), prefix.to_string())
    };
    let table = |name: &str| {
        let file = folder.join(format!("{prefix}{name}.csv"));
        if !file.exists() {
            return Ok(None);
        }
        String::from_utf8(read(&file)?).or_else(|_| fail(&file, "not UTF-8 (export it with the encoding UTF-8)")).map(Some)
    };
    let files = CsvFiles { elements: table("elements")?, relations: table("relations")?, properties: table("properties")? };
    if files.elements.is_none() && files.relations.is_none() && files.properties.is_none() {
        return fail(path, "no elements.csv, relations.csv or properties.csv here");
    }
    Ok(files)
}

/// The bytes of a `.archimate` file. Refuses a model that would not read back as it is, so a mistake
/// here can never replace a good file with a broken one.
pub fn to_file_bytes(model: &Model) -> Result<Vec<u8>, String> {
    let bytes = archive::save(model);
    let back = archive::load(&bytes).map_err(|e| format!("the model could not be opened again after saving it: {e}"))?;
    if to_archimate_xml(&back) != to_archimate_xml(model) {
        return Err("the model would be another one after saving and opening it".into());
    }
    Ok(bytes)
}

/// Write a file so that there is the old one or the whole new one at `path`, at every moment.
/// It gets the permissions of `like`, if that is there. `check` runs last, just before the new file
/// takes its place.
fn replace(path: &Path, like: &Path, bytes: &[u8], check: impl FnOnce() -> Res<()>) -> Res<()> {
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let temporary = path.with_file_name(format!(".{name}.{:016x}.tmp", seed()));
    let write = || {
        // `create_new`: never through a link or into a file someone put there.
        let mut file = OpenOptions::new().write(true).create_new(true).open(&temporary).at(path)?;
        // Before the content is in it: a private model is never open to others.
        if let Ok(old) = fs::metadata(like) {
            file.set_permissions(old.permissions()).at(path)?;
        }
        file.write_all(bytes).at(path)?;
        file.sync_all().at(path)?;
        drop(file);
        check()?;
        fs::rename(&temporary, path).at(path)
    };
    let written = write();
    if written.is_err() {
        let _ = fs::remove_file(&temporary);
    }
    written
}

/// Write an output file whole or not at all. An existing one is replaced only with `force`.
pub fn write_output(path: &Path, bytes: &[u8], force: bool) -> Res<()> {
    let may_write = || match fs::metadata(path) {
        Ok(m) if m.is_dir() => fail(path, "is a folder"),
        Ok(m) if m.is_file() && !force => fail(path, "exists already (--force replaces it)"),
        _ => Ok(()),
    };
    may_write()?;
    // A device or pipe such as /dev/stdout cannot be replaced, only written to.
    if fs::metadata(path).is_ok_and(|m| !m.is_file()) {
        return fs::write(path, bytes).at(path);
    }
    // The file behind a link is replaced, not the link.
    let target = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    replace(&target, &target, bytes, may_write)
}

/// A `.archimate` file that can be saved again.
pub struct ModelFile {
    /// As the user wrote it, for messages.
    shown: PathBuf,
    /// The file itself, behind links: that one is replaced, not the link.
    path: PathBuf,
    /// The bytes the file had when it was read or saved last.
    bytes: Vec<u8>,
}

impl ModelFile {
    pub fn open(shown: &Path) -> Res<(ModelFile, Model)> {
        let path = fs::canonicalize(shown).at(shown)?;
        if !path.is_file() {
            return fail(shown, "is not a file");
        }
        let bytes = read(&path)?;
        let model = load(&bytes, shown)?;
        Ok((ModelFile { shown: shown.to_path_buf(), path, bytes }, model))
    }

    /// Does the file hold something else than it did?
    pub fn is_stale(&self) -> bool {
        !File::open(&self.path).is_ok_and(|file| same(file, &self.bytes))
    }

    /// The name without the folder. From now on the messages have no more than that, either.
    pub fn hide_folder(&mut self) -> String {
        self.shown = PathBuf::from(self.path.file_name().unwrap_or_default());
        self.shown.display().to_string()
    }

    /// The file as it was when it was read or saved last.
    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }

    /// Read the file again if it changed: the new model, or `None`. After an error it is as before.
    pub fn reload(&mut self) -> Res<Option<Model>> {
        if !self.is_stale() {
            return Ok(None);
        }
        let bytes = read_all(&mut File::open(&self.path).at(&self.shown)?, &self.shown)?;
        let model = load(&bytes, &self.shown)?;
        self.bytes = bytes;
        Ok(Some(model))
    }

    /// Put `bytes` in the place of the file, without a backup: for one that somebody else keeps, such as
    /// Git. Nothing is written if the file changed on disk since it was read.
    pub fn replace(&mut self, bytes: Vec<u8>) -> Res<()> {
        let unchanged = || if self.is_stale() { fail(&self.shown, "changed on disk since it was read; nothing was written") } else { Ok(()) };
        replace(&self.path, &self.path, &bytes, unchanged)?;
        self.bytes = bytes;
        Ok(())
    }

    /// Save, with the previous state as `<name>.bak`. Nothing is written if the file changed on disk
    /// since it was read.
    pub fn save(&mut self, model: &Model) -> Res<()> {
        let bytes = to_file_bytes(model).at(&self.shown)?;
        let unchanged = || if self.is_stale() { fail(&self.shown, "changed on disk since it was read; nothing was saved") } else { Ok(()) };
        unchanged()?;
        if bytes == self.bytes {
            return Ok(());
        }
        let mut backup = self.path.clone().into_os_string();
        backup.push(".bak");
        replace(Path::new(&backup), &self.path, &self.bytes, || Ok(()))?;
        replace(&self.path, &self.path, &bytes, unchanged)?;
        self.bytes = bytes;
        Ok(())
    }
}

/// Are these two ways to write the same existing file?
pub fn same_file(a: &Path, b: &Path) -> bool {
    matches!((fs::canonicalize(a), fs::canonicalize(b)), (Ok(a), Ok(b)) if a == b)
}

/// Does `file` hold exactly `bytes`?
fn same(mut file: File, bytes: &[u8]) -> bool {
    if file.metadata().is_ok_and(|m| m.len() != bytes.len() as u64) {
        return false;
    }
    let mut left = bytes;
    let mut buffer = vec![0; 64 * 1024];
    loop {
        match file.read(&mut buffer) {
            Ok(0) => return left.is_empty(),
            Ok(n) if left.starts_with(&buffer[..n]) => left = &left[n..],
            Err(e) if e.kind() == ErrorKind::Interrupted => {}
            _ => return false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A folder of its own for one test, removed at the end.
    struct Folder(PathBuf);

    impl Folder {
        fn new() -> Folder {
            let dir = std::env::temp_dir().join(format!("beam-cli-{:016x}", seed()));
            fs::create_dir_all(&dir).unwrap();
            Folder(dir)
        }

        fn with(&self, name: &str, content: &[u8]) -> PathBuf {
            let path = self.0.join(name);
            fs::write(&path, content).unwrap();
            path
        }

        fn names(&self) -> Vec<String> {
            let mut names: Vec<String> = fs::read_dir(&self.0).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
            names.sort();
            names
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn fixtures() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures")
    }

    fn fixture(name: &str) -> Vec<u8> {
        fs::read(fixtures().join(name)).unwrap()
    }

    #[test]
    fn a_changed_model_is_saved_with_a_backup_and_nothing_else_left_behind() {
        let dir = Folder::new();
        let before = fixture("basic.archimate");
        let path = dir.with("m.archimate", &before);
        let (mut file, mut model) = ModelFile::open(&path).unwrap();
        model.common.name = Some("Renamed".into());
        file.save(&model).unwrap();
        assert_eq!(dir.names(), ["m.archimate", "m.archimate.bak"]);
        assert_eq!(fs::read(dir.0.join("m.archimate.bak")).unwrap(), before);
        assert_eq!(ModelFile::open(&path).unwrap().1, model);
        assert!(!file.is_stale());
    }

    #[test]
    fn a_file_that_changed_meanwhile_is_not_overwritten() {
        let dir = Folder::new();
        let ours = fixture("basic.archimate");
        let path = dir.with("m.archimate", &ours);
        let (mut file, mut model) = ModelFile::open(&path).unwrap();
        model.common.name = Some("Renamed".into());

        let theirs = fixture("labels.archimate");
        fs::write(&path, &theirs).unwrap();
        assert!(file.save(&model).unwrap_err().0.contains("changed on disk"));
        assert_eq!(fs::read(&path).unwrap(), theirs);
        assert_eq!(dir.names(), ["m.archimate"]);

        // Also when only one byte is another one.
        let mut one = ours.clone();
        let last = one.len() - 3;
        one[last] ^= 1;
        fs::write(&path, &one).unwrap();
        assert!(file.is_stale());

        // A deleted file is not brought back.
        fs::remove_file(&path).unwrap();
        assert!(file.save(&model).is_err());
        assert!(dir.names().is_empty());
    }

    #[test]
    fn a_write_that_is_refused_at_the_end_leaves_the_old_file() {
        let dir = Folder::new();
        let path = dir.with("a", b"old");
        assert!(replace(&path, &path, b"new", || fail(&path, "no")).is_err());
        assert_eq!(fs::read(&path).unwrap(), b"old");
        assert_eq!(dir.names(), ["a"]);
    }

    #[test]
    fn an_output_is_replaced_only_when_forced() {
        let dir = Folder::new();
        let path = dir.with("a.xml", b"old");
        assert!(write_output(&path, b"new", false).unwrap_err().0.contains("--force"));
        write_output(&path, b"new", true).unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"new");
        assert!(write_output(&dir.0, b"new", true).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn a_link_stays_a_link_and_permissions_stay() {
        use std::os::unix::fs::{symlink, PermissionsExt};
        let dir = Folder::new();
        let path = dir.with("real.archimate", &fixture("basic.archimate"));
        fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).unwrap();
        let link = dir.0.join("link.archimate");
        symlink(&path, &link).unwrap();
        let (mut file, mut model) = ModelFile::open(&link).unwrap();
        model.common.name = Some("Renamed".into());
        file.save(&model).unwrap();
        assert!(fs::symlink_metadata(&link).unwrap().is_symlink());
        for name in ["real.archimate", "real.archimate.bak"] {
            assert_eq!(fs::metadata(dir.0.join(name)).unwrap().permissions().mode() & 0o777, 0o600, "{name}");
        }
        assert_eq!(ModelFile::open(&path).unwrap().1, model);
    }

    /// Every file Archi wrote for the tests opens and is the same model after saving.
    #[test]
    fn every_fixture_can_be_saved_without_a_loss() {
        let mut paths = vec![fixtures()];
        let mut seen = 0;
        while let Some(path) = paths.pop() {
            if path.is_dir() {
                paths.extend(fs::read_dir(&path).unwrap().map(|e| e.unwrap().path()));
            } else if path.extension().is_some_and(|e| e == "archimate") {
                let model = archive::load(&fs::read(&path).unwrap()).unwrap();
                to_file_bytes(&model).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
                seen += 1;
            }
        }
        assert!(seen > 30, "{seen}");
    }
}
