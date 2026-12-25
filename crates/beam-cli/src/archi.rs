//! Archi's own command-line options, so that a pipeline written for Archi can call `beam` instead
//! (parity audit 2026-12-22; `knowledge/headless-cli.md`, "Import/export providers of the Archi CLI").
//!
//! As in Archi the steps run in a fixed order, however the options are written: load or create, import,
//! export, save. Unlike Archi, which carries on after an error and still exits with 0, the first error
//! ends the run with exit code 2, and an option Beam cannot carry out is refused before anything runs.

use std::io::Write;
use std::path::{Path, PathBuf};

use archimate_core::csv_import::import_csv;
use archimate_core::edit::{empty_model, IdGen};
use archimate_core::importer::{import_model, ImportOptions};
use archimate_core::oef::{export_oef, OefExportOptions};
use archimate_core::tables::{self, Scope};
use archimate_core::text;
use archimate_core::Model;

use crate::files::{self, Content, ModelFile};
use crate::{Answer, Csv, Delimiter, Done, Encoding, Trouble};

/// The beginnings of Archi's options.
const FAMILIES: [&str; 11] = [
    "--loadModel",
    "--createEmptyModel",
    "--saveModel",
    "--importModel",
    "--csv.",
    "--xmlexchange.",
    "--html.",
    "--jasper.",
    "--script.",
    "--modelrepository.",
    "--abortOnException",
];

/// Options with a value.
const WITH_VALUE: [&str; 11] = [
    "--loadModel",
    "--saveModel",
    "--importModel",
    "--csv.import",
    "--csv.export",
    "--csv.exportDelimiter",
    "--csv.exportEncoding",
    "--csv.exportFilenamePrefix",
    "--xmlexchange.import",
    "--xmlexchange.export",
    "--xmlexchange.exportLang",
];

const FLAGS: [&str; 7] = [
    "--createEmptyModel",
    "--importModel.update",
    "--importModel.updateAll",
    "--csv.exportExcelCompatible",
    "--csv.exportStripNewLines",
    "--xmlexchange.exportFolders",
    "--abortOnException",
];

/// Eclipse's own, without a meaning here; the second value says how many arguments follow.
const LAUNCHER: [(&str, usize); 6] = [("-application", 1), ("-data", 1), ("-consoleLog", 0), ("-nosplash", 0), ("-clean", 0), ("--launcher.suppressErrors", 0)];

/// Is this a call with Archi's options? Beam's own begin with a command.
pub fn is_archi(args: &[String]) -> bool {
    let known = |a: &String| FAMILIES.iter().any(|f| a.starts_with(f)) || LAUNCHER.iter().any(|(l, _)| a == l);
    args.first().is_some_and(|a| a.starts_with('-')) && args.iter().any(known)
}

#[derive(Default)]
struct Options(Vec<(String, String)>);

impl Options {
    fn parse(args: &[String]) -> Result<Options, String> {
        let mut out = Options::default();
        let mut args = args.iter();
        while let Some(arg) = args.next() {
            if let Some((_, skip)) = LAUNCHER.iter().find(|(l, _)| arg == l) {
                args.by_ref().take(*skip).for_each(drop);
                continue;
            }
            let (option, value) = arg.split_once('=').map_or((arg.as_str(), None), |(o, v)| (o, Some(v.to_string())));
            if WITH_VALUE.contains(&option) {
                let value = value.or_else(|| args.next().cloned()).ok_or_else(|| format!("{option} needs a value"))?;
                if out.get(option).is_some() {
                    return Err(format!("{option} is there twice"));
                }
                out.0.push((option.into(), value));
            } else if FLAGS.contains(&option) && value.is_none() {
                out.0.push((option.into(), String::new()));
            } else if FAMILIES.iter().any(|f| option.starts_with(f)) {
                return Err(format!("{option} is an option of Archi that beam does not support (docs/cli.md lists them)"));
            } else {
                return Err(format!("unexpected argument {arg}"));
            }
        }
        Ok(out)
    }

    fn get(&self, option: &str) -> Option<&str> {
        self.0.iter().find(|(o, _)| o == option).map(|(_, v)| v.as_str())
    }

    fn has(&self, option: &str) -> bool {
        self.get(option).is_some()
    }

    fn path(&self, option: &str) -> Option<PathBuf> {
        self.get(option).map(PathBuf::from)
    }

