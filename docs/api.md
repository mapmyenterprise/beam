# The REST API

Other programs read and change the models of a [Beam server](operations/server.md) through `/api/v1`: a nightly export, a
report, a check in a pipeline, an import from another system. MCP over HTTP follows (story 66). For a model file without a server there is the program `beam` ([command line](cli.md), [MCP](mcp.md)).

The server describes the API for machines at `/api/v1/openapi.json` (OpenAPI 3.1, no token needed), for Postman, Bruno or a
client generator. Every release has the same file, `beam-openapi-X.Y.Z.json`.

## An access token

1. Sign in to the web app, open the menu with your name and choose **Access Tokens…**.
2. Give the token a name that says where it is used, and the number of days it is valid (90 unless you say otherwise, 365 at
   most). It only reads models, unless you choose **Read and change models**.
3. Copy it: it is shown only this once. The server keeps a hash.

Send it with every request. Read it from a file or a secret of your pipeline, so that it is neither in the script nor in the
history of the shell:

```sh
export BEAM=https://beam.example.com/api/v1
export BEAM_TOKEN=$(cat ~/.config/beam-token)
curl -sS -H "Authorization: Bearer $BEAM_TOKEN" $BEAM/models
```

```json
{ "models": [{ "id": "m-3f…", "name": "Enterprise", "created": 1798112340000, "role": "viewer" }], "total": 1 }
```

- **A token sees what you see**, at that moment: if you lose your role on a model, so does the token. The token of an
  administrator reads every model of the server. For a pipeline, better make an account of its own with the role Viewer on the
  models it needs.
- **It only reads**, unless you chose otherwise when you made it; a token cannot get more rights later. One that may change
  models can add, overwrite and delete in every model you can edit, in your name. For an import, too, better make an account of
  its own, with the role Editor on the one model it feeds.
- It works only in `/api/v1`. It cannot make tokens, change passwords, manage users or share models. The other
  way round, the session of the web app does not count in `/api/v1`.
- **It ends** when it expires, when you revoke it, when your account is deleted, and when your password changes, by you or by
  an administrator: whoever knew the old password may have made a token. While an account is disabled, its tokens do not work.
- **If one gets out**, revoke it. Every token begins with `beam_pat_`, followed by 64 hexadecimal digits; secret scanners find
  it with `beam_pat_[0-9a-f]{64}`.
- Never put a token into a URL: URLs end up in logs. The API does not read it there.

## Reading

