// The account dialogs of the Beam server (stories 137, 138): change the own password, and for
// administrators the list of users (create, reset a password, disable, grant or revoke admin,
// export what the server has about them, delete). The server decides everything; the dialogs only ask and show its answers in words.

import { t } from "../i18n";
import { ApiError, type ServerApi, type UserAccount } from "./api";
import { button, confirmDialog, el, errorLine, field, input, openModal, showError, when } from "./dialog";
import { describeApiError } from "./errors";

/** "Change Password…": the current password, the new one twice. */
export function changePasswordDialog(api: ServerApi): Promise<void> {
  const form = el("form", "account-form");
  const current = input("current", { type: "password", autocomplete: "current-password", required: true });
  const next = input("new", { type: "password", autocomplete: "new-password", required: true, minLength: 8 });
  const repeat = input("repeat", { type: "password", autocomplete: "new-password", required: true });
  current.id = "pw-current";
  next.id = "pw-new";
  repeat.id = "pw-repeat";
  const error = errorLine();
  const done = el("p", "note", "");
  done.setAttribute("role", "status");
  const cancel = button(t("Cancel"), () => modal.close());
  const submit = Object.assign(el("button", "primary", t("Change Password")), { type: "submit" });
  const buttons = el("div", "buttons");
  buttons.append(cancel, submit);
  form.append(
    el(
      "p",
      "",
      t("Choose a password of at least 8 characters. When it is changed, your other sessions on the server end and your access tokens stop working."),
    ),
    field(t("Current password"), current),
    field(t("New password"), next),
    field(t("New password again"), repeat),
    error,
    done,
    buttons,
  );
  const modal = openModal("pw-dialog", t("Change Password"), el("h3", "", t("Change Password")), form);
  form.addEventListener("submit", (ev) => {
    ev.preventDefault();
    showError(error, null);
    if (next.value !== repeat.value) {
      showError(error, t("The two new passwords are not the same."));
      repeat.focus();
      return;
    }
    submit.disabled = true;
    api.changePassword(current.value, next.value).then(
      () => {
        for (const f of form.querySelectorAll("label.field")) f.remove();
        form.querySelector("p")?.remove();
        done.textContent = t("Your password was changed.");
        cancel.remove();
        submit.textContent = t("Close");
        submit.type = "button";
        submit.disabled = false;
        submit.addEventListener("click", () => modal.close());
        submit.focus();
      },
      (e: unknown) => {
        submit.disabled = false;
        showError(error, describeApiError(e));
        const wrong = e instanceof ApiError && e.code === "wrong-password";
        (wrong ? current : next).select();
      },
    );
  });
  current.focus();
  return modal.closed;
}

/** An administrator sets a new initial password for a user. */
function resetDialog(api: ServerApi, user: UserAccount): Promise<boolean> {
  return new Promise((resolve) => {
    let changed = false;
    const form = el("form", "account-form");
    const password = input("password", { type: "password", autocomplete: "new-password", required: true, minLength: 8 });
    password.id = "reset-password";
    const error = errorLine();
    const submit = Object.assign(el("button", "primary", t("Reset Password")), { type: "submit" });
    const buttons = el("div", "buttons");
    buttons.append(
      button(t("Cancel"), () => modal.close()),
      submit,
    );
    form.append(
      el(
        "p",
        "",
        t("{name} gets this password and is signed out everywhere; their access tokens stop working. Tell them, so they can sign in and change it.", {
          name: user.name,
        }),
      ),
      field(t("New password"), password),
      error,
      buttons,
    );
    const modal = openModal("pw-dialog", t("Reset Password"), el("h3", "", t("Reset Password for {name}", { name: user.name })), form);
    form.addEventListener("submit", (ev) => {
      ev.preventDefault();
      submit.disabled = true;
      api.resetPassword(user.id, password.value).then(
        () => {
          changed = true;
          modal.close();
        },
        (e: unknown) => {
          submit.disabled = false;
          showError(error, describeApiError(e));
        },
      );
    });
    void modal.closed.then(() => resolve(changed));
    password.focus();
  });
}

