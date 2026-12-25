//! `beam mcp <file>`: one model file for language models, over the Model Context Protocol on standard
//! input and output (story 66, step 1). The guide for users is `docs/mcp.md`.
//!
//! - **The protocol** is the business of `rmcp`, the official SDK: revision 2026-07-28 and the older
//!   ones with the `initialize` handshake. Here are only the tools, most of them
//!   shared with the Beam server ([`beam_mcp`]); [`changes`] has those that are about the file.
//! - **One file.** The path comes from the command line. No tool has a parameter for a path, so there
//!   is none to be talked into.
//! - **Model text is data.** Whoever wrote the model may have written instructions into it. Texts
//!   from it are only in the fields of results, never in descriptions or instructions, and those tell
//!   the language model how to take them.
//! - **Nothing changes without `commit_changes`**, and with `--read-only` that tool is not there.

mod changes;
mod session;

use std::borrow::Cow;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError};

use archimate_core::text::{clip, line};
use beam_mcp::changes::{description, CommitChanges, ProposeChanges, MAX_OBJECTS};
use beam_mcp::{define, page, parameters, untrusted, Effect, ReadTool, ToolError, MODEL_OVERVIEW};
use rmcp::model::{
    CallToolRequestParams, CallToolResponse, CallToolResult, Implementation, ListToolsResult, PaginatedRequestParams, ServerCapabilities, ServerConfig,
};
use rmcp::schemars::JsonSchema;
use rmcp::service::RequestContext;
use rmcp::{ErrorData, RoleServer, ServerHandler, ServiceExt};
use serde::de::DeserializeOwned;
use serde_json::{Map, Value};

use crate::{Answer, Done};
use session::{Session, Settings};

/// Serve a model file to language models over MCP (standard input and output).
///
/// An MCP client starts this; docs/mcp.md shows how. The client can look at the model and propose
/// changes. Only commit_changes writes, and only to FILE; the state before is kept as FILE.bak.
#[derive(clap::Args)]
pub struct Mcp {
    /// The .archimate file. The client cannot reach any other.
    pub file: PathBuf,
    /// Without the tools that change the model.
    #[arg(long)]
    pub read_only: bool,
    /// Another state of the model, for the tool diff. It is read once, at the start.
    #[arg(long, value_name = "FILE")]
    pub base: Option<PathBuf>,
    /// Objects one proposal may add, change or remove.
    #[arg(long, value_name = "N", default_value_t = MAX_OBJECTS)]
    pub max_objects: usize,
}

/// A tool is its parameters and what it does with them.
trait Tool: DeserializeOwned + JsonSchema + 'static {
    fn run(self, session: &mut Session, client: &str) -> Result<Value, ToolError>;
}

type Run = Box<dyn Fn(Map<String, Value>, &mut Session, &str) -> Result<Value, ToolError> + Send + Sync>;

struct Entry {
    tool: rmcp::model::Tool,
    writes: bool,
    run: Run,
}

fn entry<T: Tool>(name: &'static str, title: &str, description: impl Into<Cow<'static, str>>, effect: Effect) -> Entry {
    Entry {
        tool: define::<T>(name, title, description, effect),
        writes: effect != Effect::Reads,
        run: Box::new(|arguments, session, client| parameters::<T>(arguments)?.run(session, client)),
    }
}

/// A tool that needs only the model. The overview also says what is to be known about the file.
fn look(t: ReadTool) -> Entry {
    let (overview, run) = (t.tool.name == MODEL_OVERVIEW, t.run);
    let run: Run = Box::new(move |arguments, session, _client| {
        let mut result = run(arguments, session.editor.indexed(), session.version)?;
        if overview {
            session.about_the_file(&mut result);
        }
        Ok(result)
    });
    Entry { tool: t.tool, writes: false, run }
}

/// All tools, always in this order. The descriptions are fixed texts: nothing of the model is in them.
fn tools() -> Vec<Entry> {
    use changes::{Diff, UndoMyTransaction};
    let mut tools: Vec<Entry> = beam_mcp::reading().into_iter().map(look).collect();
    tools.extend([
        entry::<Diff>("diff", "Differences", "What changed in the model since the session started, against the base file, or with a proposal.", Effect::Reads),
        entry::<ProposeChanges>("propose_changes", "Propose changes", description(), Effect::Proposes),
        entry::<CommitChanges>(
            "commit_changes",
            "Commit changes",
            "Make the change of a proposal and SAVE the model file. Do this only when the person you work for wants the change. Other open proposals end with it. If the file was changed by someone else meanwhile, nothing is written.",
            Effect::Writes,
        ),
        entry::<UndoMyTransaction>(
            "undo_my_transaction",
            "Undo my transaction",
            "Take back the newest change committed in this session, and save the file.",
            Effect::Writes,
        ),
    ]);
    tools
}