    fn csv(&self) -> Result<Csv, String> {
        Ok(Csv {
            delimiter: match self.get("--csv.exportDelimiter") {
                None | Some(",") => Delimiter::Comma,
                Some(";") => Delimiter::Semicolon,
                Some("\\t" | "\t") => Delimiter::Tab,
                Some(other) => return Err(format!("--csv.exportDelimiter: {other} is not \",\", \";\" or \"\\t\"")),
            },
            encoding: match self.get("--csv.exportEncoding") {
                None | Some("UTF-8") => Encoding::Utf8,
                Some("UTF-8 BOM") => Encoding::Utf8Bom,
                Some("ANSI") => Encoding::Windows1252,
                Some(other) => return Err(format!("--csv.exportEncoding: {other} is not \"UTF-8\", \"UTF-8 BOM\" or \"ANSI\"")),
            },
            prefix: self.get("--csv.exportFilenamePrefix").unwrap_or_default().to_string(),
            strip_newlines: self.has("--csv.exportStripNewLines"),
            excel: self.has("--csv.exportExcelCompatible"),
        })
    }
}

/// The model and, if it was loaded, its file.
type Current = Option<(Model, Option<(PathBuf, ModelFile)>)>;

fn current(model: &mut Current) -> Result<&mut Model, String> {
    model.as_mut().map(|(m, _)| m).ok_or_else(|| "no model: use --loadModel, --createEmptyModel or --xmlexchange.import".into())
}

fn about(path: &Path) -> impl Fn(&dyn std::fmt::Display) -> String + '_ {
    move |e| format!("{}: {e}", path.display())
}

pub fn run(args: &[String], out: &mut dyn Write) -> Done {
    let options = Options::parse(args)?;
    let csv = options.csv()?;
    let mut model: Current = None;
    let mut ids = IdGen::new(files::seed());

    if options.has("--createEmptyModel") {
        model = Some((empty_model(&mut ids, Some("New Archi Model")), None));
    }
    if let Some(path) = options.path("--loadModel") {
        let (file, loaded) = ModelFile::open(&path)?;
        model = Some((loaded, Some((path.clone(), file))));
        writeln!(out, "Loaded model: {}", path.display())?;
    }

    if let Some(path) = options.path("--xmlexchange.import") {
        let Content::OpenExchange(imported) = files::open(&path)? else {
            return Err(Trouble::Message(about(&path)(&"not an Open Exchange file")));
        };
        model = Some((imported, None));
        writeln!(out, "Imported: {}", path.display())?;
    }
    let mut told = Vec::new();
    if let Some(path) = options.path("--csv.import") {
        let Content::Csv(files) = files::open(&path)? else {
            return Err(Trouble::Message(about(&path)(&"not a CSV file")));
        };
        let target = current(&mut model)?;
        let (result, status) = import_csv(target, &files, &mut ids).map_err(|e| about(&path)(&e))?;
        *target = result;
        told.extend(status);
        writeln!(out, "Imported: {}", path.display())?;
    }
    if let Some(path) = options.path("--importModel") {
        let Content::Model(imported) = files::open(&path)? else {
            return Err(Trouble::Message(about(&path)(&"not a .archimate file")));
        };
        let target = current(&mut model)?;
        let import = ImportOptions { update: options.has("--importModel.update"), update_all: options.has("--importModel.updateAll") };
        let (result, status) = import_model(target, &imported, import).map_err(|e| about(&path)(&e))?;
        *target = result;
        told.extend(status);
        writeln!(out, "Imported: {}", path.display())?;
    }
    for status in &told {
        writeln!(out, "{}", text::line(&status.message()))?;
    }

    // Archi replaces what is there.
    if let Some(folder) = options.path("--csv.export") {
        let tables = tables::build(current(&mut model)?, &Scope::default(), &tables::archi_specs())?;
        csv.write(&tables, &folder, true)?;
        writeln!(out, "Exported: {}", folder.display())?;
    }
    if let Some(path) = options.path("--xmlexchange.export") {
        let export =
            OefExportOptions { folders: options.has("--xmlexchange.exportFolders"), lang: options.get("--xmlexchange.exportLang").map(str::to_string) };
        files::write_output(&path, export_oef(current(&mut model)?, &export).as_bytes(), true)?;
        writeln!(out, "Exported: {}", path.display())?;
    }
    if let Some(path) = options.path("--saveModel") {
        current(&mut model)?;
        let (model, from) = model.expect("just checked");
        match from {
            Some((loaded, mut file)) if files::same_file(&loaded, &path) => file.save(&model)?,
            _ => files::write_output(&path, &files::to_file_bytes(&model)?, true)?,
        }
        writeln!(out, "Saved: {}", path.display())?;
    }
    Ok(Answer::Yes)
}
