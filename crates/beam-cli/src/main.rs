//! `beam`: Beam's core on the command line (stories 66 and 67). The guides for users are `docs/cli.md`
//! and `docs/mcp.md`.
//!
//! - `beam validate | export | convert | query | diff | merge | merge3` for people and pipelines
//!   ([`commands`]), and Archi's own option names where Beam can do the same ([`archi`]).
//! - `beam mcp <file>` serves one model file to language models ([`mcp`]).
//!
//! Exit codes, as `diff` and `grep` have them: 0 all is well, 1 the answer is "no" (errors in the
//! model, differences, conflicts, rows where there should be none), 2 it could not be done. Results go
//! to standard output, everything else to standard error.

mod archi;
mod commands;
mod files;
mod mcp;
mod merge3;

use std::io::{ErrorKind, Write};
use std::path::PathBuf;
use std::process::ExitCode;

use clap::{Args, Parser, Subcommand, ValueEnum};

/// What a command came to; see the exit codes above.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Answer {
    Yes,
    No,
}

/// Why a command did not work.
#[derive(Debug)]
pub enum Trouble {
    /// To tell the user.
    Message(String),
    /// Writing the result failed.
    Output(std::io::Error),
}

impl From<files::FileError> for Trouble {
    fn from(e: files::FileError) -> Self {
        Trouble::Message(e.0)
    }
}

impl From<String> for Trouble {
    fn from(e: String) -> Self {
        Trouble::Message(e)
    }
}

impl From<std::io::Error> for Trouble {
    fn from(e: std::io::Error) -> Self {
        Trouble::Output(e)
    }
}

pub type Done = Result<Answer, Trouble>;

/// Check, convert, query, compare and merge ArchiMate models.
///
/// Reads Archi's .archimate files, Open Exchange files (.xml) and Archi's CSV files (a folder, or one
/// of the files). Exit codes: 0 all is well, 1 errors in the model, differences or conflicts, 2 the
/// command could not be carried out.
#[derive(Parser)]
#[command(name = "beam", version, after_help = "Archi's options (--loadModel, --csv.export, --xmlexchange.export, …) work too: see docs/cli.md.")]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    Validate(Validate),
    Export(Export),
    Convert(Convert),
    Query(Query),
    Diff(Diff),
    Merge(Merge),
    Merge3(Merge3),
    Mcp(mcp::Mcp),
}

/// Check a model as Archi's Validator does.
#[derive(Args)]
pub struct Validate {
    pub file: PathBuf,
    /// Exit with 1 from this severity on.
    #[arg(long, value_enum, default_value_t = FailOn::Error)]
    pub fail_on: FailOn,
    /// The issues as JSON.
    #[arg(long)]
    pub json: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum FailOn {
    Error,
    Warning,
    Advice,
    Never,
}

/// Export tables (CSV, Excel) or an Open Exchange file.
#[derive(Args)]
pub struct Export {
    pub file: PathBuf,
    #[arg(long, value_enum)]
    pub format: ExportFormat,
    /// CSV: the folder for the files, made if it is not there. Else the file.
    #[arg(long, short)]
    pub output: PathBuf,
    /// Replace files that exist.
    #[arg(long)]
    pub force: bool,
    /// Tables, separated by commas: elements, relations, properties, views, view_objects,
    /// view_connections, folders. Without it Archi's three with Archi's columns.
    #[arg(long, value_delimiter = ',')]
    pub tables: Vec<String>,
    #[command(flatten)]
    pub csv: Csv,
    #[command(flatten)]
    pub exchange: Exchange,
}

#[derive(Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum ExportFormat {
    Csv,
    Xlsx,
    OpenExchange,
}

#[derive(Args, Default)]
pub struct Csv {
    /// CSV: comma, semicolon or tab.
    #[arg(long, value_enum, default_value_t)]
    pub delimiter: Delimiter,
    /// CSV: UTF-8, UTF-8 with a byte order mark, or Windows-1252.
    #[arg(long, value_enum, default_value_t)]
    pub encoding: Encoding,
    /// CSV: the beginning of the file names, as in my-elements.csv.
    #[arg(long, default_value = "")]
    pub prefix: String,
    /// CSV: a space instead of each line break in a text.
    #[arg(long)]
    pub strip_newlines: bool,
    /// CSV: quoted so that Excel keeps leading zeros and runs no text as a formula.
    #[arg(long)]
    pub excel: bool,
}

