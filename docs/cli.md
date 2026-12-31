# The command line: `beam`

`beam` does with files what Beam does in the browser, with the same core: check a model, export and convert it, ask it
questions, compare two versions and merge changes. It needs no browser, no server and no Archi, so it fits into a
pipeline. `beam mcp` lets a language model work on a file: see [`mcp.md`](mcp.md).

```sh
beam validate model.archimate
beam query model.archimate 'MATCH (a:ApplicationComponent) WHERE NOT (a)--() RETURN a'
beam diff before.archimate after.archimate
```

## Install

Each [release](https://github.com/mapmyenterprise/beam-ea/releases/latest) from 0.4.0 on has the program for Linux
(`beam-X.Y.Z-linux-x86_64.tar.gz`, runs on every distribution), Windows (`beam-X.Y.Z-windows-x86_64.zip`) and Macs with
Apple silicon (`beam-X.Y.Z-macos-arm64.tar.gz`). Unpack it and put `beam` on your `PATH`. The `.sha256` file next to it has the
checksum: `sha256sum -c beam-….sha256` (`shasum -a 256 -c` on a Mac).

The programs are not signed yet. If you downloaded one with the browser, Windows warns at the first start (**More info**, then
**Run anyway**), and macOS refuses it until you run `xattr -d com.apple.quarantine beam`.

For other systems, build it with [Rust](https://rustup.rs) (1.88 or newer), from the repository:

```sh
cargo install --locked --git https://github.com/mapmyenterprise/beam-ea beam-cli
```

or in a checkout `cargo build --release -p beam-cli`, which writes `target/release/beam`. On Windows without Visual
Studio, Rust's GNU toolchain also needs a MinGW-w64 on the `PATH` (for `dlltool`), such as WinLibs.

## What all commands share

- **Input:** a `.archimate` file (plain or an archive with images), an Open Exchange file (`.xml`), or Archi's CSV files:
  the folder with `elements.csv`, `relations.csv` and `properties.csv`, or one of the files if they have a prefix. Beam
  looks at the content, not at the name.
- **Results** go to standard output, messages to standard error, so `beam … > file` and `beam … | jq` work.
- **`--json`** gives the whole result for programs. Texts are cut only in the readable form.
- **Exit codes**, as `diff` and `grep` have them:

  | Code | Meaning |
  |---|---|
  | 0 | All is well |
  | 1 | The answer is "no": errors in the model, differences, conflicts, rows where there should be none |
  | 2 | It could not be done: a wrong option, a file that cannot be read, a mistake in the query |

- **Writing:** a file is written whole or not at all. One that exists is replaced only with `--force`. Only
  `beam merge --in-place` and `beam merge3 --output <ours> --force` change a file they read, and stop if somebody
  changed it meanwhile. `--in-place` keeps the state before as `<file>.bak`, as Archi does.

`beam help <command>` lists all options.

## Commands

### `beam validate <file>`

Archi's Validator: the same checks with the same texts. The exit code is 1 if there are errors; `--fail-on warning`,
`advice` or `never` moves the line.

### `beam export <file> --format csv|xlsx|open-exchange --output <path>`

- **`csv`** writes Archi's three files into a folder, byte for byte as Archi does. `--delimiter comma|semicolon|tab`,
  `--encoding utf8|utf8-bom|windows1252`, `--prefix my-`, `--strip-newlines` and `--excel` are the options of Archi's
  dialog.
- **`xlsx`** writes one workbook with a sheet per table.
- **`--tables`** picks Beam's tables with all their columns instead: `elements`, `relations`, `properties`, `views`,
  `view_objects`, `view_connections`, `folders`.
- **`open-exchange`** writes the Open Group's exchange format. `--no-folders` leaves out the folders, `--lang en`
  names the language.

### `beam convert <input> <output>`

Makes a `.archimate` or an Open Exchange file (`.xml`) from anything Beam reads. Open Exchange files do not hold
everything an Archi model has, for example images; what they lack is lost on the way there.

### `beam query <file> <query>`

Runs a [graph query](query-language.md). `-` instead of the query reads it from standard input, `--query-file` from a
file. `--format table` (the default), `csv` or `json`; JSON has the ids and types of concepts, too. With `--expect-none`
the exit code is 1 if there are rows, which turns a query into a rule:

```sh
beam query model.archimate --expect-none \
  'MATCH (a:ApplicationComponent) WHERE a.prop["Owner"] IS NULL RETURN a'
```

### `beam diff <before> <after>`

What was added (`+`), removed (`-`), changed (`~`) and moved (`>`), with every field before and after. The exit code
is 1 if there are differences. `--ignore-layout` leaves out positions, sizes, colours and orders. Objects are matched by id,
so compare versions of one model.

### `beam merge <file> <source>`

Brings another model, an Open Exchange file or CSV files into a model, as **Import** does in Beam. Without an output it
only tells what would change. `--output new.archimate` writes the result to another file, `--in-place` back into the model.

- `--update` overwrites what is in both; without it only new objects come in. `--update-all` includes the model's own
  name and top-level folders. CSV files always update.
- `--by-name` also matches by type and name, `--key "CMDB id"` by the value of a property.
- **Conflicts**, such as a relationship ArchiMate does not allow, are listed with `!`. Then nothing is written and the
  exit code is 1. `--allow-conflicts` writes all the same and does with each what the list says.
- `--as-archi` does exactly what Archi's importer does, with its errors.

This is an import of one model into another. To merge two versions of one model, use `beam merge3`.

### `beam merge3 <base> <ours> <theirs>`

Merges two versions of a `.archimate` file that both come from `base`. What only one side changed is taken, also when both
changed the same element in different fields or worked on the same view. What both changed differently is a **conflict**.
Without an output it only lists them; `--output merged.archimate` writes the result (`--force` replaces a file, also `ours`).

```
! update update: BusinessActor "Customer", name
    base "Customer", ours "Client", theirs "Buyer"
    taken: ours   [updateUpdate:id-50a15649:name]
```

- `!` stands before a conflict to decide, `*` before a decided one or an information.
- **The output is written with conflicts, too:** a whole, valid model with what the list says was taken. A change counts more
  than a deletion, else ours. The exit code is 1 until every conflict is decided.
- **Decide** with `--ours` or `--theirs` for all, and with `--choose WHAT=SIDE`, as often as needed, for one conflict (its id in
  brackets), one object (its id) or one kind (`deleteUpdate=theirs`). The most exact decision counts.
- **`--json`** gives the conflicts with all three values, for programs.

| Kind | Meaning |
|---|---|
| `updateUpdate` | Both changed the same field differently |
| `deleteUpdate` | One side deleted what the other changed: an object with its relationships and figures, or a property |
| `deleteUse` | One side deleted what something new of the other side needs |
| `moveMove` | Both moved it, to different folders or figures |
| `invalidRelationship`, `junction` | Together the two sides give a relationship Archi does not allow |
| `cycle` | Each side moved one folder or figure into the other |
| `connectionEnds` | One side gave a relationship other ends, the other drew it between the old ones |
| `damagedId` | An id that was there twice in one of the files may mean different objects |
| `leftOut` | It could not be kept: what it needs is not there, or the concept has another type than its specialization now |
| `order`, `nesting` | Information: an order both changed; a figure in another one without the relationship for it |
| `duplicate` | Suggestion: both sides added this. Both stay, unless you say `--choose duplicate=ours`: then the two become one |

Texts such as the documentation are merged as a whole, not line by line.

#### Git merges models with it

Without it Git merges the lines of the file. That fails with every second change and can give a file Archi does not open.
In the repository, say in `.gitattributes` which files it is for, and commit that:

```
*.archimate merge=beam
```

Everyone who merges also tells their Git once what `beam` is (`--global` for all repositories):

```sh
git config --global merge.beam.name "Merge of ArchiMate models"
git config --global merge.beam.driver "beam merge3 %O %A %B --output %A --force --name %P"
```

`git merge`, `rebase`, `cherry-pick` and `stash pop` use it from then on. With a conflict Git stops as usual. The file in the working
folder is a model that opens in Beam and Archi, with what the list says was taken. Correct it there, or merge the three versions
again with your decisions:

```sh
git show :1:model.archimate > base.tmp
git show :2:model.archimate > ours.tmp
git show :3:model.archimate > theirs.tmp
beam merge3 base.tmp ours.tmp theirs.tmp --choose "updateUpdate:id-50a15649:name=theirs" --output model.archimate --force
git add model.archimate
```

Or decide in the browser: write the three files as above, with the ending `.archimate`. Open yours in Beam, choose Import ▾, **Merge
Versions…** with theirs as the other version and the base as the file both were made from, and save the result as the model's
file. Start from your version, not from the file `beam merge3` wrote: that has neither the list of conflicts nor your `--choose`
decisions, and merging it once more only asks where yours was taken.

On Windows run these lines in Git Bash: PowerShell's `>` can change the text it writes.

In a rebase, "ours" is the branch you rebase onto and "theirs" your own commit; that is Git's way. If `beam` cannot read one of
the files (exit code 2), Git leaves your version and marks the file as a conflict. A web page such as GitHub's merge button does
not run it: merge there only what has no conflict, or merge on your computer.

## In a pipeline

A GitHub workflow that checks each pull request on a repository with a model:

```yaml
on: pull_request
permissions:
  contents: read
jobs:
  model:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@v7.0.1
        with:
          fetch-depth: 0
      - name: Install beam
        env:
          VERSION: 0.5.0
        run: |
          file="beam-$VERSION-linux-x86_64.tar.gz"
          cd "$RUNNER_TEMP"
          curl -sSfL --remote-name-all "https://github.com/mapmyenterprise/beam-ea/releases/download/v$VERSION/$file"{,.sha256}
          sha256sum -c "$file.sha256"
          tar -xzf "$file"
          echo "$RUNNER_TEMP/beam-$VERSION-linux-x86_64" >> "$GITHUB_PATH"
      - name: No errors
        run: beam validate model.archimate
      - name: Every application has an owner
        run: beam query model.archimate --expect-none --query-file rules/owner.cypher
      - name: What changed
        run: |
          git show "origin/$GITHUB_BASE_REF:model.archimate" > /tmp/before.archimate
          beam diff --ignore-layout /tmp/before.archimate model.archimate >> "$GITHUB_STEP_SUMMARY" || test $? -eq 1
```

Exit code 1 of `beam diff` only means that something
changed; the `|| test $? -eq 1` lets the step fail for real trouble alone.

## Archi's options

A pipeline written for Archi's command line can call `beam` instead of Archi. The options have Archi's names, and as in Archi the
steps run in a fixed order: load or create, import, export, save.

```sh
beam --loadModel model.archimate --csv.export out/ --xmlexchange.export out/model.xml --xmlexchange.exportFolders
```

| Works | Not supported |
|---|---|
| `--loadModel`, `--createEmptyModel` (without a template), `--saveModel` | `--createEmptyModel <template>` |
| `--csv.import`, `--csv.export`, `--csv.exportDelimiter`, `--csv.exportEncoding`, `--csv.exportFilenamePrefix`, `--csv.exportExcelCompatible`, `--csv.exportStripNewLines` | `--script.runScript` (jArchi): scripts run in Beam's browser app only |
| `--xmlexchange.import`, `--xmlexchange.export`, `--xmlexchange.exportFolders`, `--xmlexchange.exportLang` | `--html.createReport`, `--jasper.*`: Beam has no reports yet |
| `--importModel`, `--importModel.update`, `--importModel.updateAll` | `--modelrepository.*` (coArchi) |
| `--abortOnException` (always the case) | |

`-application`, `-consoleLog`, `-nosplash`, `-data` and `-clean` belong to Archi's launcher and are ignored. Differences:

- **The first error ends the run with exit code 2.** Archi goes on after an error, saves the unchanged model and exits
  with 0.
- An option that is not supported is refused before anything runs.
- `--csv.exportEncoding ANSI` is Windows-1252 on every system; in Archi it is the encoding of the computer.

## Not there yet

- Images of views: they are drawn in the browser (story 161).
- Ready-made programs to download (story 160).
