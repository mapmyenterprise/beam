// "Access Tokens…": the user's own tokens for the REST API of the server (story 65, docs/api.md).
// A token is shown once, in this dialog, and nowhere else: it is not logged, not stored, and closing
// the dialog drops it.

import { t } from "../i18n";
import type { AccessToken, ServerApi } from "./api";
import { button, copyBox, el, errorLine, field, input, openModal, showError, when } from "./dialog";
import { describeApiError } from "./errors";

const DEFAULT_DAYS = 90;

export function tokensDialog(api: ServerApi): Promise<void> {
  const name = input("name", { required: true, maxLength: 100, autocomplete: "off", placeholder: t("for example: nightly export") });
  name.id = "token-name";
  const days = input("days", { type: "number", min: "1", max: "365", value: String(DEFAULT_DAYS), required: true });
  days.id = "token-days";
  const may = el("select");
  may.id = "token-may";
  may.append(
    Object.assign(el("option"), { value: "read", textContent: t("Read models") }),
    Object.assign(el("option"), { value: "write", textContent: t("Read and change models") }),
  );
  const mayNote = el("p", "note");
  mayNote.id = "token-may-note";
  mayNote.setAttribute("role", "status");
  may.setAttribute("aria-describedby", mayNote.id);
  const explain = () => {
    mayNote.textContent =
      may.value === "write"
        ? t(
            "Whoever has this token can change every model you can edit, in your name: add, overwrite and delete. The changes are in the history under your name.",
          )
        : t("The program sees the models you can open. It cannot change anything.");
  };
  may.addEventListener("change", explain);
  explain();
  const make = Object.assign(el("button", "", t("Create Token")), { type: "submit" });
  const form = el("form", "inline-form");
  form.append(field(t("What it is for"), name, "field token-name"), field(t("Valid for (days)"), days), field(t("It may"), may), make);
  const error = errorLine();
  const fresh = el("div", "fresh-link");
  fresh.hidden = true;
  const list = el("div", "token-list");
  const status = el("p", "note");
  status.setAttribute("role", "status");
  const buttons = el("div", "buttons");
  buttons.append(button(t("Close"), () => modal.close(), "primary"));
  const modal = openModal(
    "tokens",
    t("Access tokens"),
    el("h3", "", t("Access tokens")),
    el("p", "", t("With an access token, another program works with your models through the server's REST API. Treat it like a password.")),
    form,
    mayNote,
    error,
    fresh,
    el("h4", "", t("Your tokens")),
    list,
    status,
    buttons,
  );
  /** The token `fresh` shows. */
  let shown = "";

  const say = (text: string, wrong = false) => {
    status.textContent = text;
    status.classList.toggle("error", wrong);
  };

  function row(token: AccessToken): HTMLElement {
    const r = el("div", "token-row");
    r.dataset.token = token.id;
    const over = token.expires !== null && token.expires <= Date.now();
    const time = { time: when(token.expires) };
    const state = el("span", "muted");
    state.append(
      el("span", token.writes ? "writes" : "", token.writes ? t("reads and changes") : t("only reads")),
      " · ",
      el("span", over ? "expired" : "", over ? t("expired on {time}", time) : t("valid until {time}", time)),
      ` · ${token.lastUsed === null ? t("never used") : t("last used {time}", { time: when(token.lastUsed) })}`,
    );
    const revoke = button(t("Revoke"), () => {
      revoke.disabled = true;
      api.revokeToken(token.id).then(
        () => {
          if (shown === token.id) {
            fresh.hidden = true;
            fresh.replaceChildren();
          }
          say(t("The token no longer works."));
          void load();
        },
        (e: unknown) => {
          revoke.disabled = false;
          say(describeApiError(e), true);
        },
      );
    });
    revoke.setAttribute("aria-label", t("Revoke {name}", { name: token.name }));
    r.append(el("span", "name", token.name), state, revoke);
    return r;
  }

  async function load() {
    try {
      const tokens = await api.tokens();
      list.replaceChildren(...(tokens.length ? tokens.map(row) : [el("p", "muted none", t("You have no access tokens."))]));
    } catch (e) {
      say(describeApiError(e), true);
    }
  }

  form.addEventListener("submit", (ev) => {
    ev.preventDefault();
    showError(error, null);
    make.disabled = true;
    api.createToken({ name: name.value.trim(), days: Number(days.value), writes: may.value === "write" }).then(
      (made) => {
        make.disabled = false;
        shown = made.id;
        const text = t("“{name}”, valid until {time}. This is the only time the token is shown: copy it now.", {
          name: made.name,
          time: when(made.expires),
        });
        fresh.replaceChildren(...copyBox("access-token", t("The access token"), text, made.token, t("Select the token and copy it with Ctrl+C.")));
        fresh.hidden = false;
        fresh.querySelector("input")?.select();
        name.value = "";
        // Reading only stays the default, also for the next one.
        may.value = "read";
        explain();
        say("");
        void load();
      },
      (e: unknown) => {
        make.disabled = false;
        showError(error, describeApiError(e));
      },
    );
  });

  void load();
  name.focus();
  return modal.closed;
}
