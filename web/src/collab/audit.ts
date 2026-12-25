// "Audit Log…" for administrators (story 74): who did what to accounts, access and data on this server, as
// sentences, with filters and a CSV export. The log itself has ids only; the server adds the names of today.

import { lang, t } from "../i18n";
import type { AuditEntry, AuditFilter, AuditPerson, ServerApi } from "./api";
import { button, el, field, input, openModal } from "./dialog";
import { describeApiError } from "./errors";
import { roleName } from "./ui";

/** What can be chosen under "What", and the server's events in it. */
const groups = (): [string, string[]][] => [
  [t("Sign-ins"), ["signIn", "signInFailed", "signOut"]],
  [
    t("Accounts"),
    [
      "userCreated",
      "userRenamed",
      "userDisabled",
      "userEnabled",
      "userDeleted",
      "adminGranted",
      "adminRevoked",
      "passwordChanged",
      "passwordReset",
      "userDataExported",
    ],
  ],
  [t("Roles and invite links"), ["roleChanged", "inviteCreated", "inviteRevoked", "inviteAccepted"]],
  [t("Access tokens"), ["tokenCreated", "tokenRevoked"]],
  [t("Models and downloads"), ["modelCreated", "modelDownloaded", "modelExported", "auditExported"]],
  [t("Backups"), ["backupMade", "backupFailed", "backupRestored"]],
];

const person = (p: AuditPerson | null): string => (p === null ? t("somebody") : p.former !== null ? t("Former user #{n}", { n: p.former }) : (p.name ?? p.id));

/** Who did it, for the column "Who". */
function actor(e: AuditEntry): string {
  if (e.actor) return person(e.actor);
  return e.event === "signInFailed" ? t("not signed in") : t("the server");
}

/** An entry as a sentence without its subject. */
export function describeAudit(e: AuditEntry): string {
  const d = e.detail;
  const user = person(e.user);
  const model = e.model ? e.model.name || e.model.id : "";
  const role = (r: string) => (r === "owner" || r === "editor" || r === "viewer" ? roleName(r) : t("no role"));
  switch (e.event) {
    case "signIn":
      return t("Signed in");
    case "signInFailed":
      if (d.count) return t("{n} more failed sign-ins within a minute", { n: d.count });
      return e.user ? t("Wrong password for {name}", { name: user }) : t("Sign-in with a user name that does not exist");
    case "signOut":
      return t("Signed out");
    case "passwordChanged":
      return t("Changed the own password");
    case "passwordReset":
      return t("Set a new password for {name}", { name: user });
    case "userCreated":
      return d.admin === "true" ? t("Created the administrator {name}", { name: user }) : t("Created the user {name}", { name: user });
    case "userRenamed":
      return t("Changed the display name of {name}", { name: user });
    case "userDisabled":
      return t("Disabled {name}", { name: user });
    case "userEnabled":
      return t("Enabled {name}", { name: user });
    case "userDeleted":
      return t("Deleted {name}", { name: user });
    case "adminGranted":
      return t("Made {name} an administrator", { name: user });
    case "adminRevoked":
      return t("Took administrator rights from {name}", { name: user });
    case "roleChanged":
      return t("{name} in “{model}”: {role} (before: {was})", { name: user, model, role: role(d.role), was: role(d.was) });
    case "inviteCreated":
      return t("Made an invite link to “{model}”: {role}, valid for {n} days", { model, role: role(d.role), n: d.days });
    case "inviteRevoked":
      return t("Revoked an invite link to “{model}”", { model });
    case "inviteAccepted":
      return t("Accepted an invite link to “{model}”: {role}", { model, role: role(d.role) });
    case "tokenCreated":
      return d.writes === "true"
        ? t("Made an access token that reads and changes models, valid for {n} days", { n: d.days })
        : t("Made an access token that reads models, valid for {n} days", { n: d.days });
    case "tokenRevoked":
      return t("Revoked an access token");
    case "modelCreated":
      return t("Put the model “{model}” on the server", { model });
    case "modelDownloaded":
      return t("Downloaded “{model}” (version {version})", { model, version: d.version });
    case "modelExported":
      return t("Exported “{model}” with an access token (version {version}, .{format})", { model, version: d.version, format: d.format });
    case "auditExported":
      return t("Exported this log ({n} entries)", { n: d.entries });
    case "userDataExported":
      return e.actor?.id === e.user?.id ? t("Exported the own data") : t("Exported the data of {name}", { name: user });
    case "backupMade":
      return d.unreadable
        ? t("Made the backup {name}; {n} models could not be read", { name: d.backup, n: d.unreadable })
        : t("Made the backup {name}", { name: d.backup });
    case "backupFailed":
      return t("A backup failed");
    case "backupRestored":
      return t("Restored the backup {name}", { name: d.backup });
    default:
      // A newer server than this page.
      return e.event;
  }
}

/** Midnight at the start of a date field's day, plus `days`, in the time of this computer. */
function midnight(value: string, days = 0): number | undefined {
  const [y, m, d] = value.split("-").map(Number);
  return value ? new Date(y, m - 1, d + days).getTime() : undefined;
}