const INSTRUCTIONS: &str =
    "Beam gives access to one ArchiMate model file. Begin with model_overview, then search or query; use ids, not names, in further calls.\n";

const READ_ONLY: &str = "\nThis server is read-only: the model cannot be changed.";

const WRITING: &str =
    "\nTo change the model, call propose_changes, show the person what it would do, and call commit_changes when they agree. Only that writes the file.";

struct Server {
    session: Mutex<Session>,
    tools: Vec<Entry>,
    read_only: bool,
}

impl Server {
    fn call(&self, name: &str, arguments: Map<String, Value>, client: &str) -> Result<Value, ToolError> {
        let Some(entry) = self.tools.iter().find(|t| t.tool.name == name) else {
            return Err(ToolError::new("no such tool"));
        };
        let mut session = self.session.lock().unwrap_or_else(PoisonError::into_inner);
        let work = || {
            let reloaded = session.refresh()?;
            let mut result = (entry.run)(arguments, &mut session, client).map_err(|e| match reloaded {
                true => ToolError::new(format!("The file was changed on disk by someone else; it was read again. {}", e.0)),
                false => e,
            })?;
            if reloaded {
                result["notice"] = "The file was changed on disk by someone else. This is its new state.".into();
            }
            page::check(result)
        };
        catch_unwind(AssertUnwindSafe(work)).unwrap_or_else(|_| {
            session.start_again();
            Err(ToolError::new("This is a bug in Beam. The model was read again from the file; try it another way."))
        })
    }
}

impl ServerHandler for Server {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
            .with_server_info(Implementation::new("beam", env!("CARGO_PKG_VERSION")).with_title("Beam ArchiMate model"))
            .with_instructions(format!("{INSTRUCTIONS}{}{}", untrusted("the model file"), if self.read_only { READ_ONLY } else { WRITING }))
    }

    async fn list_tools(&self, _request: Option<PaginatedRequestParams>, _context: RequestContext<RoleServer>) -> Result<ListToolsResult, ErrorData> {
        Ok(ListToolsResult::with_all_items(self.tools.iter().map(|t| t.tool.clone()).collect()))
    }

    async fn call_tool(&self, request: CallToolRequestParams, context: RequestContext<RoleServer>) -> Result<CallToolResponse, ErrorData> {
        if !self.tools.iter().any(|t| t.tool.name == request.name) {
            return Err(ErrorData::invalid_params(format!("Unknown tool: {}", clip(&line(&request.name), 60)), None));
        }
        let client = context.client_info().map_or_else(|| "MCP client".into(), |c| clip(&line(&c.name), 60));
        let result = match self.call(&request.name, request.arguments.unwrap_or_default(), &client) {
            Ok(value) => CallToolResult::structured(value),
            Err(e) => CallToolResult::error(vec![rmcp::model::ContentBlock::text(e.0)]),
        };
        Ok(result.into())
    }
}

pub fn run(args: Mcp) -> Done {
    let settings = Settings { read_only: args.read_only, max_objects: args.max_objects };
    let session = Session::open(&args.file, args.base.as_deref(), settings)?;
    let tools = tools().into_iter().filter(|t| !(args.read_only && t.writes)).collect();
    let server = Arc::new(Server { session: Mutex::new(session), tools, read_only: args.read_only });
    // One thread: a call works on the one model, so nothing could run beside it anyway.
    let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build()?;
    let served = runtime.block_on(async {
        let service = server.serve(rmcp::transport::stdio()).await.map_err(|e| format!("mcp: {e}"))?;
        service.waiting().await.map_err(|e| format!("mcp: {e}"))
    });
    // Reading standard input cannot be stopped from here; the program ends anyway.
    runtime.shutdown_background();
    served?;
    Ok(Answer::Yes)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What a client puts into the context before anything was asked: it has to stay small.
    #[test]
    fn the_tools_have_plain_descriptions_and_fit_into_a_context() {
        let tools = tools();
        let names: Vec<_> = tools.iter().map(|t| t.tool.name.as_ref()).collect();
        assert_eq!(names[..8], ["model_overview", "search", "get_object", "traverse", "get_view", "query", "validate", "diff"]);
        assert_eq!(names[8..], ["propose_changes", "commit_changes", "undo_my_transaction"]);
        assert!(tools.iter().all(|t| t.writes != t.tool.annotations.as_ref().unwrap().read_only_hint.unwrap()));
        let size = tools.iter().map(|t| serde_json::to_string(&t.tool).unwrap().len()).sum::<usize>();
        assert!(size < 16_000, "{size} bytes of tool definitions");
        // No tool takes a path.
        for t in &tools {
            for name in t.tool.input_schema.get("properties").and_then(Value::as_object).into_iter().flat_map(|p| p.keys()) {
                assert!(!["path", "file", "url", "uri"].iter().any(|p| name.contains(p)), "{}: {name}", t.tool.name);
            }
        }
    }
}
