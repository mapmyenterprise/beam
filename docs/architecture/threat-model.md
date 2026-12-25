# Threat model

What Beam protects, against whom, and by what (story 75, 2026-12-25). Each claim was checked in the code
named beside it. It describes the state on that day; whoever changes one of these mechanisms changes this
file with it. How to report a problem: [`SECURITY.md`](../../SECURITY.md).

## What there is to protect

- **Models**, on a server and in the browser's storage: often a map of a company's systems. That nobody
  without a right reads them, and nobody changes them unnoticed.
- **Accounts and sessions**: whoever has one is that user. An administrator reads and changes everything.
- **The person's computer**, when they open a file or run a script from someone else.

## From whom

| Who | Can do | Trusted with |
|---|---|---|
| A stranger on the network | reach the server's port through the reverse proxy | nothing |
| Another website | make the browser of a signed-in user send requests | nothing |
| The author of a file or script | have a user open or run it | nothing |
| A viewer, an editor | open a shared model, change it | that model, in their role; not the server, not the others' browsers |
| A program or a language model with an access token | read what its user may read, listen to it, and change it if the token was made for that | nothing beyond that |
| An administrator | everything on the server | everything |
| Who runs the server | read the data folder and the backups | everything |

## Browser

| Threat | Protection | State |
|---|---|---|
| A file (names, colours, fonts, documentation, properties) brings markup that runs | Texts are set as text; only colours reach markup, and only as `#rrggbb` (`view.rs`); the validator escapes model text (`validator.rs`). Behind that the **Content Security Policy**: scripts only from Beam's own files, no inline script (but one of Beam's own, by its hash) or handler, no `eval`, no connection to another server (`web/index.html`; as a header from `web.rs`) | protected twice; every UI test runs under the policy and fails on a violation (`e2e/test.ts`), `e2e/csp.spec.ts` injects code |
| Styles | the policy allows inline styles: the exports to SVG, PDF and print need them. A style can change how the page looks; it can load nothing from elsewhere | accepted |
| Another site frames Beam to steal clicks | `frame-ancestors 'none'` and `X-Frame-Options` from the server. In a page neither can be said, so a plain web server has to send it | open for plain web servers, where there is no session to misuse |
| A script (`.ajs`) from someone else | It runs in a worker inside a frame without origin (`jarchi/sandbox.ts`, `script-sandbox.html`). It has the copy of the model, the opened script files and the selection, and reaches no network, no cookie, no storage. What it sends back is checked as input from outside (`messages.ts`, `edit/patch.rs`) and is one undo step; files it writes are offered as downloads | protected (`e2e/csp.spec.ts`, without and with the server). Not in the development server (`npm run dev`) |
| A script changes the model in ways its user does not notice, or never ends | Stop, Undo, the History tab | accepted: that is what a script is for |
| Images in a file that are none, or are SVG with scripts | The bytes decide what an image is (`image-type.ts`). Pictures are only ever drawn as images, where no script runs and nothing is loaded. SVG stays, because Archi has it; its address is a `data:` URL, which has no origin, also in a tab of its own | protected (`e2e/hostile-file.spec.ts`, `unit/image-type.test.mjs`) |
| Files made to exhaust memory | nesting has a limit (`xml.rs`), an archive unpacks to 1 GB at most (`archive.rs`) | a very large honest file can still fill a tab; accepted |
| Models kept in the browser | not encrypted; whoever uses the same browser profile can read them | accepted; clearing the site's data removes them |

## Server

| Threat | Protection | State |
|---|---|---|
| Guessing passwords | argon2id at OWASP's cost; 5 wrong ones per account and 20 per address (IPv6: per /64 network) in a minute, tries sent at the same time included; one answer for a wrong name and a wrong password (`auth.rs`, `api.rs`) | protected. Someone can lock an account's sign-in for a minute at a time by guessing; accepted |
| Making sign-in expensive | four hashes at once (19 MiB each), the others wait; names that cannot be one are not kept; JSON bodies up to 64 KB (`auth.rs`, `api.rs`) | protected |
| Stealing a session | random 256-bit token, `__Host-` cookie, `HttpOnly`, `Secure`, `SameSite=Lax`, new at each sign-in, ends after 30 min / 12 h, at sign-out and with a new password; open WebSockets end with it (`auth.rs`, `ws.rs`) | protected; a session that times out does not close its open WebSocket (`SessionWatch`) |
| Requests from another site | changes and the WebSocket need an allowed `Origin`; no CORS headers; `Cross-Origin-Resource-Policy` and `-Opener-Policy` `same-origin` (`auth.rs::origin_allowed`, `lib.rs`) | protected |
| Reading or changing without the role | the role is looked up for each request and followed on open connections (`api.rs::role_on`, `lib.rs::follow_role`); viewers' commands are refused (`hub.rs::writer`); a model without access is answered like one that does not exist | protected |
| An editor sends commands no Beam makes | checked before they run (`edit/incoming.rs`, `edit/patch.rs`): names, ids, nesting, image paths | protected |
| Filling the server: messages, uploads, models, connections | 8 MB a message, 50 commands a second and connection (a MB counts as one), 64 MB an upload, 256 MB a model unpacked, 50 connections a user, four uploads or exports read at once (`config.rs`, `ws.rs`, `hub.rs`, `api.rs`) | partly: no limit yet on how many models a user uploads, on how large the log grows on disk, on what waits in memory for slow connections (184), or on slow requests of strangers (185) |
| Learning about people | Names are only in the table of users; history, audit log and the server's log have ids, metrics neither. The export of a user's data needs their session or an administrator's, never a token, is in the audit log, and has no hashes, no contents of models and no other people (`privacy.rs`). A deleted user's name is overwritten in the database (`sqlite.rs`) | protected; backups have it until they are deleted ([`privacy.md`](../operations/privacy.md)) |
| Answers taken for pages | `nosniff`, `default-src 'none'` on everything but the app; downloads are attachments of type `octet-stream` with an ASCII file name (`lib.rs`, `api.rs::attachment`). Images are never served on their own | protected |
| Reading along | TLS by the proxy, HSTS a year (`deploy/Caddyfile`); without a proxy the server listens on 127.0.0.1 only | the operator's job |
| Breaking out of the process | the image has no shell, runs as UID 65532 with a read-only file system and no capabilities (`Dockerfile`, `docker-compose.yml`) | protected in the container |
| Doing something and denying it | every change has its author in the history; sign-ins, uploads and downloads are in the log | no audit log apart from it yet (74) |

