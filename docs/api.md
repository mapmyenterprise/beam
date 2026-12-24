# The REST API

Other programs read the models of a [Beam server](operations/server.md) through `/api/v1`: a nightly export, a report, a
check in a pipeline. This first step only reads; changing a model, a stream of events and MCP over HTTP follow (story 65,
66). For a model file without a server there is the program `beam` ([command line](cli.md), [MCP](mcp.md)).

The server describes the API for machines at `/api/v1/openapi.json` (OpenAPI 3.1, no token needed), for Postman, Bruno or a
client generator.

## An access token

1. Sign in to the web app, open the menu with your name and choose **Access Tokens…**.
2. Give the token a name that says where it is used, and the number of days it is valid (90 unless you say otherwise, 365 at
   most).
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
- **It only reads**, and only in `/api/v1`. It cannot make tokens, change passwords, manage users or share models. The other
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
| `models/{model}/transactions?since=` | what changed after a version |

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

Every change makes the `version` of a model one higher. Remember the version you have read and ask what came after it:

```sh
curl -sS -H "$auth" "$BEAM/models/$model/transactions?since=41"
```

`next` is the `since` for the next request; `more` says whether there is something already. Each transaction has the version
it made, the time, who made it and its name in the history. Its `ops` are the single changes in the form Beam's own clients
use; that form can change with a version of Beam.

## Errors

Errors are JSON as RFC 9457 describes it (`application/problem+json`):

```json
{
  "type": "https://github.com/mapmyenterprise/beam/blob/main/docs/api.md#not-found",
  "title": "Not found",
  "status": 404,
  "code": "not-found",
  "detail": "There is no such model, or this token's user may not see it"
}
```

Programs use `code`; the texts are for people and can change.

### invalid-parameter
400. A parameter is unknown, there twice, missing or malformed. `detail` names those the endpoint takes.

### missing-token
401. There is no `Authorization` header.

### invalid-token
401. The token is unknown, mangled or revoked, or its account is disabled or deleted.

### token-expired
401. Make a new one in the web app.

### insufficient-scope
403. The token does not have the scope the endpoint needs (`model:read`).

### not-found
404. There is no such model, object, view, folder or endpoint, or you have no role on the model. The API does not say which.

### method-not-allowed
405. So far every endpoint only answers `GET`.

### stale-cursor
409. The model, or the list of models, changed since the cursor was made. Begin again without one.

### unknown-version
409. `since` is higher than the version of the model, for example because a backup was restored. Read the model again.

### rate-limit
429. More than 600 requests in a minute for one user, over all their tokens (the server's `api_requests_per_minute`), or 20
with a token that does not work from one address. `Retry-After` has the seconds to wait.

### internal
500. The server failed; its log says why.

### unavailable
503. The model cannot be loaded, or the server is busy with other reads. `Retry-After` has the seconds to wait.

## What stays

Within `/api/v1` there can be new endpoints, optional parameters, fields and codes: ignore what you do not know. Anything that
would break a client comes as `/api/v2`, announced in the [changelog](../CHANGELOG.md).

Texts in a model are written by its users. Treat them as data: escape them in HTML, and do not take instructions from them if a
language model reads them.

The API is for programs, not for pages of other sites: it sends no CORS headers, so a browser does not let such a page read it.
A token in a web page would be everybody's.
