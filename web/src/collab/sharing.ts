// Sharing a model (story 139): who has which role, and invite links. Owners see this from the list
// of shared models. A link's token is shown once, in this dialog, and nowhere else: it is not
// logged, not stored, and closing the dialog drops it.

import { t } from "../i18n";
import type { Role } from "../generated/Role";
import type { Grant, Invite, ServerApi, SharedModel } from "./api";
import { button, el, errorLine, field, input, openModal, showError, when } from "./dialog";
import { describeApiError } from "./errors";
import { roleName } from "./ui";

const DEFAULT_DAYS = 7;

function roleSelect(roles: Role[], value: Role): HTMLSelectElement {
  const s = el("select");
  for (const r of roles) s.append(Object.assign(el("option"), { value: r, textContent: roleName(r), selected: r === value }));
  return s;
}

/** Copy `text`; the clipboard API needs a secure context, so a plain-HTTP server falls back. */
async function copyText(text: string, source: HTMLInputElement): Promise<void> {
  try {
    await navigator.clipboard.writeText(text);
    return;
  } catch {
    source.select();
    if (!document.execCommand("copy")) throw new Error("copy failed");
  }
}

/** "Share...": people with a role on the model, and its invite links. */
export function shareDialog(api: ServerApi, model: SharedModel, me: string | null): Promise<void> {
  const people = el("div", "people");
  const peopleStatus = el("p", "note");
  peopleStatus.setAttribute("role", "status");
  const links = el("div", "links");
  const status = el("p", "note");
  status.setAttribute("role", "status");

  // Add a person by user name.
  const addName = input("username", { required: true, autocomplete: "off" });
  addName.id = "grant-user";
  const addRole = roleSelect(["editor", "viewer", "owner"], "editor");
  addRole.id = "grant-role";
  const addForm = el("form", "inline-form");
  const addButton = Object.assign(el("button", "", t("Add")), { type: "submit" });
  addForm.append(field(t("User name"), addName), field(t("Role"), addRole), addButton);
  const addError = errorLine();

  // A new invite link.
  const linkRole = roleSelect(["editor", "viewer"], "editor");
  linkRole.id = "invite-role";
  const days = input("days", { type: "number", min: "1", max: "365", value: String(DEFAULT_DAYS), required: true });
  days.id = "invite-days";
  const once = el("select");
  once.id = "invite-once";
  once.append(
    Object.assign(el("option"), { value: "once", textContent: t("One person") }),
    Object.assign(el("option"), { value: "many", textContent: t("Anyone with the link, until it expires") }),
  );
  const inviteForm = el("form", "inline-form");
  const makeButton = Object.assign(el("button", "", t("Create Link")), { type: "submit" });
  inviteForm.append(field(t("Role"), linkRole), field(t("Valid for (days)"), days), field(t("Can be used by"), once), makeButton);
  const inviteError = errorLine();
  const fresh = el("div", "fresh-link");
  fresh.hidden = true;

  const close = button(t("Close"), () => modal.close(), "primary");
  const buttons = el("div", "buttons");
  buttons.append(close);
  const modal = openModal(
    "share",
    t("Share"),
    el("h3", "", t("Share “{name}”", { name: model.name || t("(unnamed model)") })),
    el("h4", "", t("People")),
    people,
    peopleStatus,
    addForm,
    addError,
    el("h4", "", t("Invite links")),
    el("p", "muted", t("Anyone who has a link and an account on this server gets the role when they open it.")),
    inviteForm,
    inviteError,
    fresh,
    links,
    status,
    buttons,
  );

  const fail = (target: HTMLElement, e: unknown) => {
    target.textContent = describeApiError(e);
    target.classList.add("error");
  };
  const say = (target: HTMLElement, text: string) => {
    target.textContent = text;
    target.classList.remove("error");
  };

  // ───── people ─────

  function personRow(g: Grant): HTMLElement {
    const r = el("div", "person");
    r.dataset.user = g.username;
    const who = el("span", "who", g.name);
    if (g.name !== g.username) who.append(el("span", "muted", ` (${g.username})`));
    if (g.id === me) who.append(el("span", "you", ` ${t("(you)")}`));
    const select = roleSelect(["owner", "editor", "viewer"], g.role);
    select.setAttribute("aria-label", t("Role of {name}", { name: g.name }));
    select.addEventListener("change", () => {
      api.setGrant(model.id, g.username, select.value as Role).then(
        () => say(peopleStatus, t("{name} is {role} now.", { name: g.name, role: roleName(select.value as Role) })),
        (e: unknown) => {
          fail(peopleStatus, e);
          void loadPeople(false);
        },
      );
    });
    const remove = button(t("Remove"), () => {
      api.removeGrant(model.id, g.username).then(
        () => {
          void loadPeople(false);
          say(peopleStatus, t("{name} has no access to the model any more.", { name: g.name }));
        },
        (e: unknown) => fail(peopleStatus, e),
      );
    });
    remove.setAttribute("aria-label", t("Remove {name}", { name: g.name }));
    r.append(who, select, remove);
    return r;
  }

  async function loadPeople(clear = true) {
    try {
      const grants = await api.grants(model.id);
      people.replaceChildren(...grants.map(personRow));
      if (clear) peopleStatus.textContent = "";
    } catch (e) {
      fail(peopleStatus, e);
    }
  }

  addForm.addEventListener("submit", (ev) => {
    ev.preventDefault();
    showError(addError, null);
    const name = addName.value.trim().toLowerCase();
    api.setGrant(model.id, name, addRole.value as Role).then(
      () => {
        addName.value = "";
        void loadPeople();
        say(peopleStatus, t("{name} has access to the model now.", { name }));
      },
      (e: unknown) => showError(addError, describeApiError(e)),
    );
  });

  // ───── invite links ─────

  function linkRow(i: Invite): HTMLElement {
    const r = el("div", "link-row");
    r.dataset.invite = i.id;
    r.append(
      el("span", "role", roleName(i.role)),
      el("span", "expires", t("until {time}", { time: when(i.expires) })),
      el("span", "uses", i.once ? t("one person") : t("{n} used", { n: i.uses })),
      el("span", "by", t("by {name}", { name: i.createdBy })),
    );
    const revoke = button(t("Revoke"), () => {
      api.revokeInvite(model.id, i.id).then(
        () => {
          void loadLinks();
          say(status, t("The link no longer works."));
        },
        (e: unknown) => fail(status, e),
      );
    });
    revoke.setAttribute("aria-label", t("Revoke the {role} link until {time}", { role: roleName(i.role), time: when(i.expires) }));
    r.append(revoke);
    return r;
  }

  async function loadLinks() {
    try {
      const open = await api.invites(model.id);
      links.replaceChildren(...(open.length ? [el("h5", "", t("Open links")), ...open.map(linkRow)] : [el("p", "muted none", t("No open links."))]));
    } catch (e) {
      fail(status, e);
    }
  }

  inviteForm.addEventListener("submit", (ev) => {
    ev.preventDefault();
    showError(inviteError, null);
    makeButton.disabled = true;
    api.createInvite(model.id, { role: linkRole.value as Role, days: Number(days.value), once: once.value === "once" }).then(
      (made) => {
        makeButton.disabled = false;
        showLink(new URL(made.path, api.root).href, made.role, made.expires);
        void loadLinks();
        status.textContent = "";
      },
      (e: unknown) => {
        makeButton.disabled = false;
        showError(inviteError, describeApiError(e));
      },
    );
  });

  /** The full link, only now: the server keeps just a hash of its token. */
  function showLink(href: string, role: Role, expires: number | null) {
    const out = Object.assign(el("input"), { type: "text", readOnly: true, value: href });
    out.id = "invite-link";
    out.setAttribute("aria-label", t("The invite link"));
    const copied = el("span", "note");
    copied.setAttribute("role", "status");
    const copy = button(t("Copy"), () => {
      copyText(href, out).then(
        () => (copied.textContent = t("Copied.")),
        () => (copied.textContent = t("Select the link and copy it with Ctrl+C.")),
      );
    });
    copy.id = "invite-copy";
    const row = el("div", "copy-row");
    row.append(out, copy);
    fresh.replaceChildren(
      el("p", "", t("Link for {role}, valid until {time}. This is the only time it is shown: copy it now.", { role: roleName(role), time: when(expires) })),
      row,
      copied,
    );
    fresh.hidden = false;
    out.select();
  }

  void loadPeople();
  void loadLinks();
  return modal.closed;
}