## API and access tokens

- `/api/v1` takes a token and never the cookie, everything else the cookie and never a token (`v1.rs`, `api.rs`):
  another site can use neither, and a leaked token cannot make tokens, share or change passwords.
- Tokens are 256 random bits with a recognisable beginning; the server keeps a hash. They end after 365 days at
  most, when revoked and with a new password, and are never more than their user is at that moment. An address
  gets 20 wrong ones a minute, a user 600 requests. Neither the token nor what a client sent comes back in an error.
- An event stream (`v1/events.rs`) ends before its next event when the token, the account or the role is gone: every such
  change wakes all streams, and each looks into the store (`App::rights_changed`); besides, each looks every 15 seconds.
  Streams count as connections of the user. A client that does not read costs one part of the history (1 MB, or one change), not
  a growing queue, but its connection stays until it reads or breaks, as with any answer (185).
- Accepted: a token in a script on someone's disk is as safe as that disk. That is why it expires.

## `beam mcp`

It runs on the user's computer with their rights and has no network. One file, from the command line: no tool
takes a path, and no address in a model is opened. With `--read-only` there are no tools that write
(`beam-cli/src/mcp/mod.rs`, `beam-mcp`). The threat that stays is **text in a model that is written for the language model**:
Beam marks such texts as data, but no language model is immune. What helps is the client's question before
`commit_changes`, and `--read-only` for a model from someone else ([`mcp.md`](../mcp.md#safety)). Accepted.

## `/mcp` on the server

The rules of `/api/v1` hold, by the same code (`v1.rs::caller`, `may_write`, `carry_out`): the token, its scope, the account and the role
at every request, the counting, four workers, one change at a time. What is added (`v1/mcp.rs`):

| Threat | Protection | State |
|---|---|---|
| Text in a shared model written for the language model of somebody else who reads it | as for `beam mcp`: only in fields of results, marked as data. A token that reads gets no tool that writes; a change is proposed, shown and made by a second call the client asks about; it is one entry in the history under the user's name and can be undone. **Here the author can be another user, and the language model can read all models of its user and carry text from one into another** | accepted, and said in [`mcp.md`](../mcp.md#safety). A token for some models only: 173 |
| A web page uses the endpoint, also with DNS rebinding | no cookie counts, no CORS headers, and an `Origin` must be named in `allowed_origins`; one that only matches the `Host` does not count | protected |
| Another user's proposal | found only by its user and for its model, 128 random bits; the role is looked up again at the commit, and again right before the write | protected |
| Something else is made than what was shown | the commands run again on the model as it is; the change and its inverse must be the same as in the proposal, or nothing happens. Only the place among siblings may differ | protected |
| Filling the memory | proposals: an hour, 20 a user, together the size of one message (8 MB); no sessions, no streams | protected; slow requests: 185 |
| Tokens in a log | the MCP library gets the request without `Authorization` and `Cookie`; it logs warnings only | protected (`tests/v1.rs`, with everything logged) |
| A token kept by a client or its provider | expiry, revoking | accepted; OAuth: 217 |

## Backups

A backup holds every model and the password hashes. It is written with access for the server's own user only
(`backup.rs::create_private`) and read back against a hash of each file, which finds damage, not an attacker who
rewrites the hashes too. It is **not encrypted**: the guide shows how to encrypt what leaves the machine
([`server.md`](../operations/server.md#backup-and-restore)). Restoring loads the database as it is, so it is as
trustworthy as its place.

## Supply chain

Dependencies are locked (`Cargo.lock`, `package-lock.json`; the image builds with `--locked` and `npm ci`). The
release ZIP is the build the UI tests ran against, made on GitHub with a token that may read only, except for the job
that publishes (`release.yml`). Each file has a SHA-256 sum next to it, which finds a broken download, not a
replaced release.

Open (81): nothing checks for known vulnerabilities, GitHub Actions and base images are named by version and not
by hash, and there is no SBOM and no signature.

## Open points

| Story | What |
|---|---|
| 184 | Limits on disk and memory: models per user, size of the log, bytes waiting for a slow connection |
| 185 | Time limits for slow requests, before they are signed in |
| 74 | Audit log |
| 81 | Vulnerability checks, SBOM, signatures, pinned hashes |
| 75 | Self-assessment against OWASP ASVS 5.0 Level 2, before 1.0 |
