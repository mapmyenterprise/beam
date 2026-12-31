// The sign-in page and the list of shared models (backlog 19.3): sign in to the Beam server with a
// user name and password (accounts are made by an admin, story 71), then open a shared model, upload
// an .archimate file as a new one, download a model's current file, or share the model open in this
// window.

import { t } from "../i18n";
import { pickFiles } from "../exchange";
import { ApiError, type Account, type ServerApi, type SharedModel } from "./api";
import { when } from "./dialog";
import { shareDialog } from "./sharing";
import { tellRepairs } from "../repaired-ids";
import { describeApiError } from "./errors";
import { roleName } from "./ui";

function field(label: string, input: HTMLInputElement): HTMLLabelElement {
  const l = document.createElement("label");
  l.className = "field";
  const s = document.createElement("span");
  s.textContent = label;
  l.append(s, input);
  return l;
}

/**
 * The sign-in page; resolves to the account, or `null` when the user chose `leave` instead
 * (working without the server). `why` explains why it is shown.
 */
export function loginPage(api: ServerApi, why: string | null, leave: string): Promise<Account | null> {
  return new Promise((resolve) => {
    const page = document.createElement("dialog");
    page.className = "login-page";
    const card = document.createElement("form");
    card.className = "login-card";
    const h = document.createElement("h2");
    h.textContent = t("Sign in to Beam EA");
    const intro = document.createElement("p");
    intro.className = "muted";
    intro.textContent = why ?? t("Shared models live on this Beam server. Sign in with the account your administrator gave you.");
    const user = Object.assign(document.createElement("input"), { name: "username", autocomplete: "username", required: true });
    user.id = "login-user";
    const password = Object.assign(document.createElement("input"), { name: "password", type: "password", autocomplete: "current-password", required: true });
    password.id = "login-password";
    const error = document.createElement("p");
    error.className = "error";
    error.setAttribute("role", "alert");
    error.hidden = true;
    const buttons = document.createElement("div");
    buttons.className = "buttons";
    const away = Object.assign(document.createElement("button"), { type: "button", textContent: leave });
    away.className = "link";
    const submit = Object.assign(document.createElement("button"), { type: "submit", textContent: t("Sign In") });
    submit.className = "primary";
    submit.id = "login-submit";
    buttons.append(away, submit);
    card.append(h, intro, field(t("User name"), user), field(t("Password"), password), error, buttons);
    page.appendChild(card);
    const done = (account: Account | null) => {
      page.close();
      page.remove();
      resolve(account);
    };
    away.addEventListener("click", () => done(null));
    // Esc would close the page without an answer: it means "leave" here too.
    page.addEventListener("cancel", (ev) => {
      ev.preventDefault();
      done(null);
    });
    card.addEventListener("submit", (ev) => {
      ev.preventDefault();
      submit.disabled = true;
      error.hidden = true;
      api.login(user.value.trim(), password.value).then(
        (account) => done(account),
        (e: unknown) => {
          submit.disabled = false;
          error.hidden = false;
          error.textContent = e instanceof ApiError && e.kind === "unauthorized" ? t("The user name or password is wrong.") : describeApiError(e);
          password.select();
        },
      );
    });
    document.body.appendChild(page);
    page.showModal();
    user.focus();
  });
}

export interface SharedModelsHost {
  api: ServerApi;
  /** The signed-in user's id (marks them in the Share dialog). */
  me: string | null;
  /** The shared model open in this window, if any. */
  current: string | null;
  /** The model open in this window as a file and its name, to share it; `null` when none is open. */
  openFile(): { name: string; bytes: Uint8Array } | null;
  /** Go to a shared model. */
  open(id: string): void;
  download(name: string, bytes: Uint8Array): void;
}

