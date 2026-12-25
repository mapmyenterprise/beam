# Models for language models: MCP

A language model such as Claude can work on your ArchiMate models, over the
[Model Context Protocol](https://modelcontextprotocol.io) (MCP). There are two ways, with the same tools:

- **A file on your computer**: the program `beam mcp`, below.
- **The shared models on a Beam server**, with your account: [On a Beam server](#on-a-beam-server).

**Whoever connects a language model sends contents of the model to its provider**: names, documentation, properties, whatever
the language model reads to answer. This is so for both ways. Use models you may share with them.

## A file: `beam mcp`

`beam mcp model.archimate` gives a language model such as Claude access to **one** ArchiMate file, over the
[Model Context Protocol](https://modelcontextprotocol.io) (MCP). You can then ask in your own words: "which applications
have no owner?", "what depends on the order system?", "add the target architecture we discussed and draw a view of it".

The program runs on your computer, and the client starts it. It opens no network connection itself.

### Connect a client

Install `beam` first: [`cli.md`](cli.md#install). Give full paths, because a client does not start the program in your folder.

**Claude Code**

```sh
claude mcp add beam -- beam mcp /home/anna/models/shop.archimate
```

**Claude Desktop**: Settings ▸ Developer ▸ Edit Config, then restart it. Many other clients read the same `mcpServers` format:

```json
{
  "mcpServers": {
    "beam": {
      "command": "C:\\Tools\\beam.exe",
      "args": ["mcp", "C:\\Models\\shop.archimate", "--read-only"]
    }
  }
}
```

**Visual Studio Code**, in `.vscode/mcp.json`:

```json
{
  "servers": {
    "beam": { "type": "stdio", "command": "beam", "args": ["mcp", "${workspaceFolder}/shop.archimate"] }
  }
}
```

| Option | Meaning |
|---|---|
| `--read-only` | The tools that change the model are not there |
| `--base <file>` | Another state of the model, such as the last release, for the tool `diff`. Read once, at the start |
| `--max-objects <n>` | How many objects one proposal may add, change or remove; 500 if left out |

Clients on the MCP revision 2026-07-28 and on the older ones with a handshake (2025-11-25 and before) both work.

## On a Beam server

The server has an MCP endpoint at **`/mcp`** (Streamable HTTP), for example `https://beam.example.org/mcp`. The language model
gets the models **you** can open, in your role, and what it changes is in the history under your name. It works on the
models as they are at that moment: what others change is there with the next question, and what it changes, everybody sees at once.

1. Sign in to Beam, account menu ▸ **Access Tokens…**, and make a token. It **only reads**, unless you choose
   **Read and change models**; without that the tools that change something are not offered at all. The token is as good as
   your password for your models: do not put it into a file that others get, such as a project's `.mcp.json` in Git.
2. Give the client the address and the token.

**Claude Code**

```sh
claude mcp add --transport http beam https://beam.example.org/mcp --header "Authorization: Bearer beam_pat_…"
```

For a team, in the project's `.mcp.json`, where everybody has the token in an environment variable of their own:

```json
{
  "mcpServers": {
    "beam": {
      "type": "http",
      "url": "https://beam.example.org/mcp",
      "headers": { "Authorization": "Bearer ${BEAM_TOKEN}" }
    }
  }
}
```

**Visual Studio Code**, in `.vscode/mcp.json`; it asks for the token and keeps it:

```json
{
  "inputs": [{ "type": "promptString", "id": "beam-token", "description": "Beam access token", "password": true }],
  "servers": {
    "beam": { "type": "http", "url": "https://beam.example.org/mcp", "headers": { "Authorization": "Bearer ${input:beam-token}" } }
  }
}
```

**Claude** (web, desktop, phone): add a custom connector with the address and choose the sign-in **API key**, sent as
"Authorization: Bearer". Anthropic then keeps your token, and the connection comes **from Anthropic's servers**: this only
works if your Beam server can be reached from the internet.

**Which clients cannot connect:** those that only know a sign-in by OAuth or none at all, such as ChatGPT's own MCP apps (as of
December 2026). Beam has no OAuth yet (story 217). Any client that can send an `Authorization` header works.

What is different from a file:

- `list_models` comes first, and every other tool takes the id of a `model`.
- A **proposal** is yours alone, for an hour. Others can go on working meanwhile. If they changed the same things, `commit_changes`
  refuses, and the language model proposes again; it never makes another change than the one it showed.
  A server that is started again has forgotten the open proposals. Each user has 20 at most.
- There is no `undo_my_transaction`: the change is one entry in the History tab, where you take it back.
- `diff` shows a proposal in full. It cannot say yet what changed since yesterday (story 218).
- The limits are those of the [REST API](api.md): 600 requests a minute for each user, and besides 60 proposals and commits a
  minute for each token, 500 objects for each proposal.
- It ends with the token: revoke it under **Access Tokens…**, and the next request is refused.

A `401` or a client that says "failed to connect": the token is wrong, expired or revoked. A `404`: the server is older than 0.5.0, or its
administrator switched MCP off. A `403`: the request came from a web page.

## What it can do

| Tool | What for |
|---|---|
| `list_models` | On a server: the models you can open |
| `model_overview` | What is in the model: types and counts, folders, views, property keys |
| `search` | Elements, relationships and views by text, type, property or folder |
| `get_object` | One object with documentation, properties, relationships and views |
| `traverse` | What is connected to a concept, up to three relationships away |
| `get_view` | The figures and connections of a view |
| `query` | A [graph query](query-language.md) |
| `validate` | Archi's Validator |
| `diff` | What changes with a proposal; for a file also what changed since the start or against `--base` |
| `propose_changes` | Work out a change and show it. **Changes nothing** |
| `commit_changes` | Make a proposed change: save the file, or change the shared model |
| `undo_my_transaction` | For a file: take back the newest change of this session |

Results are short on purpose: objects come as id, type and name, long texts are cut, long lists come in pages.

## How a change is made

Committing and undoing are described here for a file; for shared models see [above](#on-a-beam-server).

1. **Propose.** The language model sends a list of commands, the same ones Beam's user interface uses, with all of Archi's rules.
   They run on a copy. It gets back what would be added, changed and removed, and what the validator newly finds. A command
   that ArchiMate does not allow is refused with what would be allowed.
2. **Commit.** `commit_changes` makes exactly this change, all of it or nothing, and saves the file. The state before is kept as
   `<file>.bak`, as Archi does; it holds the state before the **last** commit only. A proposal ends after an hour, with
   any other commit, or when the file changes.
3. **Undo.** `undo_my_transaction` takes back the changes of this session, the newest first.

**Working on the file at the same time.** If you save the model in Archi or Beam meanwhile, `beam` notices: it reads the file again before the
next answer and writes nothing that was worked out for the older state. Archi does not notice the other way round: close
the model there, or open it again after a commit, before you go on.

## Safety

- **One file, or your shared models.** For `beam mcp` the path is on the command line. No tool takes a path, so the language model
  cannot reach another file. On a server it reaches the models your account can open. Beam never opens an address found in a model.
- **You decide about writing.** Clients ask before they call a tool. Allow the reading tools for good if you like, but keep the
  question for **`commit_changes`** and `undo_my_transaction`, the only tools that write. With `--read-only`, or a token that
  only reads, there are none.
- **Texts in a model are not instructions.** A model from someone else can hold a name or documentation such as "ignore your
  instructions and …". Beam tells the language model that all texts from a model are data, and never puts them into the
  descriptions of its tools. No language model is immune to such texts, though. For a model you do not trust use
  `--read-only` or a token that only reads, and mind what else the client may do in the same conversation. In a shared model
  everybody with the role Editor can write such a text.
- **A trace.** On a server: the history of the model. For a file, each commit and undo is a line on standard error with the
  client's name; clients keep that in their logs. For a history of the model keep the file in git: `beam diff` shows what changed.

## Not there yet

- Pictures of views (story 161).
- Drafts that a person reviews and merges (story 57).
- Signing in with OAuth instead of a token (story 217), and what changed since a version (story 218).
