# Label expressions (TextRenderer)

How Archi turns a `labelExpression` into the text a figure, a connection or a model tree item shows.
Source: `archi/com.archimatetool.editor/src/com/archimatetool/editor/ui/textrender/*.java` (5.10.0),
`archi/com.archimatetool.markdown/src/com/archimatetool/markdown/MarkdownConverter.java` (commonmark-java 0.30.0).
Everything marked *verified* is in the oracle fixture `tests/fixtures/labels.archimate` +
`tests/fixtures/expected/labels.txt` (153 label cases, 8 tree labels) built by `tests/build-fixture-labels.ajs`,
and `tests/fixtures/expected/labels-view.png` (how figures draw it). Beam's port: `crates/archimate-core/src/labels.rs`.

## 1. Storage and supported objects
- Stored as a feature: `<feature name="labelExpression" value="..."/>` (`TextRenderer.FEATURE_NAME`). The XML
  attribute keeps real newlines as `&#xA;`. Setting `""` through jArchi removes the feature (*verified*:
  getter `null`, `hasFormatExpression` false).
- `isSupportedObject`: diagram objects/connections of ArchiMate concepts **except Junction**, Note, Group,
  DiagramModelReference, every DiagramModelConnection (plain), Folder. Not: concepts themselves, views, the model.
  jArchi refuses the others: `ArchiScriptException: Label expressions are not supported for business-actor: Customer`
  and `... for junction: ` (*verified*); the getter on a concept returns `null`, `labelValue` `""`.
- `render(object, defaultText)`: no expression (feature absent) → `defaultText`. An expression that is set but
  renders to `""` or `" "` gives exactly that (*verified*: `${property:Missing}` → `""`, `" "` → `" "`): the
  figure then shows no name.

## 2. Where it is used
| Caller | Call | Note |
|---|---|---|
| Element/group/ref figure (`AbstractTextControlContainerFigure.setText`) | `render(dmo, safeString(name))` | |
| Note (`NoteFigure.setText`) | `render(note, content)` | without expression the content is shown **unrendered** |
| Connection (`AbstractDiagramConnectionFigure.setText`) | only if `nameVisible` (feature, default true): `render(conn, name.trim())` | `nameVisible=false` hides the label even with an expression; `labelValue` is still rendered (*verified*, PNG) |
| Model tree (`TreeModelViewer.getAncestorFolderRenderText`) | concepts and views only: nearest ancestor folder expression (`getFormatExpressionFromAncestorFolder` walks up until a folder has one), `renderWithExpression(object, expr)`, then `normaliseNewLineCharacters` (every run of CR/LF → one space) and cut to 256 chars; empty result → normal name | folders show their own label via `AbstractModelView` |
| "Used in Views" section | same as tree for the views | |
| jArchi `labelValue` | `render(object)` (`""` default) | |

## 3. The render loop (`TextRenderer.renderWithExpression`)
```
result = expr.replace("\\n", "\n")            // backslash-n -> LF, once, before anything else
seen = {}
do {
    seen.add(result)
    if seen.size() == 10: return "*** Recursion Error in Label Expression ***"
    for r in [Name, Documentation, Type, Specialization, Properties, TextContent, Relationship, Viewpoint, If, WordWrap]:
        result = r.render(object, result)
} while result not in seen
catch Throwable -> "*** Error in Label Expression ***"
return result.replace("\\:", ":").replace("\\\\", "\\")   // only at the very end
```
Consequences (*verified*):
- A value that contains an expression is rendered in the next pass, against the **same object** (not the
  object the value came from): model property `Banner = "Model says ${name}"`, `$model{property:Banner}` on
  "Recursion Host" → `Model says Recursion Host`. Element named `Name ${type}` with `${name}` → `Name Business Object`.
  Documentation `Doc of ${name} with **bold**` → `Doc of MD with-expression with bold` (Markdown first, name next pass).
- Stops when a pass gives a value seen before, and returns that value: `self = "${property:self}"` → literal
  `${property:self}`; `ping`/`pong` referring to each other → literal `${property:ping}`. No error.
- Error only after 10 distinct results: a chain of 8 property hops settles (`end of chain 8`), 9 hops →
  recursion error; `grow = "x${property:grow}"` → recursion error.
- Each regex renderer replaces all matches of the **current** text with `text.replace(match, value)` (literal,
  all occurrences), but values inserted in this pass are not rescanned by that renderer.
