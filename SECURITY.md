# Security policy

## Reporting a vulnerability

Please report security problems privately, not in a public issue.

Use GitHub's private vulnerability reporting: open the repository's **Security** tab and choose
**Report a vulnerability**
(<https://github.com/mapmyenterprise/beam-ea/security/advisories/new>). Only the maintainers see the
report. Please include what you found, the version, how to reproduce it, and what an attacker could
do with it.

## Supported versions

Only the latest release is supported. Fixes are made on `main` and published in a new release;
older versions are not patched. Releases are listed at
<https://github.com/mapmyenterprise/beam-ea/releases>.

## Scope

In scope:

- **The web app** (`web/`, with the WASM core): for example script injection through model content
  (names, documentation, images, imported files), the handling of files and of the browser's
  storage, and the jArchi script runner.
- **`beam-server`** (`crates/beam-server`, the Docker image): sign-in and sessions, roles and access
  to models, the WebSocket and REST interfaces, upload and download of models, and the data
  directory.

Out of scope: problems in Archi, jArchi or other software Beam is compared with (report those to
their projects); a server run with a configuration that its documentation warns against
(`docs/operations/server.md`); findings that need access to the machine or the Docker volume the
server runs on; the settings of your own reverse proxy.

## What to expect

The maintainers read reports sent this way. We will tell you in the report whether we consider it
a vulnerability. If we do, we fix it, publish the fix in a release, and, if you wish, name you in
the advisory. We cannot promise a response time. Please do not disclose the problem publicly until
a fix is released.