| `GET /api/v1/…` | Gives |
|---|---|
| `models` | the models you can open |
| `models/{model}` | name, purpose, your role, the current version, counts, the top-level folders |
| `models/{model}/objects` | elements, relationships and views; `type`, `q` (text), `property`, `folder` narrow it down |
| `models/{model}/objects/{object}` | one object: documentation, properties, relationships, the views that show it |
| `models/{model}/views/{view}` | the figures and connections of a view with their positions |
| `models/{model}/export?format=` | the whole model: `archimate` (Archi's file), `oef` (Open Exchange XML), `csv` (a ZIP with three files) |
| `models/{model}/transactions?since=` | what changed since you last asked |
| `models/{model}/events` | what changes, [as it happens](#events) |

```sh
auth="Authorization: Bearer $BEAM_TOKEN"
model=m-3f…

# All application components with "crm" in the name, the documentation or a property
curl -sS -H "$auth" "$BEAM/models/$model/objects?type=ApplicationComponent&q=crm"

# Everything that has the property Owner with "Sales" in it
curl -sS -H "$auth" "$BEAM/models/$model/objects?property=Owner&q=Sales"

# The model as an Open Exchange file, with the file name the server suggests
curl -sS -OJ --fail-with-body -H "$auth" "$BEAM/models/$model/export?format=oef"
```

`type` is `element`, `relationship`, `view`, or a type of ArchiMate (`BusinessActor`, `Serving`), in any case. There are no
pictures of views yet (story 161).

### Pages

Lists have a `limit` (100 unless you say otherwise, 500 at most) and, if there is more, a `next`. Send that as `cursor` with
the same other parameters:

```sh
url="$BEAM/models/$model/objects?type=element&limit=500"
cursor=
while :; do
  page=$(curl -sS --fail-with-body -H "$auth" "$url${cursor:+&cursor=$cursor}") || { echo "$page" >&2; break; }
  echo "$page" | jq -r '.objects[] | [.id, .type, .name] | @tsv'
  cursor=$(echo "$page" | jq -r '.next // empty')
  [ -n "$cursor" ] || break
done
```

A cursor is good for one version of the model. If someone changes the model between two pages, the answer is
[`stale-cursor`](#stale-cursor): begin again. To get everything of a model that is being edited, take the export; it is one
version.

### Following changes

Every change makes the `version` of a model one higher. Begin with the version you have read, and ask what came after it:

```sh
curl -sS -H "$auth" "$BEAM/models/$model/transactions?since=41"
```

```json
{ "transactions": [{ "version": 42, "position": "42-90ac51be77d2f013", "label": "Rename", … }],
  "next": 42, "position": "42-90ac51be77d2f013", "more": false, "version": 42 }
```

**Remember `position` and send it as the next `since`**, as it is; `more` says whether there is something already. Each
transaction has the version it made, its position, the time, who made it and its name in the history. Its `ops` are the single
changes in the form Beam's own clients use; that form can change with a version of Beam.

A position is the version with a mark of the history. It matters **when a backup is restored**: the server then goes on from an
older version, and the same numbers come a second time for other changes. With a position the answer is
[`unknown-version`](#unknown-version), and you read the model again as a whole. A number alone (`since=42`, or the `next` of an
answer) works, too, but tells you so only until others have changed the restored model often enough.

### Events

`GET /api/v1/models/{model}/events` does not end: it sends every change once it is stored, as
[server-sent events](https://html.spec.whatwg.org/multipage/server-sent-events.html). `-N` keeps curl from collecting them:

```sh
curl -sSN --fail-with-body -H "$auth" "$BEAM/models/$model/events?since=41"
```

```text
id: 41-3f0a9b27c1d5e846

id: 42-90ac51be77d2f013
event: transaction
data: {"version":42,"position":"42-90ac51be77d2f013","label":"Rename",…}

:
```

- `data` is one line with a transaction as above, `id` its position. The first block has only an `id`: where the stream begins.
  Ignore events with another name.
- **`since`** is where to begin, a position or a version: first comes what was missed, then what happens, without a gap and nothing
  twice. Without it the stream begins now.
- **When the connection breaks,** connect again with the last `id` in the header `Last-Event-ID`, as libraries for server-sent
  events do by themselves; it counts more than `since`. Wait some seconds before, each try counts as a request.
- When nothing happens, a comment (`:`) comes every 15 seconds. If you hear nothing for a minute, the connection is dead.
- **The stream ends** when the server stops, and **at once when the token is revoked or expires, the account is disabled or
  deleted, its password changes, or the role on the model is taken away**. The next try says why.
- Take your time with an event: the server sends the next ones when you read them, and keeps nothing in memory for you but the
  part it is sending.
- A stream counts as a browser tab of the token's user (`max_connections_per_user` of the server, 50); one more gets
  [`too-many-connections`](#too-many-connections). It does not count against the requests per minute while it is open.

This program prints every change of a model, also those made while it was not running, and keeps a copy of the model at the
time it began. It needs Python and nothing else:

```python
import http.client, json, os, pathlib, sys, time, urllib.error, urllib.request

url = f"{os.environ['BEAM']}/models/{sys.argv[1]}"
state = pathlib.Path("beam-position.txt")


def get(path, **headers):
    headers["Authorization"] = f"Bearer {os.environ['BEAM_TOKEN']}"
    return urllib.request.urlopen(urllib.request.Request(url + path, headers=headers), timeout=60)


def read_whole():
    """The first time, and when a backup was restored on the server."""
    with get("/export?format=archimate") as answer:
        pathlib.Path("model.archimate").write_bytes(answer.read())
        return answer.headers["X-Beam-Version"]


def follow(position):
    with get("/events", **{"Last-Event-ID": position}) as stream:
        data = None
        for line in stream:
            name, _, value = line.decode().rstrip("\n").partition(": ")
            if name == "id":
                position = value
            elif name == "data":
                data = json.loads(value)
            elif name == "":  # the end of a block
                if data:
                    print(data["version"], data["author"].get("name"), data["label"], flush=True)
                state.write_text(position)  # after the work is done
                data = None


while True:
    wait = 5
    try:
        follow(state.read_text() if state.exists() else read_whole())
    except urllib.error.HTTPError as e:
        if e.code == 409:
            state.write_text(read_whole())
        elif e.code == 429 or e.code >= 500:
            wait = int(e.headers.get("Retry-After", 30))
        else:  # the token or the role is gone
            sys.exit(e.read().decode())
    except (OSError, http.client.HTTPException) as e:
        print("connecting again:", e, file=sys.stderr)
    time.sleep(wait)
```

## Changing a model

`POST /api/v1/models/{model}/transactions` takes a list of commands, the ones Beam's own web app uses, and carries them out in
order, **all or none**. The token needs the scope `model:write`, its user at least the role Editor.

```sh
cat > change.json <<'EOF'
{
  "tx": "crm-import-2026-12-24",
  "label": "Import from the CRM",
  "commands": [
    { "type": "createConcept", "ref": "app", "kind": "ApplicationComponent", "name": "CRM" },
    { "type": "createConcept", "ref": "sales", "kind": "BusinessActor", "name": "Sales" },
    { "type": "createRelationship", "kind": "ServingRelationship", "name": "", "source": "$app", "target": "$sales" },
    { "type": "setProperties", "id": "$app", "properties": [{ "key": "Owner", "value": "Sales" }] }
  ]
}
EOF
curl -sS --fail-with-body -H "$auth" -H "Content-Type: application/json" --data-binary @change.json \
  "$BEAM/models/$model/transactions"
```

```json
{
  "created": { "app": "id-5c…", "sales": "id-91…" },
  "label": "Import from the CRM",
  "tx": "crm-import-2026-12-24",
  "version": 42
}
```

The change is **one entry in the history**, with your `label` and the token's user as its author. Whoever has the model open
sees it at once. That user can take it back as a whole: **History ▸ Undo Whole Change** at one of the objects it changed, in a
browser that had the model open when it happened.

- `ref` gives what a command creates a name; later commands write `"$app"` for its id, and `created` in the answer has the id.
  `createElement` and `createConnection` make a concept and a figure or connection on the view: `$a` is the concept,
  `$a.figure` the other one. A name, a documentation or a value that begins with `$` is a text.
- `label` is one line of at most 200 bytes.

### Sending it again

`tx` is your own id for the change, up to 100 letters, digits and `- _ . :`. If the answer got lost, **send the same request
again**: the model is not changed twice, and you get the answer of the first time, also days later or after a restart of the
server. What counts is `label` and `commands`; the same `tx` with others is [`tx-reused`](#tx-reused). An id belongs to one
model and to the user who used it: take something no other program uses, such as the name of the job with its date, or a UUID. A
request that was refused used up nothing.

### When others work on the model

- **Without `base`** the commands apply to the model as it is at that moment. That fits a program that says how things
  should be: "the owner of this application is Sales".
- **With `base`**, the version you read, they apply only if nobody changed the model since; otherwise the answer is
  [`model-changed`](#model-changed) with the version it is at now, and nothing happens. That fits a program that computed the
  commands from what it read. Look at what is new (`transactions?since=`), and send them again.
- `"strict": false` together with `base` applies them anyway.

### Trying it first

With `"dryRun": true` nothing changes; `tx` can be left out. The answer says what would: the numbers in `counts`, each object
with its fields before and after in `changes`, and what the [validator](../README.md) finds afterwards and did not find before in
`newIssues`. The ids of new objects in it are examples.

```sh
jq '.dryRun = true' change.json | curl -sS --fail-with-body -H "$auth" -H "Content-Type: application/json" --data-binary @- \
  "$BEAM/models/$model/transactions" | jq '{counts, newIssues}'
```

### The commands

Each is an object with `type` and these fields; `?` marks those that can be left out. Any other field is refused.

```text
createConcept {kind, name, folder?}
createRelationship {kind, name, source, target, folder?}
createView {name, folder?}
createFolder {parent, name}
rename {id, name}
setDocumentation {id, text}
setPurpose {text}
setProperties {id, properties}
addProperty {id, key, value}
setAttributes {ids, key, value}
setSpecialization {ids, specialization}
setRelationshipEnd {relationship, concept, sourceEnd}
changeType {ids, kind}
moveItemsToFolder {ids, folder}
deleteModelObjects {ids}
generateView {query, name, viewpoint}
setViewpoint {view, viewpoint}
addElementToView {parent, element, bounds}
addRelationshipToView {relationship, source, target}
createElement {parent, kind, name, x, y}
createConnection {view, source, target, kind}
createGroup {parent, x, y, width, height}
createNote {parent, x, y, width, height, text}
setNoteText {id, text}
setBounds {changes}
nest {parent, moves, relations}
setAppearance {ids, key, value}
deleteFromView {view, ids}
```

- `kind` is a type of ArchiMate as in the answers (`ApplicationComponent`, `ServingRelationship`). `createRelationship` takes
  concepts as `source` and `target`; `createConnection` and `addRelationshipToView` take figures.
- `bounds` is `{"x", "y", "width", "height"}`, relative to the figure or view around it; width and height -1 are the default
  size. `changes` of `setBounds` is a list of `{"id", "x", "y", "width", "height"}`, `moves` of `nest` one of `{"id", "x", "y"}`,
  `relations` is `[]`.
- `properties` replaces the whole list; `addProperty` adds one.
- `setAttributes`: `key` is `accessType` (`0` write, `1` read, `2` access, `3` read/write), `strength`, `directed`, or `type` of
  a Junction. `setAppearance`: `fillColor` with `#rrggbb` and the like. `null` is the default.
- `generateView` draws a view with a layout: `query` is `{"start": [ids], "depth": 1, "layout": "layers"}` (or `force`,
  `radial`), at most 200 elements.
- `deleteModelObjects` also deletes the relationships and figures of a concept, as Archi does.

### How much at once

A request has at most 500 commands and 8 MB, may work for 10 seconds, and what it changes must fit into 8 MB, too (the server's
`max_message_bytes`): everyone who has the model open gets it. A user can send as many commands per second as a browser
(`submits_per_second`, 50 unless the server says otherwise); a request with more than that counts as that many, so one per
second is fine. Above it the answer is `rate-limit`. Dry runs count as requests only. Send a large import in parts, each with a
`tx` of its own.

## Errors

Errors are JSON as RFC 9457 describes it (`application/problem+json`):

```json
{
  "type": "https://github.com/mapmyenterprise/beam-ea/blob/main/docs/api.md#not-found",
  "title": "Not found",
  "status": 404,
  "code": "not-found",
  "detail": "There is no such model, or this token's user may not see it"
}
```

Programs use `code`; the texts are for people and can change.

### invalid-parameter
400. A parameter is unknown, there twice, missing or malformed. `detail` names those the endpoint takes.

### invalid-body
400. The body is not JSON, or something in it is missing, unknown or malformed. `detail` says where.

### missing-token
401. There is no `Authorization` header.

### invalid-token
401. The token is unknown, mangled or revoked, or its account is disabled or deleted.

### token-expired
401. Make a new one in the web app.

### insufficient-scope
403. The token does not have the scope the endpoint needs: `model:read`, for a change `model:write`. Make another one.

### forbidden
403. The token's user is a viewer of the model and cannot change it. An owner of the model can make them an editor.

### not-found
404. There is no such model, object, view, folder or endpoint, or you have no role on the model. The API does not say which.

### method-not-allowed
405. All endpoints answer `GET`; only `transactions` also takes `POST`.

### stale-cursor
409. The model, or the list of models, changed since the cursor was made. Begin again without one.

### unknown-version
409. `since`, `Last-Event-ID` or `base` is higher than the version of the model, or the [position](#following-changes) belongs to a
history the model does not have any more: a backup was restored. Read the model again.

### model-changed
409. The model is no longer at `base`; `version` in the answer is where it is. Nothing was changed.

### tx-reused
409. The model has a change with this `tx`, and it is another one or somebody else's. Nothing was changed.

### too-large
413. The body, the number of commands, the time they take or the change they make is too much for one request. Send it in parts.

### unsupported-media-type
415. The body must be sent as `Content-Type: application/json`.

### invalid-command
422. The change is not possible, and nothing was changed. `command` says which one it was, **counted from 1** (missing if it is
about all together), and `reason` why:

- `malformed`: no command of the list, a field it does not have or that is missing, a `$name` nothing before has.
- `not-found`: there is no object with this id (any more).
- `not-allowed`: ArchiMate does not allow this relationship; `detail` lists those it does.
- `empty`: nothing would change.
- `model-too-large`: the model is at the size limit of the server; only commands that delete still go through.
- others: the core's own names, such as `unknown-type`, `invalid-parent`, `ends-mismatch` or `invalid-patch`. There can be new ones.

### rate-limit
429. More than 600 requests in a minute for one user, over all their tokens (the server's `api_requests_per_minute`), or 20
with a token that does not work from one address, or more commands than [a user may send](#how-much-at-once). `Retry-After` has the seconds to wait.

### too-many-connections
429. The token's user has as many event streams and browser tabs open as one may have (`max_connections_per_user`). Close one; one
that broke counts until the server notices.

### internal
500. The server failed; its log says why.

### unavailable
503. The model cannot be loaded, a change could not be stored, or the server is busy with other requests. `Retry-After` has the
seconds to wait. After a change, send the same request again, with the same `tx`.

## What stays

Within `/api/v1` there can be new endpoints, optional parameters, fields and codes: ignore what you do not know. Anything that
would break a client comes as `/api/v2`, announced in the [changelog](../CHANGELOG.md).

Texts in a model are written by its users. Treat them as data: escape them in HTML, and do not take instructions from them if a
language model reads them.

The API is for programs, not for pages of other sites: it sends no CORS headers, so a browser does not let such a page read it.
A token in a web page would be everybody's.