/** The list of shared models on the server, with Open, Download, Upload and Share. */
export function sharedModelsDialog(host: SharedModelsHost): Promise<void> {
  return new Promise((resolve) => {
    const dlg = document.createElement("dialog");
    dlg.className = "app-dialog shared-models";
    const h = document.createElement("h3");
    h.textContent = t("Shared Models");
    const intro = document.createElement("p");
    intro.textContent = t("Models on this Beam server you have access to. Everyone who opens one works on the same model at the same time.");
    const list = document.createElement("div");
    list.className = "model-list";
    const status = document.createElement("p");
    status.className = "note";
    status.setAttribute("role", "status");
    const buttons = document.createElement("div");
    buttons.className = "buttons";
    const upload = Object.assign(document.createElement("button"), { type: "button", textContent: t("Upload .archimate…") });
    upload.dataset.action = "upload";
    upload.title = t("Upload an .archimate file as a new shared model");
    const share = Object.assign(document.createElement("button"), { type: "button", textContent: t("Share Open Model") });
    share.dataset.action = "share";
    share.title = t("Put the model open in this window on the server as a new shared model");
    share.disabled = host.current !== null || host.openFile() === null;
    const close = Object.assign(document.createElement("button"), { type: "button", textContent: t("Close") });
    close.className = "primary";
    buttons.append(upload, share, close);
    dlg.append(h, intro, list, status, buttons);

    const finish = () => {
      dlg.close();
      dlg.remove();
      resolve();
    };
    close.addEventListener("click", finish);
    dlg.addEventListener("close", () => {
      dlg.remove();
      resolve();
    });

    const busy = async (text: string, work: () => Promise<void>) => {
      status.textContent = text;
      status.classList.remove("error");
      for (const b of dlg.querySelectorAll("button")) b.disabled = true;
      try {
        await work();
        status.textContent = "";
      } catch (e) {
        status.textContent = describeApiError(e);
        status.classList.add("error");
      } finally {
        for (const b of dlg.querySelectorAll("button")) b.disabled = false;
        share.disabled = host.current !== null || host.openFile() === null;
      }
    };

    const row = (m: SharedModel) => {
      const r = document.createElement("div");
      r.className = "model-row";
      r.dataset.id = m.id;
      if (m.id === host.current) r.classList.add("current");
      const name = Object.assign(document.createElement("button"), { type: "button", textContent: m.name || t("(unnamed model)") });
      name.className = "link name";
      name.title = m.id === host.current ? t("Open in this window") : t("Open this shared model");
      name.addEventListener("click", () => {
        finish();
        host.open(m.id);
      });
      const role = document.createElement("span");
      role.className = "role";
      role.textContent = m.role ? roleName(m.role) : "";
      const changed = document.createElement("span");
      changed.className = "created";
      changed.textContent = when(m.created);
      changed.title = t("Put on the server");
      const download = Object.assign(document.createElement("button"), { type: "button", textContent: t("Download") });
      download.title = t("Download the current .archimate file of this model");
      download.addEventListener(
        "click",
        () =>
          void busy(t("Downloading…"), async () => {
            const file = await host.api.download(m.id);
            host.download(file.name ?? `${m.name || "model"}.archimate`, file.bytes);
          }),
      );
      const actions = document.createElement("span");
      actions.className = "row-actions";
      actions.append(download);
      if (m.role === "owner") {
        const sharing = Object.assign(document.createElement("button"), { type: "button", textContent: t("Share…") });
        sharing.dataset.action = "share-model";
        sharing.title = t("Who may open this model, and invite links");
        sharing.setAttribute("aria-label", t("Share {name}", { name: m.name || t("(unnamed model)") }));
        sharing.addEventListener("click", () => void shareDialog(host.api, m, host.me));
        actions.append(sharing);
      }
      r.append(name, role, changed, actions);
      return r;
    };

    const load = () =>
      busy(t("Loading…"), async () => {
        const models = await host.api.models();
        list.replaceChildren(...models.map(row));
        if (models.length === 0) {
          const empty = document.createElement("p");
          empty.className = "muted";
          empty.textContent = t("No shared models yet. Upload an .archimate file or share the open model.");
          list.appendChild(empty);
        }
      });

    const add = (bytes: Uint8Array, name?: string) =>
      busy(t("Uploading…"), async () => {
        const m = await host.api.upload(bytes, name);
        finish();
        await tellRepairs(m.repaired ?? [], false);
        host.open(m.id);
      });

    upload.addEventListener("click", () => {
      void pickFiles(".archimate,.xml").then(async ([file]) => {
        if (file) await add(new Uint8Array(await file.arrayBuffer()));
      });
    });
    share.addEventListener("click", () => {
      const file = host.openFile();
      if (file) void add(file.bytes, file.name);
    });

    document.body.appendChild(dlg);
    dlg.showModal();
    void load();
  });
}