#[derive(Clone, Copy, Default, PartialEq, Eq, ValueEnum)]
pub enum Delimiter {
    #[default]
    Comma,
    Semicolon,
    Tab,
}

#[derive(Clone, Copy, Default, PartialEq, Eq, ValueEnum)]
pub enum Encoding {
    #[default]
    Utf8,
    Utf8Bom,
    Windows1252,
}

#[derive(Args, Default)]
pub struct Exchange {
    /// Open Exchange: leave out the folders.
    #[arg(long)]
    pub no_folders: bool,
    /// Open Exchange: the language of the texts, as in en.
    #[arg(long)]
    pub lang: Option<String>,
}

/// Make a .archimate or an Open Exchange file (.xml) from any file Beam reads.
#[derive(Args)]
pub struct Convert {
    pub input: PathBuf,
    /// The new file; its ending (.archimate or .xml) says the format.
    pub output: PathBuf,
    /// Replace a file that exists.
    #[arg(long)]
    pub force: bool,
    #[command(flatten)]
    pub exchange: Exchange,
}

/// Run a graph query (docs/query-language.md).
#[derive(Args)]
pub struct Query {
    pub file: PathBuf,
    /// The query, or - to read it from standard input.
    #[arg(required_unless_present = "query_file")]
    pub query: Option<String>,
    /// Read the query from this file.
    #[arg(long, conflicts_with = "query")]
    pub query_file: Option<PathBuf>,
    #[arg(long, value_enum, default_value_t = QueryOutput::Table)]
    pub format: QueryOutput,
    /// The same as --format json: rows with ids, names and types.
    #[arg(long, conflicts_with = "format")]
    pub json: bool,
    /// Exit with 1 if there are rows: for queries that look for mistakes.
    #[arg(long)]
    pub expect_none: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum QueryOutput {
    Table,
    Csv,
    Json,
}

/// Compare two models. Exits with 1 if they differ.
#[derive(Args)]
pub struct Diff {
    pub before: PathBuf,
    pub after: PathBuf,
    /// Only what the models say: no positions, colours or orders.
    #[arg(long)]
    pub ignore_layout: bool,
    /// The whole comparison as JSON.
    #[arg(long)]
    pub json: bool,
}

/// Merge another model, an Open Exchange file or CSV files into a model.
///
/// Without --output or --in-place it only tells what would change. With conflicts nothing is written
/// and the exit code is 1, unless --allow-conflicts.
#[derive(Args)]
pub struct Merge {
    /// The model that takes the changes.
    pub file: PathBuf,
    /// What comes in.
    pub source: PathBuf,
    /// Write the result to this .archimate file.
    #[arg(long, short, conflicts_with = "in_place")]
    pub output: Option<PathBuf>,
    /// Replace an output file that exists.
    #[arg(long)]
    pub force: bool,
    /// Write the result back into FILE; the state before is kept as FILE.bak.
    #[arg(long)]
    pub in_place: bool,
    /// Overwrite objects that are in both. CSV files always do.
    #[arg(long)]
    pub update: bool,
    /// As --update, and also the model itself and its top-level folders.
    #[arg(long)]
    pub update_all: bool,
    /// Also match elements by type and name, views and folders by name.
    #[arg(long)]
    pub by_name: bool,
    /// Also match by the value of this property.
    #[arg(long, value_name = "PROPERTY")]
    pub key: Option<String>,
    /// Write also if something does not fit; it is left out or decided as the report says.
    #[arg(long)]
    pub allow_conflicts: bool,
    /// Exactly what Archi's importer does, with its errors, instead of finding conflicts.
    #[arg(long, conflicts_with_all = ["by_name", "key"])]
    pub as_archi: bool,
    /// The whole plan as JSON.
    #[arg(long)]
    pub json: bool,
}

/// Merge two versions of a .archimate file that come from the same one: also as Git's merge driver.
///
/// Without --output it only tells what does not fit. The output is written with conflicts, too: a
/// model that opens, with what the list says was taken. The exit code is 1 as long as a conflict is not
/// decided. See docs/cli.md for the setup in Git.
#[derive(Args)]
pub struct Merge3 {
    /// The version both come from (Git: %O). An empty file: they were added on their own.
    pub base: PathBuf,
    /// Our version (Git: %A).
    pub ours: PathBuf,
    /// The other version (Git: %B).
    pub theirs: PathBuf,
    /// Write the merged model to this file.
    #[arg(long, short)]
    pub output: Option<PathBuf>,
    /// Replace an output file that exists, also one of the three.
    #[arg(long)]
    pub force: bool,
    /// Take our side for all conflicts.
    #[arg(long = "ours", conflicts_with = "all_theirs")]
    pub all_ours: bool,
    /// Take their side for all conflicts.
    #[arg(long = "theirs")]
    pub all_theirs: bool,
    /// Decide a conflict (its id in the list), all of one object (the object's id) or of one kind, as in
    /// updateUpdate=theirs: with ours, theirs, or for duplicates also both. Can be given several times.
    #[arg(long, value_name = "WHAT=SIDE")]
    pub choose: Vec<String>,
    /// The name of the file for messages (Git: %P).
    #[arg(long)]
    pub name: Option<String>,
    /// The conflicts as JSON.
    #[arg(long)]
    pub json: bool,
}

fn run(args: Vec<String>, out: &mut dyn Write) -> Done {
    if archi::is_archi(&args) {
        return archi::run(&args, out);
    }
    let cli = match Cli::try_parse_from(std::iter::once("beam".to_string()).chain(args)) {
        Ok(cli) => cli,
        Err(e) if e.use_stderr() => return Err(Trouble::Message(e.to_string().trim_start_matches("error: ").trim_end().to_string())),
        Err(help) => {
            write!(out, "{help}")?;
            return Ok(Answer::Yes);
        }
    };
    match cli.command {
        Command::Validate(a) => commands::validate(a, out),
        Command::Export(a) => commands::export(a),
        Command::Convert(a) => commands::convert(a),
        Command::Query(a) => commands::query(a, out),
        Command::Diff(a) => commands::diff(a, out),
        Command::Merge(a) => commands::merge(a, out),
        Command::Merge3(a) => merge3::merge3(a, out),
        Command::Mcp(a) => mcp::run(a),
    }
}

fn main() -> ExitCode {
    let args = match std::env::args_os().skip(1).map(|a| a.into_string()).collect::<Result<Vec<_>, _>>() {
        Ok(args) => args,
        Err(a) => {
            eprintln!("beam: not a readable argument: {}", a.to_string_lossy());
            return ExitCode::from(2);
        }
    };
    // Model code walks trees with one call per level (at most 256, `xml.rs`); the main thread of
    // Windows has 1 MB, too little for that in a debug build.
    let work = move || {
        // Not locked: `beam mcp` writes from a thread of its own.
        let mut out = std::io::BufWriter::new(std::io::stdout());
        let done = run(args, &mut out);
        match out.flush() {
            Err(e) if done.is_ok() => Err(Trouble::Output(e)),
            _ => done,
        }
    };
    let done = std::thread::Builder::new().stack_size(64 << 20).spawn(work).expect("a thread").join();
    match done {
        Ok(Ok(Answer::Yes)) => ExitCode::SUCCESS,
        Ok(Ok(Answer::No)) => ExitCode::from(1),
        // `beam … | head`: the reader has enough.
        Ok(Err(Trouble::Output(e))) if e.kind() == ErrorKind::BrokenPipe => ExitCode::SUCCESS,
        Ok(Err(Trouble::Output(e))) => {
            eprintln!("beam: {e}");
            ExitCode::from(2)
        }
        Ok(Err(Trouble::Message(m))) => {
            eprintln!("beam: {}", archimate_core::text::lines(&m));
            ExitCode::from(2)
        }
        // The panic is on standard error already.
        Err(_) => ExitCode::from(2),
    }
}