- `\n` is converted before rendering, escapes `\:` and `\\` after. So `a\\nb` → `a\` + LF + `b`; `\${name}` →
  `\Customer`; `a\:b c\\d e\x` → `a:b c\d e\x`. Escapes in **values** are unescaped too (property
  `a\nb \: c \\ d` → `a\nb : c \ d`, the `\n` stays two characters). A real LF in the expression stays.
- Unknown tokens stay: `${foo} $foo{name} ${Name} ${NAME} $model{foo}` unchanged (tokens are case-sensitive).

## 4. Prefixes (`AbstractTextRenderer.getObjectFromPrefix`)
Pattern: `\$(mfolder|vfolder|model|view|source|target|parent|(?:connection|triggering|access|specialization|composition|assignment|aggregation|realization|serving|influence|flow|association):(?:source|target))?\{...\}`.
"Actual object": diagram ArchiMate object/connection → its concept; view reference → referenced view; else itself.

| Prefix | Result | Not applicable → |
|---|---|---|
| none | actual object | |
| `$model` | the model | |
| `$view` | `getDiagramModel()` for any `IDiagramModelComponent`; **a view is one too** (returns itself, so `$view{name}` in a view's tree label is the view) | folder/concept: null |
| `$mfolder` | actual object's container if it is a folder (element figure → concept's folder, reference → referenced view's folder, folder → parent folder, relationship → its folder) | note/group/plain connection, top-level folder: null |
| `$vfolder` | container of the object's view (for a view: its own folder) | |
| `$parent` | actual object of `eContainer()`: top-level figure → view, nested → parent concept / group, connection → its **source** object (connections are stored under the source), folder → parent folder or model, concept in tree → folder | |
| `$source` / `$target` | only for diagram connections: actual source/target (a connection end that is a connection → its relationship) | |
| `$<x>:source` | diagram object: first **drawn** connection ending on it whose actual object's EClass name lower-cased **contains** `x` → its source; else first model relationship targeting the concept that matches | concepts in the tree (not `IConnectable`) → null |
| `$<x>:target` | same with outgoing connections / source relationships | |

`connection:` only matches plain connections (EClass `DiagramModelConnection`); relationship EClass names are
`AssignmentRelationship` etc., so `association:` matches association, `access:` access. Order is the list order:
`$access:target{name}` with four drawn accesses → the first created (`Order W`). Model fallback verified:
Customer with no drawn serving → `$serving:source{name}` = `Hidden API` (model-only relationship).

What a renderer does when the prefix gives null or a wrong kind differs (*verified*):
| Renderer | null / wrong kind |
|---|---|
| name, type, specialization, documentation, property:key, content | replaced by `""` |
| `properties`, `propertiesvalues`, `properties:sep:key` | **left as is** (`$view{properties}` on a folder stays literal) |

## 5. The renderers
| Token | Value |
|---|---|
| `${name}` | `getName()` (`""` for unnamed; plain connections and notes are `""`) |
| `${documentation}` / `${doc}` | IDocumentable's documentation; on the model: **purpose**; then `MarkdownConverter.toText` (§6). Note is not documentable → `""` |
| `${type}` | `ArchiLabelProvider.getDefaultName(eClass)`: `Business Actor`, `Business Object`, `Business Process`, `Application Service`, `Node`, `Driver`, `Goal`, `Triggering relation`, `Assignment relation`, `Influence relation`, `Access relation`, `Folder`, `View`, `ArchiMate Model`, `Note`, `Group`, `Connection` (plain) |
| `${specialization}` | name of the **primary** (first) profile, else `""` |
| `${property:key}` | value of the **first** property with that key; key = any chars except `}` (may contain spaces and `:`); missing → `""` |
| `${properties}` | `key: value` lines joined with `\n` (no trailing LF), all properties in order incl. duplicates and empty values (`Empty: `) |
| `${propertiesvalues}` | values only, `\n`-joined (empty value → empty line) |
| `${properties:sep:key}` | values of all properties with that key joined by `sep` (`sep` has no `:`; `\n` in it is LF) |
| `${content}`, `$connection:source{content}`, `$connection:target{content}` | `ITextContent` (notes) content; only these prefixes, `$source{content}` stays literal; on non-notes `""` |
| `${strength}` | only when the actual object is an influence relationship (`+`, or `""`); elsewhere literal; no prefix form |
| `${accessType}` | only on access: `Write`, `Read`, `Access`, `Read/Write` (index 0..3); elsewhere literal |
| `${viewpoint}` | for any diagram component (incl. views in the tree) of an ArchiMate view: viewpoint name (`Layered`, `Application Cooperation`, `None` for no viewpoint); otherwise (folders) `""`. No prefix form: `$view{viewpoint}` stays literal |
| `${if:c:t}` / `${if:c:t:e}` / `${nvl:c:a}` | §7 |
| `${wordwrap:n:text}` | §8 |

A property without `value` attribute (`<property key="NullValue"/>`) reads back as `""` (ecore default of
`Property.value`), so it renders as empty, no error (*verified*).

## 6. Markdown to text (`MarkdownConverter.toText`, commonmark-java 0.30.0)
Parser extensions: autolink, ins (`++x++`), GFM strikethrough, GFM tables. `TextContentRenderer` with
`LineBreakRendering.SEPARATE_BLOCKS` (blocks separated by a blank line) and a custom renderer: a **Link prints only
its destination** (the link text is dropped), HtmlBlock prints nothing, HtmlInline tags are dropped (inner text stays).
`null` → `""`; blank (`isBlank`) → returned unchanged. Applied to **every** documentation (also plain text).
Verified outputs (`\n` = LF):

| Markdown input | Text |
|---|---|
| `First line\nSecond line\n\nAfter a blank line` | `First line\nSecond line\n\nAfter a blank line` |
| `This is **bold** text` | `This is bold text` |
| `This is *italic* text` | `This is italic text` |
| `This is _under_ text` | `This is under text` |
| `This is ~~strike~~ text` | `This is /strike/ text` |
| ``Use `code()` here`` | `Use "code()" here` |
| `# Heading One\nBody text` | `Heading One\n\nBody text` |
| `# Heading One\n\n## Heading Two\n\nBody text` | `Heading One\n\nHeading Two\n\nBody text` |
| `Title\n=====` | `Title` |
| `See [link](https://example.com) here` | `See https://example.com here` |
| `See [Example](https://example.com "Title") here` | `See https://example.com here` |
| `Visit https://example.org now` | `Visit https://example.org now` |
| `Mail <https://example.net>` | `Mail https://example.net` |
| `- one\n- two\n- three` | `- one\n- two\n- three` |
| `* alpha\n* beta` | `* alpha\n* beta` |
| `1. first\n2. second\n3. third` | `1. first\n2. second\n3. third` |
| `3. three\n4. four` | `3. three\n4. four` |
| `- outer\n  - inner\n- outer2` | `- outer\n  - inner\n- outer2` |
| `First paragraph\nstill first.\n\nSecond paragraph.` | `First paragraph\nstill first.\n\nSecond paragraph.` (soft break = LF) |
| `\| Col A \| Col B \|\n\|---\|---\|\n\| a1 \| b1 \|\n\| a2 \| b2 \|` | `Col A\| Col B\na1\| b1\na2\| b2` (cells joined by `\| `, no outer pipes, no separator row) |
| `> quoted text\n\nafter` | `«quoted text»\n\nafter` (U+00AB/U+00BB) |
| ```` ```\nlet x = 1;\n``` ```` | `let x = 1;` |
| `line one  \nline two\\\nline three` (two-space and backslash hard breaks) | `line one\nline two\nline three` |
| `above\n\n---\n\nbelow` | `above\n\n***\n\nbelow` |
| `a <b>bold</b> b` | `a bold b` |
| `<div>\nblock\n</div>\n\nafter` | `after` |
| `![alt text](pic.png)` | `"alt text" (pic.png)` |
| `++inserted++ text` | `inserted text` |
| `\*not italic\* and snake_case_name` | `*not italic* and snake_case_name` |
| ``**Bold** and *italic* with `code` and [x](http://x.y)`` | `Bold and italic with "code" and http://x.y` |
| `Windows line 1\r\nWindows line 2` | `Windows line 1\nWindows line 2` (CRLF → LF) |
| `- a\r\n- b` | `- a\n- b` |
| `  padded  \n` | `padded` |
| `   ` (blank) | `   ` (unchanged) |
| model purpose `The **purpose** of the\nfixture model.` (`$model{documentation}`) | `The purpose of the\nfixture model.` |
| group `Group **doc**\n\nsecond paragraph` | `Group doc\n\nsecond paragraph` |

## 7. if / nvl (`IfRenderer`)
Each part is `(?:\\:|(?!\$prefix?\{)(?:[^:}\\]|\\:|\\\\))*`: no `:`, `}` or `\` except the escapes `\:` and
`\\`, and no start of another expression. Order in a pass: if/then/else, then if/then, then nvl, after all other
renderers except wordwrap (so `${name}`, `${property:x}` inside are already replaced). `isBlank()` decides
(whitespace-only = blank). Escapes stay escaped until the end of the loop.
- `${if:${name}:Name\: ${name}}` → `Name: Customer`; unnamed `${if:${name}:named:unnamed}` → `unnamed`;
  `${if:${name}::no name}` → `no name`; `${if: :then:else}` → `else`; `[${if::then}]` → `[]`.
- `${if:a:b:c:d}` → no match, stays literal.
- **Trap:** a rendered value that contains `:` splits the parts. Element `Ratio: 3`: `${if:${name}:has name}` →
  `${if:Ratio: 3:has name}` = if/then/else → ` 3`; `${nvl:${name}:no name}` → no match → literal
  `${nvl:Ratio: 3:no name}` (*verified*).
- `${nvl:${property:Empty}:empty value}` → `empty value`; `${nvl:${name}:(unnamed)}` → name or `(unnamed)`.

## 8. wordwrap (`WordWrapRenderer.wrap`)
`${wordwrap:<digits>:<text without "}" and without "${">}`; runs last in a pass, so inner tokens are already
rendered. Splits at existing LFs (kept), then each line: words = split after each space (the space stays on the
word); a word is appended while `len + word.length <= n`, else if `len + word.trim().length <= n` the trimmed word
is appended, else the line is flushed with LF and the word starts the next line. Lines keep their trailing space;
words longer than `n` are not broken. *Verified*:
- `${wordwrap:10:The quick brown fox jumps over the lazy dog}` → `The quick \nbrown fox \njumps over\nthe lazy \ndog`
- `${wordwrap:5:${name} is a Supercalifragilistic word}` → `Customer \nis a \nSupercalifragilistic \nword`
- `${wordwrap:0:a b}` → `a \nb`
- `${wordwrap:8:first line\nsecond line here}` → `first \nline\nsecond \nline \nhere`
- `${wordwrap:12:${documentation}}` → `First line\nSecond line\n\nAfter a \nblank line`

## 9. Tree labels (*verified* `OUT|tree` lines)
- Folder "Labelled Business" expression `${type}: ${name}${if:${property:Owner}: (owner ${property:Owner})} in $parent{name} [$serving:source{name}]`:
  folder itself → `Folder: Labelled Business (owner Team A) in Business []`; concept in sub folder "Inner" (no own
  expression, inherits) → `Business Object: Inner Object (owner Carol) in Inner []`; unnamed event →
  `Business Event:  in Labelled Business []`. `$serving:source` is always empty for concepts.
- Sub folder with its own expression wins for its content (`Own Role / Role doc / [] / Key Role / [$view{properties}]`).
- Relationships: `$source{name}` → `""`; `${strength}`/`${accessType}` only replaced on their type
  (`Pushes [Influence relation] +${accessType} ...`, `reads [Access relation] ${strength}Read ...`).
- Views: `Second View - Application Cooperation - View - Second view doc - Status: Draft - [Second View] [Labelled Views] [Labelled Views]`
  (`${viewpoint}`, `$view`, `$vfolder` work on the view itself).

## 10. Porting notes
- Implement the loop exactly (10-distinct-results limit, stop on any repeat, escapes before/after) and the renderer
  order; replace with literal string replacement of every occurrence of the matched token.
- The `properties` family leaves the token when the prefix target has no properties; everything else blanks it.
- Use the Java regexes from §4/§7/§8 (lookahead `(?!\$prefix?\{)`); Rust's `regex` has no lookahead, so match
  by hand or use `fancy-regex`.
- Markdown → text needs a commonmark port with the custom Link/HTML rules and the extension renderings above. Beam:
  `crates/archimate-core/src/markdown.rs` (pulldown-cmark + a port of `TextContentWriter`); not ported: the autolink
  extension for bare `www.` and e-mail addresses (Archi prints `http://www…` / `mailto:…`; not in the oracle).