export function auditDialog(api: ServerApi, download: (name: string, bytes: Uint8Array) => void): Promise<void> {
  const what = el("select");
  what.append(new Option(t("Everything"), ""), ...groups().map(([label, events]) => new Option(label, events.join(","))));
  const who = el("select");
  const model = el("select");
  const from = input("from", { type: "date" });
  const to = input("to", { type: "date" });
  const filters = el("div", "inline-form");
  filters.append(field(t("What"), what), field(t("User"), who), field(t("Model"), model), field(t("From"), from), field(t("Until"), to));

  const table = el("table");
  const head = el("tr");
  for (const label of [t("Time"), t("Who"), t("What happened")]) {
    const th = el("th", "", label);
    th.scope = "col";
    head.append(th);
  }
  const body = el("tbody");
  const thead = el("thead");
  thead.append(head);
  table.append(thead, body);
  const wrap = el("div", "table-wrap");
  // Can be scrolled with the keyboard.
  wrap.tabIndex = 0;
  wrap.setAttribute("role", "region");
  wrap.setAttribute("aria-label", t("Audit Log"));
  wrap.append(table);
  const status = el("p", "note");
  status.setAttribute("role", "status");
  const intro = el("p", "", t("Who did what to accounts, access and data on this server. Only administrators see it, and nobody can change it."));

  const older = button(t("Show Older Entries"), () => void load(false));
  const save = button(t("Export as CSV"), () => void exportCsv());
  save.title = t("The entries the filters above choose, as a table");
  const close = button(t("Close"), () => modal.close(), "primary");
  const buttons = el("div", "buttons");
  buttons.append(older, save, close);
  const modal = openModal("audit", t("Audit Log"), el("h3", "", t("Audit Log")), intro, filters, wrap, status, buttons);

  const filter = (): AuditFilter => ({
    event: what.value || undefined,
    user: who.value || undefined,
    model: model.value || undefined,
    from: midnight(from.value),
    to: midnight(to.value, 1),
  });

  /** People and models to choose from: those there are, and those met in the log (deleted accounts). */
  const choices = (select: HTMLSelectElement, all: string) => {
    const known = new Set<string>();
    select.append(new Option(all, ""));
    return (id: string, name: string) => {
      if (known.has(id)) return;
      known.add(id);
      select.append(new Option(name, id));
    };
  };
  const addPerson = choices(who, t("Everyone"));
  const addModel = choices(model, t("All models"));

  const fail = (e: unknown) => {
    status.textContent = describeApiError(e);
    status.classList.add("error");
  };
  const say = (text: string) => {
    status.textContent = text;
    status.classList.remove("error");
  };

  let next: number | null = null;
  /** The last request: an answer that comes later than the one to a newer choice is dropped. */
  let asked = 0;

  async function load(fresh: boolean) {
    const mine = ++asked;
    older.disabled = true;
    try {
      const page = await api.audit(filter(), fresh ? null : next);
      if (mine !== asked) return;
      next = page.next;
      const rows = page.entries.map(row);
      if (fresh) body.replaceChildren(...rows);
      else body.append(...rows);
      for (const e of page.entries) {
        for (const p of [e.actor, e.user]) if (p) addPerson(p.id, person(p));
      }
      say(
        body.childElementCount === 0
          ? t("There is nothing in the log for this choice.")
          : next === null
            ? t("{n} entries. Entries are kept for {days} days.", { n: body.childElementCount, days: page.keepDays })
            : t("The newest {n} entries.", { n: body.childElementCount }),
      );
    } catch (e) {
      if (mine === asked) fail(e);
    }
    if (mine === asked) older.disabled = next === null;
  }

  function row(e: AuditEntry): HTMLTableRowElement {
    const tr = el("tr");
    tr.dataset.event = e.event;
    const time = el("td", "time", new Date(e.time).toLocaleString(lang, { dateStyle: "short", timeStyle: "medium" }));
    tr.append(time, el("td", "who", actor(e)), el("td", "what", describeAudit(e)));
    if (e.event === "signInFailed" || e.event === "backupFailed") tr.classList.add("bad");
    return tr;
  }

  async function exportCsv() {
    save.disabled = true;
    try {
      const { bytes, more } = await api.exportAudit(filter());
      download(`beam-audit-log-${new Date().toISOString().slice(0, 10)}.csv`, bytes);
      say(more ? t("The file has the newest 100,000 entries. Choose a shorter time for the older ones.") : t("Exported."));
    } catch (e) {
      fail(e);
    }
    save.disabled = false;
  }

  for (const f of [what, who, model, from, to]) f.addEventListener("change", () => void load(true));
  void Promise.all([api.users(), api.models()]).then(([users, models]) => {
    for (const u of users) addPerson(u.id, u.name);
    for (const m of models) addModel(m.id, m.name || t("(unnamed model)"));
  }, fail);
  void load(true);
  what.focus();
  return modal.closed;
}
