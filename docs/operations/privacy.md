# Personal data on a Beam server

For whoever runs a server: what it stores about people, where, for how long, and what to do when somebody asks for
their data or wants it deleted. This describes the program. It is no legal advice: what you have to tell your
users and which periods are right for you, you decide.

**One thing leaves the server because a user wants it:** whoever connects a language model ([`mcp.md`](../mcp.md)) sends contents of the
models they can open to its provider, with everything people wrote into them. That is between your users and the provider;
Beam cannot limit it to parts of a model. `mcp = false` switches the endpoint off.

Beam sends nothing to its makers or to anybody else: no telemetry, no mail, nothing loaded from other servers. The
address of the server is the only one the web app talks to.

## What is stored, where, how long

**The rule:** the name of a person is in one place only, the table of users. Everything else (history, audit log,
roles, the server's log) has an id like `u-3f9a…`, which means nothing without that table.

| What | Where | How long |
|---|---|---|
| User name, display name, administrator or not, created, last sign-in, password as an argon2id hash | `beam.db`, table `users` | until the account is deleted |
| Roles on models | `grants`, by id | until taken away; with the account |
| Access tokens: name, scopes, created, expires, last use to the hour, a hash of the token | `tokens`, by id | until revoked; with the account or a new password |
| Invite links: role, created, expires, uses, a hash of the token, who made it | `invites`, by id | until revoked; with the account of who made it |
| Who put a model on the server | `models`, by id | as long as the model |
| History: who changed what and when, with the label of the change | `transactions`, by id | as long as the model |
| Audit log: sign-ins, accounts, access, downloads ([what exactly](server.md#audit-log)) | `audit`, by id; no addresses, nothing anybody typed | 365 days (`audit_keep_days`, 30 to 3650) |
| Former users: id and number | `former_users` | stays, so that the number is always the same |
| Requests that changed a model over the API or MCP: a hash and the ids of what they made | in the history | as long as the model |
| Who is signed in; how often a password was wrong in the last minute, by user name and address | memory only | until the server restarts, at the latest |
| Changes a language model proposed and nobody committed yet, by id | memory only | an hour; until the next proposal of anybody after that, or the restart |
| Presence: name, colour, pointer, selection, open view | memory only, sent to whoever has the same model open | until the tab is closed |
| The server's own log: ids and, for sign-ins, **addresses**; no names | standard output | **you decide**: "The logs" below |
| Backups: all of the above that is in `beam.db` | `backup_dir` and your copies | 30 days and 12 months (`backup_keep_daily`, `backup_keep_monthly`) |
| Litestream, if you use it: the same | its target | 7 days (`deploy/litestream.yml`) |
| Copies made before an upgrade or a restore: `beam.db.v…bak`, `before-restore-…` | the data folder | **until you delete them**, see below |

**What people write into a model** (names of elements, documentation, properties, images, the name of the model, the label a
program gives its change) can name people, too. Beam cannot know that. It is content of the model: in its history,
in every backup, in the `.archimate` files that were downloaded. Beam itself writes no author into an `.archimate` file.

**In the browser:** one cookie, for the session (`__Host-beam`, gone with the sign-out and after 12 hours at most), and in the
browser's own storage settings of the page, and the models and releases kept in that browser. No names of accounts are kept there.

**Who sees a name:** everyone with a role on a model sees the display names of those who changed it or have it open;
its owners see user names and roles; administrators see all accounts and the audit log. Metrics have no names and no ids.

## Somebody wants to know what is stored about them

They can take it themselves: account menu ▸ **Export My Data**. For somebody who cannot sign in, an administrator
does it: **Users…** ▸ **Export Data**. Both give the same JSON file, and both are in the audit log.

It has the account, roles, models they put there, invite links, access tokens, every change they made, and the entries of
the audit log about them. It leaves out:

- **What a change changed.** The file has model, version, time, kind and label of each. The content belongs to
  the model, on which others worked, too; whoever has a role can download the model itself.
- **The name of a model they can no longer open,** and the labels of their changes in it: both can say what is in it.
- **Who else did something,** for example which administrator set a new password: only that somebody else did.
- **Password and tokens,** not even as hashes: with the file somebody could try to guess the password.

What is not in the file, because the program cannot collect it: your log files, backups (they have older states of the
same), and what others wrote about the person into models.

## Somebody wants to be deleted

**Users…** ▸ **Delete…**, by an administrator. At once and for good:

- Name, user name, password, roles, access tokens and the invite links they made are gone, also from the free space of the
  database file. They are signed out everywhere.
- The history and the audit log stay whole. For everybody and everywhere the person is "Former user #n" from now on, the first
  one deleted #1. The number never changes and is never given again.

Then check what Beam cannot delete by itself:

1. **Backups** keep the account until they are deleted, up to a year with the defaults. Beam changes no backup: each has a hash
   that shows whether somebody did. Restoring one deletes the account again (below). If a year is too long, add
   `BEAM_BACKUP_KEEP_MONTHLY: 0` to `environment:` in `docker-compose.yml`: then 30 days have a backup each and older ones are deleted with the next good one. Your
   copies elsewhere need a period of their own; with an object lock it cannot be shorter than the lock.
2. **Old copies in the data folder.** Delete those older than 30 days:

   ```sh
   docker run --rm -v beam_beam-data:/data debian:stable-slim find /data -maxdepth 1 \
     \( -name 'beam.db.v*.bak' -o -name 'before-restore-*' \) -mtime +30 -exec rm -r {} +
   ```

3. **Files somebody took out:** CSV exports of the audit log (they have the names of that day), files of "Export Data".
4. **Models**, if the person is named in them: look with the search. An old name stays in the
   history of the model, and a whole model cannot be deleted from the server yet (story 194).

With the file store (`store = "file"`) the same holds for `store.json` and the copies you make of the folder. The file system can
keep freed blocks readable for a while, as after any deletion; that also goes for a disk under SQLite.

### After a restore

A backup has the accounts of its day, also those deleted since. **`restore` deletes them again**, with the same numbers, and
says so. It learns who from the database it replaces and from the newest backup in the same folder. So:

- **The volume with the database was lost:** only deletions since the newest backup are unknown, at most a day.
  `restore` warns (`CAN BE BACK`). Look through your requests of that day and delete these accounts again.
- **You bring back one copy from elsewhere:** bring the newest one along and put it into the same folder.
- **Somebody was deleted by mistake:** `restore … --with-deleted-users` brings back everybody who was deleted since that backup.
  Delete the others again by hand.
- **Litestream, or a folder copied by hand:** nothing is deleted again. The latest state has all deletions; after going back to an
  earlier moment (`-timestamp`), delete again by hand who was deleted since.

## The logs

Beam writes its log to standard output and keeps none itself. The lines `signed in`, `sign-in failed`, `password change
refused` and `password check refused` have the client's address. Caddy, which `docker-compose.yml` can start, writes no access log, but its
error messages can have addresses, too. Beam's own requirement is **30 days at most** for these.

- **`docker-compose.yml` limits the size only** (3 files of 10 MB for each service), because Docker's own log files know no age.
  On a quiet server that can be more than 30 days.
- **On Linux with systemd, let the journal keep them.** `deploy/journald.compose.yml` sends the logs there; the journal deletes by age:

  ```sh
  printf '[Journal]\nMaxRetentionSec=29day\nMaxFileSec=1day\n' | sudo tee /etc/systemd/journald.conf.d/retention.conf
  sudo systemctl restart systemd-journald
  docker compose -f docker-compose.yml -f deploy/journald.compose.yml up -d
  ```

  (`sudo mkdir -p /etc/systemd/journald.conf.d` first, if it is missing.) This holds for the whole journal of the machine. Both `-f`
  belong in every later command, or into `COMPOSE_FILE`. `docker compose logs` works as before.
- **If you collect logs elsewhere** (Loki, a cloud service), set 30 days there.
- An entry the audit log could not take is in the server's log as `NOT IN THE AUDIT LOG`, with ids.

The proxy in front of Beam, if it is not this Caddy, has a log of its own; so has the network of your provider.

## In short, for your own records

| Question | Answer |
|---|---|
| Whose data | people with an account; whoever tries to sign in (address, in the server's log) |
| What for | to let people work on models together, to show who changed what, to find misuse |
| Who gets it | nobody, unless you send backups, replicas or logs to a service, or a user connects a language model |
| Protection | [`threat-model.md`](../architecture/threat-model.md); **backups are not encrypted** ([`server.md`](server.md#copies-elsewhere)) |
| Settings about time | `audit_keep_days`, `backup_keep_daily`, `backup_keep_monthly`, `session_absolute_hours`; Litestream's `retention`; the age of your logs |
