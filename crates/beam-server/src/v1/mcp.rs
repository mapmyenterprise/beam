//! `/mcp`: the models of this server for language models, over the Model Context Protocol (story 66, step 2). The
//! guide for users is `docs/mcp.md`; the tools themselves are in [`beam_mcp`], as those of `beam mcp <file>`.
//!
//! - **The rules of `/api/v1`**: a personal access token, looked up with account and role at every request; the same
//!   counting, the same few workers, the same way into the model ([`carry_out`]). A token that only reads gets no
//!   tools that write.
//! - **No sessions.** Every request stands alone (revision 2026-07-28 has none, the older ones allow it), and is
//!   answered with one JSON object: nothing stays open, and there is nothing a client could forget to close.
//! - **What waits is the proposals** ([`Proposals`]), for an hour, a bounded number and size per user. They are
//!   found only by the user who made them, for the model they were made for.
//! - **What was shown is what is made**: `commit_changes` runs the commands again on the model as it is, and refuses
//!   if that does not come to exactly the same change. So others may go on editing something else meanwhile.
//! - **Not from web pages.** No client of ours is one, so a request with an `Origin` needs one that
//!   `allowed_origins` names. An `Origin` that is only like the `Host` does not count: with DNS rebinding both are the attacker's.
//! - The token goes no further than the check: the SDK gets the request without it.

use std::sync::{Mutex, OnceLock, PoisonError};

use archimate_core::text::{clip, line};
use axum::body::Body;
use axum::extract::Request;
use axum::http::header::{AUTHORIZATION, COOKIE, ORIGIN};
use axum::routing::any;
use beam_mcp::changes::{description, CommitChanges, Preview, ProposeChanges, LIFETIME, MAX_PROPOSALS, WRITES_PER_MINUTE};
use beam_mcp::page::{self, short};
use beam_mcp::read::{differences, Shown as Part};
use beam_mcp::{define, parameters, untrusted, Effect, ToolError};
use rmcp::model::{
    CallToolRequestParams, CallToolResponse, CallToolResult, ContentBlock, Implementation, ListToolsResult, PaginatedRequestParams, ServerCapabilities,
    ServerConfig, Tool,
};
use rmcp::schemars::{self, JsonSchema};
use rmcp::service::RequestContext;
use rmcp::transport::streamable_http_server::session::never::NeverSessionManager;
use rmcp::transport::streamable_http_server::{StreamableHttpServerConfig, StreamableHttpService};
use rmcp::{ErrorData, RoleServer, ServerHandler};

use super::*;

const INSTRUCTIONS: &str = "Beam gives access to the ArchiMate models its user shares with others on a server. Begin with list_models; every other tool takes the id of a model. Then model_overview, search or query; use ids, not names, in further calls. Other people may change a model at any time.\n";

const READ_ONLY: &str = "\nThis access token only reads: models cannot be changed.";

const WRITING: &str = "\nTo change a model, call propose_changes, show the person what it would do, and call commit_changes when they agree. Only that changes the model, and everyone who works on it sees it at once.";

pub fn routes(app: &App) -> Router<App> {
    let nothing = || any(|| async { not_found("endpoint") });
    let mcp = if app.config.mcp { any(serve) } else { nothing() };
    Router::new()
        .route("/mcp", mcp)
        // Clients look here for a way to sign in. There is none, and the web app is no answer.
        .route("/.well-known/{*path}", nothing())
        .layer(axum::middleware::map_response(|mut response: Response| async {
            response.headers_mut().insert(CACHE_CONTROL, HeaderValue::from_static("no-store"));
            response
        }))
}

/// May a request with these headers come in, as far as its `Origin` goes?
fn from_a_page(headers: &HeaderMap, allowed: &[String]) -> bool {
    let named = |o: &HeaderValue| o.to_str().is_ok_and(|o| allowed.iter().any(|a| a.trim_end_matches('/').eq_ignore_ascii_case(o)));
    headers.get_all(ORIGIN).iter().any(|o| !named(o))
}

