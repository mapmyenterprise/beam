# A model for language models: `beam mcp`

`beam mcp model.archimate` gives a language model such as Claude access to **one** ArchiMate file, over the
[Model Context Protocol](https://modelcontextprotocol.io) (MCP). You can then ask in your own words: "which applications
have no owner?", "what depends on the order system?", "add the target architecture we discussed and draw a view of it".

The program runs on your computer, and the client starts it. It opens no network connection itself. What the language model
reads goes to its provider, as everything in the conversation does: use a model you may share with them.

## Connect a client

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

## What it can do

| Tool | What for |
|---|---|
| `model_overview` | What is in the model: types and counts, folders, views, property keys |
| `search` | Elements, relationships and views by text, type, property or folder |
| `get_object` | One object with documentation, properties, relationships and views |
| `traverse` | What is connected to a concept, up to three relationships away |
| `get_view` | The figures and connections of a view |
| `query` | A [graph query](query-language.md) |
| `validate` | Archi's Validator |
| `diff` | What changed since the start, against `--base`, or with a proposal |
| `propose_changes` | Work out a change and show it. **Changes nothing** |
| `commit_changes` | Make a proposed change and save the file |
| `undo_my_transaction` | Take back the newest change of this session |

Results are short on purpose: objects come as id, type and name, long texts are cut, long lists come in pages.

## How a change is made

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

- **One file.** The path is on the command line. No tool takes a path, so the language model cannot reach another file, and `beam`
  never opens an address found in a model.
- **You decide about writing.** Clients ask before they call a tool. Allow the reading tools for good if you like, but keep the
  question for **`commit_changes`** and `undo_my_transaction`, the only tools that write. With `--read-only` there are none.
- **Texts in a model are not instructions.** A model from someone else can hold a name or documentation such as "ignore your
  instructions and …". Beam tells the language model that all texts from the file are data, and never puts them into the
  descriptions of its tools. No language model is immune to such texts, though. For a model you do not trust use
  `--read-only`, and mind what else the client may do in the same conversation.
- **A trace.** Each commit and undo is a line on standard error with the client's name; clients keep that in their logs. For a history
  of the model keep the file in git: `beam diff` shows what changed.

## Not there yet

- Pictures of views (story 161).
- Working on a model on the Beam server, with its accounts and roles, and drafts that a person reviews and merges
  (step 2 of story 66).