/** "Users…" (administrators): the accounts of the server. */
export function usersDialog(api: ServerApi, me: string, download: (name: string, bytes: Uint8Array) => void): Promise<void> {
  const table = el("table", "users");
  const head = el("thead");
  const headRow = el("tr");
  for (const label of [t("User name"), t("Display name"), t("Admin"), t("Last sign-in"), t("State"), ""]) {
    const th = el("th", "", label);
    th.scope = "col";
    headRow.append(th);
  }
  head.append(headRow);
  const body = el("tbody");
  table.append(head, body);
  const wrap = el("div", "table-wrap");
  wrap.append(table);
  const status = el("p", "note");
  status.setAttribute("role", "status");

  // New user.
  const form = el("form", "new-user");
  const username = input("username", { required: true, autocomplete: "off", maxLength: 64 });
  const display = input("name", { autocomplete: "off" });
  const password = input("password", { type: "password", autocomplete: "new-password", required: true, minLength: 8 });
  const admin = input("admin", { type: "checkbox" });
  username.id = "new-user-name";
  display.id = "new-user-display";
  password.id = "new-user-password";
  admin.id = "new-user-admin";
  const create = Object.assign(el("button", "", t("Create User")), { type: "submit" });
  const error = errorLine();
  const adminLabel = el("label", "opt");
  adminLabel.append(admin, el("span", "", t("Administrator")));
  const fields = el("div", "fields");
  fields.append(field(t("User name"), username), field(t("Display name"), display), field(t("Initial password"), password), adminLabel, create);
  form.append(el("h4", "", t("New user")), fields, error);

  const close = button(t("Close"), () => modal.close(), "primary");
  const buttons = el("div", "buttons");
  buttons.append(close);
  const modal = openModal(
    "users",
    t("Users"),
    el("h3", "", t("Users")),
    el("p", "", t("The accounts on this Beam server. Only administrators see this list.")),
    wrap,
    status,
    form,
    buttons,
  );

  const say = (text: string) => {
    status.textContent = text;
    status.classList.remove("error");
  };
  const fail = (e: unknown) => {
    status.textContent = describeApiError(e);
    status.classList.add("error");
  };

  async function load() {
    try {
      const users = await api.users();
      body.replaceChildren(...users.map(row));
    } catch (e) {
      fail(e);
    }
  }

  /** Run a change, then show the accounts again. */
  async function act(work: () => Promise<void>, done: string) {
    try {
      await work();
      await load();
      say(done);
    } catch (e) {
      await load();
      fail(e);
    }
  }

  function row(u: UserAccount): HTMLTableRowElement {
    const you = u.id === me;
    const tr = el("tr");
    tr.dataset.user = u.username;
    if (u.disabled) tr.classList.add("disabled");
    const cell = (...nodes: (Node | string)[]) => {
      const td = el("td");
      td.append(...nodes);
      return td;
    };
    const name = cell(u.username, you ? el("span", "you", ` ${t("(you)")}`) : "");
    const flag = input("admin", { type: "checkbox", checked: u.admin });
    flag.setAttribute("aria-label", t("{name} is an administrator", { name: u.name }));
    flag.addEventListener("change", () => {
      void act(
        async () => void (await api.updateUser(u.id, { admin: flag.checked })),
        flag.checked ? t("{name} is an administrator now.", { name: u.name }) : t("{name} is no administrator any more.", { name: u.name }),
      );
    });
    const state = el("span", u.disabled ? "state off" : "state", u.disabled ? t("Disabled") : t("Active"));
    const actions = el("td", "actions");
    if (!you) actions.append(button(t("Reset Password…"), () => void reset(u)));
    const toggle = button(
      u.disabled ? t("Enable") : t("Disable"),
      () =>
        void act(
          async () => void (await api.updateUser(u.id, { disabled: !u.disabled })),
          u.disabled ? t("{name} can sign in again.", { name: u.name }) : t("{name} is signed out and cannot sign in.", { name: u.name }),
        ),
    );
    const save = button(t("Export Data"), () => void exportData(u));
    save.title = t("Everything the server has about {name}, as a JSON file to give to them", { name: u.name });
    const del = button(t("Delete…"), () => void remove(u));
    if (you) {
      toggle.disabled = del.disabled = true;
      toggle.title = del.title = t("You cannot do this to your own account.");
    }
    actions.append(toggle, save, del);
    tr.append(name, cell(u.name), cell(flag), cell(u.lastSignIn === null ? t("never") : when(u.lastSignIn)), cell(state), actions);
    return tr;
  }

  async function reset(u: UserAccount) {
    if (await resetDialog(api, u)) say(t("{name} has a new password and is signed out everywhere.", { name: u.name }));
  }

  async function exportData(u: UserAccount) {
    try {
      const { name, bytes } = await api.exportUserData(u.id);
      download(name, bytes);
      say(t("The data of {name} was exported. The audit log has an entry for it.", { name: u.name }));
    } catch (e) {
      fail(e);
    }
  }

  async function remove(u: UserAccount) {
    const yes = await confirmDialog(
      t("Delete {name}?", { name: u.name }),
      t(
        'The account, its password and its roles are deleted. What {name} changed in shared models stays in the history, shown as "Former user #n". This cannot be undone.',
        { name: u.name },
      ),
      t("Delete User"),
    );
    if (yes) await act(() => api.deleteUser(u.id), t("{name} was deleted.", { name: u.name }));
  }

  form.addEventListener("submit", (ev) => {
    ev.preventDefault();
    showError(error, null);
    create.disabled = true;
    api.createUser({ username: username.value.trim().toLowerCase(), password: password.value, name: display.value.trim(), admin: admin.checked }).then(
      async (u) => {
        create.disabled = false;
        form.reset();
        await load();
        say(t("{name} was created. Tell them the initial password; they can change it under Change Password.", { name: u.name }));
        username.focus();
      },
      (e: unknown) => {
        create.disabled = false;
        showError(error, describeApiError(e));
      },
    );
  });

  void load();
  username.focus();
  return modal.closed;
}