async fn serve(State(app): State<App>, request: Request) -> Response {
    if from_a_page(request.headers(), &app.config.allowed_origins) {
        tracing::warn!("a request to /mcp from the page of another site was refused");
        let error = json!({ "jsonrpc": "2.0", "error": { "code": -32600, "message": "This origin may not use this server" } });
        return (StatusCode::FORBIDDEN, axum::Json(error)).into_response();
    }
    let (mut parts, body) = request.into_parts();
    let (user, token) = match caller(&mut parts, &app, Scope::Read).await {
        Ok(found) => found,
        Err(e) => return e.into_response(),
    };
    parts.headers.remove(AUTHORIZATION);
    parts.headers.remove(COOKIE);
    let config = StreamableHttpServerConfig::default()
        .with_legacy_session_mode(false)
        .with_json_response(true)
        // Which names lead here is the proxy's business; `Origin` was looked at above.
        .disable_allowed_hosts()
        .with_max_request_body_bytes(app.config.max_message_bytes);
    let server = Server { app, user, writes: token.scopes.contains(&Scope::Write), token: token.id };
    let service = StreamableHttpService::new(move || Ok(server.clone()), Arc::new(NeverSessionManager::default()), config);
    service.handle(Request::from_parts(parts, body)).await.map(Body::new)
}

// ───────────────────────── the tools ─────────────────────────

/// What a tool does here; the first kind is the same for a file.
#[derive(Clone, Copy)]
enum Run {
    Look(fn(Map<String, Value>, Indexed, u64) -> Result<Value, ToolError>),
    ListModels,
    Diff,
    Propose,
    Commit,
}

struct Entry {
    tool: Tool,
    /// Only for a token that may write.
    writes: bool,
    run: Run,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct ListModels {
    /// 1 to 100, 25 if left out.
    limit: Option<u32>,
    /// next_cursor of the page before.
    cursor: Option<String>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Diff {
    /// The handle from propose_changes.
    proposal: String,
    /// Also positions, colours and orders. false if left out.
    #[serde(default)]
    layout: bool,
    /// 1 to 100, 25 if left out.
    limit: Option<u32>,
    /// next_cursor of the page before.
    cursor: Option<String>,
}

/// The parameter every tool but `list_models` has besides its own.
const MODEL: &str = "model";

fn with_model(mut tool: Tool) -> Tool {
    let schema = Arc::make_mut(&mut tool.input_schema);
    let field = json!({ "type": "string", "description": "The id of the model, from list_models." });
    if let Value::Object(properties) = schema.entry("properties").or_insert_with(|| json!({})) {
        properties.insert(MODEL.into(), field);
    }
    if let Value::Array(required) = schema.entry("required").or_insert_with(|| json!([])) {
        required.insert(0, MODEL.into());
    }
    tool
}

/// All tools, always in this order. The descriptions are fixed texts: nothing of a model is in them.
fn tools() -> &'static [Entry] {
    static TOOLS: OnceLock<Vec<Entry>> = OnceLock::new();
    TOOLS.get_or_init(|| {
        let models = "The ArchiMate models on this server that the user can open, with id, name and the user's role: a viewer cannot change the model. Begin here.";
        let mut tools = vec![Entry { tool: define::<ListModels>("list_models", "List models", models, Effect::Reads), writes: false, run: Run::ListModels }];
        tools.extend(beam_mcp::reading().into_iter().map(|t| Entry { tool: with_model(t.tool), writes: false, run: Run::Look(t.run) }));
        let commit = "Make the change of a proposal in the shared model, as one entry in its history under the user's name. Everyone who works on the model sees it at once. Do this only when the person you work for wants the change. If others changed the same things meanwhile, nothing is changed.";
        tools.extend([
            Entry {
                tool: with_model(define::<Diff>("diff", "Differences", "All differences a proposal would make, in pages.", Effect::Reads)),
                writes: true,
                run: Run::Diff,
            },
            Entry {
                tool: with_model(define::<ProposeChanges>("propose_changes", "Propose changes", description(), Effect::Proposes)),
                writes: true,
                run: Run::Propose,
            },
            Entry {
                tool: with_model(define::<CommitChanges>("commit_changes", "Commit changes", commit, Effect::Writes)),
                writes: true,
                run: Run::Commit,
            },
        ]);
        tools
    })
}

/// One request: whose it is, and what the token may do.
#[derive(Clone)]
struct Server {
    app: App,
    user: User,
    /// The id of the token.
    token: String,
    writes: bool,
}

impl ServerHandler for Server {
    fn get_info(&self) -> ServerConfig {
        let (untrusted, rest) = (untrusted("the models"), if self.writes { WRITING } else { READ_ONLY });
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
            .with_server_info(Implementation::new("beam-server", env!("CARGO_PKG_VERSION")).with_title("Beam ArchiMate models"))
            .with_instructions(format!("{INSTRUCTIONS}{untrusted}{rest}"))
    }

    async fn list_tools(&self, _request: Option<PaginatedRequestParams>, _context: RequestContext<RoleServer>) -> Result<ListToolsResult, ErrorData> {
        Ok(ListToolsResult::with_all_items(tools().iter().filter(|t| self.writes || !t.writes).map(|t| t.tool.clone()).collect()))
    }

    async fn call_tool(&self, request: CallToolRequestParams, _context: RequestContext<RoleServer>) -> Result<CallToolResponse, ErrorData> {
        let Some(entry) = tools().iter().find(|t| t.tool.name == request.name) else {
            return Err(ErrorData::invalid_params(format!("Unknown tool: {}", clip(&line(&without_tokens(&request.name)), 60)), None));
        };
        if entry.writes && !self.writes {
            return Err(ErrorData::invalid_params("This access token only reads: it does not have the scope model:write", None));
        }
        let result = self.call(entry.run, request.arguments.unwrap_or_default()).await;
        Ok(match result {
            Ok(value) => CallToolResult::structured(value),
            Err(ToolError(message)) => CallToolResult::error(vec![ContentBlock::text(without_tokens(&message))]),
        }
        .into())
    }
}

impl From<Problem> for ToolError {
    fn from(p: Problem) -> ToolError {
        ToolError(match p.retry_after {
            Some(seconds) if p.code != "rate-limit" => format!("{}. Try again in {seconds} s.", p.detail.trim_end_matches('.')),
            _ => p.detail,
        })
    }
}

/// [`work`], for a job with a message for the language model.
async fn job<T: Send + 'static>(app: &App, job: impl FnOnce() -> Result<T, ToolError> + Send + 'static) -> Result<T, ToolError> {
    work(app, move || Ok(job())).await?
}

impl Server {
    async fn call(&self, run: Run, mut arguments: Map<String, Value>) -> Result<Value, ToolError> {
        if let Run::ListModels = run {
            return self.list_models(parameters(arguments)?);
        }
        let Some(Value::String(model)) = arguments.remove(MODEL) else {
            return Err(ToolError::new("Say which model: its id, from list_models, as \"model\"."));
        };
        match run {
            Run::ListModels => unreachable!("answered above"),
            Run::Look(look) => self.look(&model, look, arguments).await,
            Run::Diff => self.diff(&model, parameters(arguments)?).await,
            Run::Propose => self.propose(&model, parameters(arguments)?).await,
            Run::Commit => self.commit(&model, parameters(arguments)?).await,
        }
    }

    fn list_models(&self, asked: ListModels) -> Result<Value, ToolError> {
        let all = models_of(&self.app, &self.user).map_err(Problem::from)?;
        // Another list has other cursors.
        let ids: String = all.iter().map(|(m, _)| &*m.id).collect();
        let list = u64::from_str_radix(&token_hash(&ids)[..12], 16).unwrap_or_default();
        let page = page::Cursor::read(asked.cursor.as_deref(), list).map_err(|_| ToolError::new("The list changed. Ask again without a cursor."))?;
        let show = |(m, role): &(crate::store::ModelInfo, Role)| json!({ "id": m.id, "name": short(&m.name), "role": role });
        page::check(page.page("models", &all, page::limit(asked.limit, 25, 100), show).into())
    }

    async fn look(
        &self,
        model: &str,
        look: fn(Map<String, Value>, Indexed, u64) -> Result<Value, ToolError>,
        arguments: Map<String, Value>,
    ) -> Result<Value, ToolError> {
        let (state, _, role) = state(&self.app, &self.user, model).await?;
        job(&self.app, move || {
            let mut result = look(arguments, state.indexed(), state.version)?;
            result["version"] = state.version.into();
            result["role"] = json!(role);
            page::check(result)
        })
        .await
    }

    /// Proposing and committing: may the user, and not too often?
    fn may_write(&self, model: &str) -> Res<()> {
        may_write(&self.app, &self.user, model)?;
        limited(self.app.api.requests.count(&format!("w:{}", self.token), WRITES_PER_MINUTE as u32))
    }

    async fn propose(&self, model: &str, asked: ProposeChanges) -> Result<Value, ToolError> {
        self.may_write(model)?;
        let (handle, seed) = (format!("{:016x}{:016x}", seed(), seed()), seed());
        let body = json!({ "tx": format!("mcp-{handle}"), "label": line(&asked.label), "commands": asked.commands }).to_string();
        let state = self.app.hub.state(model).await.map_err(Problem::from)?;
        let (limit, max_objects) = (self.app.config.max_message_bytes, self.app.config.mcp_max_objects);
        let (result, proposal) = job(&self.app, move || {
            let (mut change, _) = Change::read(body.as_bytes())?;
            change.shown = Some(Shown { seed, effect: String::new() });
            let batch = change.attempt(&state)?;
            let command = change.command(&state, &batch, limit)?;
            let effect = effect(&state.model, batch.model());
            Change::check(&state, command)?;
            let preview = Preview {
                handle: &handle,
                label: &change.label,
                before: &state.model,
                after: batch.model(),
                created: batch.created(),
                max_objects,
                next: "Nothing is changed yet. commit_changes with this proposal makes the change in the shared model.",
            };
            let mut result = preview.answer()?;
            result["version"] = state.version.into();
            Ok((
                page::check(result)?,
                Proposal { handle, user: String::new(), model: String::new(), body: body.into_bytes().into(), seed, effect, made: Instant::now() },
            ))
        })
        .await?;
        self.app.api.proposals.keep(Proposal { user: self.user.id.clone(), model: model.into(), ..proposal }, limit);
        Ok(result)
    }

    /// The change of this user's proposal `handle` for `model`, as it was shown, with its hash and size.
    async fn proposed(&self, model: &str, handle: &str) -> Result<(Change, String, usize), ToolError> {
        let gone = "There is no such proposal for this model: it is older than an hour, newer ones took its place, or the server was started again. If you may have committed it, look whether the change is there. Otherwise propose the changes again.";
        let (body, shown) = self.app.api.proposals.find(&self.user.id, model, handle).ok_or_else(|| ToolError::new(gone))?;
        job(&self.app, move || {
            let (mut change, hash) = Change::read(&body)?;
            change.shown = Some(shown);
            Ok((change, hash, body.len()))
        })
        .await
    }

    async fn diff(&self, model: &str, asked: Diff) -> Result<Value, ToolError> {
        let (state, ..) = state(&self.app, &self.user, model).await?;
        let (change, ..) = self.proposed(model, &asked.proposal).await?;
        job(&self.app, move || {
            let batch = change.attempt(&state)?;
            let part = Part { layout: asked.layout, limit: asked.limit, cursor: asked.cursor };
            page::check(differences(&state.model, batch.model(), state.version, part)?)
        })
        .await
    }

    async fn commit(&self, model: &str, asked: CommitChanges) -> Result<Value, ToolError> {
        self.may_write(model)?;
        let (change, hash, size) = self.proposed(model, &asked.proposal).await?;
        let made = carry_out(&self.app, &self.user, model, Arc::new(change), hash, size).await.map_err(|p| match p.code {
            "model-changed" | "invalid-command" => ToolError::new(format!("{}. Propose the changes again.", p.detail.trim_end_matches('.'))),
            _ => p.into(),
        })?;
        Ok(json!({ "version": made.version, "label": made.label, "next": "The change is made. The person can undo it in Beam, in the History tab." }))
    }
}

// ───────────────────────── proposals ─────────────────────────

/// A change that waits for its commit.
struct Proposal {
    handle: String,
    user: String,
    model: String,
    /// As a request to `/api/v1` has it: small, and read again with the same checks.
    body: Arc<[u8]>,
    seed: u64,
    effect: String,
    made: Instant,
}

/// The proposals of everyone, the newest last; in memory only.
#[derive(Default)]
pub struct Proposals(Mutex<Vec<Proposal>>);

impl Proposals {
    /// Keep a proposal. Those that are too old go, and the oldest of this user above [`MAX_PROPOSALS`] or, together, `bytes`.
    fn keep(&self, new: Proposal, bytes: usize) {
        let mut all = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let (mut number, mut size) = (1, new.body.len());
        let mut kept: Vec<Proposal> = Vec::with_capacity(all.len() + 1);
        for p in all.drain(..).rev().filter(|p| p.made.elapsed() < LIFETIME) {
            if p.user == new.user {
                number += 1;
                size = size.saturating_add(p.body.len());
                if number > MAX_PROPOSALS || size > bytes {
                    continue;
                }
            }
            kept.push(p);
        }
        kept.reverse();
        kept.push(new);
        *all = kept;
    }

    fn find(&self, user: &str, model: &str, handle: &str) -> Option<(Arc<[u8]>, Shown)> {
        let all = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let p = all.iter().find(|p| p.handle == handle && p.user == user && p.model == model && p.made.elapsed() < LIFETIME)?;
        Some((p.body.clone(), Shown { seed: p.seed, effect: p.effect.clone() }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use beam_mcp::MODEL_OVERVIEW;

    fn proposal(handle: &str, user: &str, size: usize) -> Proposal {
        let (seed, effect, made) = (1, String::new(), Instant::now());
        Proposal { handle: handle.into(), user: user.into(), model: "m".into(), body: vec![0; size].into(), seed, effect, made }
    }

    #[test]
    fn proposals_do_not_pile_up_and_belong_to_one_user_and_model() {
        let all = Proposals::default();
        all.keep(proposal("b", "bob", 10), 100);
        for i in 0..50 {
            all.keep(proposal(&format!("a{i}"), "anna", 1), 100);
        }
        let there = |user: &str, handle: &str| all.find(user, "m", handle).is_some();
        assert!(there("bob", "b"), "others do not push it out");
        assert!(there("anna", "a49") && there("anna", "a30") && !there("anna", "a29"));
        assert!(!there("anna", "b") && all.find("bob", "n", "b").is_none());
        all.keep(proposal("large", "anna", 100), 100);
        assert!(there("anna", "large") && !there("anna", "a49"));
        assert_eq!(all.0.lock().unwrap().len(), 2);
        // An hour later the next proposal of anyone clears up.
        if let Some(before) = Instant::now().checked_sub(LIFETIME) {
            all.0.lock().unwrap()[0].made = before;
            assert!(!there("bob", "b"));
            all.keep(proposal("c", "carl", 1), 100);
            assert_eq!(all.0.lock().unwrap().len(), 2);
        }
    }

    #[test]
    fn a_page_needs_an_origin_that_is_named() {
        let with = |o: &str| HeaderMap::from_iter([(ORIGIN, o.parse().unwrap()), (axum::http::header::HOST, "evil.example".parse().unwrap())]);
        let own = ["https://beam.example/".to_string()];
        assert!(!from_a_page(&HeaderMap::new(), &[]));
        assert!(!from_a_page(&with("https://beam.example"), &own));
        for origin in ["http://evil.example", "null", ""] {
            assert!(from_a_page(&with(origin), &own) && from_a_page(&with(origin), &[]), "{origin}");
        }
    }

    #[test]
    fn the_tools_fit_into_a_context_and_name_their_model() {
        let size = tools().iter().map(|t| serde_json::to_string(&t.tool).unwrap().len()).sum::<usize>();
        assert!(size < 17_000, "{size} bytes of tool definitions");
        for t in tools() {
            let required = t.tool.input_schema.get("required").and_then(Value::as_array).cloned().unwrap_or_default();
            assert_eq!(required.contains(&json!(MODEL)), t.tool.name != "list_models", "{}", t.tool.name);
        }
        assert_eq!(tools()[1].tool.name, MODEL_OVERVIEW);
    }
}
