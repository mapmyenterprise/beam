// The header pieces of collaboration (backlogs 19.3, 19.5): the connection state of a shared model
// (a dot and a word next to Save, "Retry now" while offline), the avatars of the people on the
// model, the account menu (shared models, sign in and out), and the notices when a change of this
// user was discarded or refused. They are added to the header by code, so index.html stays as it is
// for the local editor.

import { t } from "../i18n";
import type { Peer } from "../generated/Peer";
import type { Role } from "../generated/Role";
import type { StatusView } from "./status";
import "./collab.css";

/** Up to two initials for an avatar ("Anna Berg" → "AB", "anna" → "A"). */
export function initials(name: string): string {
  const words = name
    .trim()
    .split(/[\s._@-]+/)
    .filter(Boolean);
  if (words.length === 0) return "?";
  const letters = words.length === 1 ? [words[0][0]] : [words[0][0], words[words.length - 1][0]];
  return letters.join("").toUpperCase();
}

export const roleName = (role: Role) => (role === "owner" ? t("Owner") : role === "editor" ? t("Editor") : t("Viewer"));

function span(className: string, id?: string): HTMLSpanElement {
  const s = document.createElement("span");
  s.className = className;
  if (id) s.id = id;
  return s;
}

/** The connection state of a shared model, next to the Save button. */
export class StatusBadge {
  readonly el = span("sync-status", "sync-status");
  #dot = span("dot");
  #text = span("text");
  #retry = document.createElement("button");

  constructor(after: Element, retry: () => void) {
    this.#retry.className = "link retry";
    this.#retry.textContent = t("Retry now");
    this.#retry.addEventListener("click", retry);
    this.el.append(this.#dot, this.#text, this.#retry);
    this.el.setAttribute("role", "status");
    this.el.hidden = true;
    after.after(this.el);
  }

  show(view: StatusView | null) {
    this.el.hidden = view === null;
    if (!view) return;
    this.el.dataset.tone = view.tone;
    this.#text.textContent = view.text;
    this.el.title = view.title;
    this.#retry.hidden = !view.retry;
  }
}

/** One avatar per person on the model; this user first. A click on someone goes to their view. */
export class Avatars {
  readonly el = span("avatars", "avatars");

  constructor(before: Element) {
    this.el.hidden = true;
    before.before(this.el);
  }

  show(people: { peer: Peer; you: boolean; views: string[] }[], viewName: (id: string) => string | null, goTo: (view: string) => void) {
    this.el.hidden = people.length === 0;
    this.el.replaceChildren(
      ...people.map(({ peer, you, views }) => {
        const a = document.createElement("button");
        a.className = you ? "avatar you" : "avatar";
        a.dataset.user = peer.user;
        a.style.setProperty("--peer", peer.color);
        a.textContent = initials(peer.name);
        const names = views.map((v) => viewName(v)).filter((n): n is string => !!n);
        const where = names.length ? " — " + t("on {views}", { views: names.map((n) => `'${n}'`).join(", ") }) : "";
        a.title = `${you ? t("{name} (you)", { name: peer.name }) : peer.name}, ${roleName(peer.role)}${where}`;
        a.setAttribute("aria-label", a.title);
        if (!you && views.length) a.addEventListener("click", () => goTo(views[0]));
        else a.tabIndex = -1;
        return a;
      }),
    );
  }
}

/** Notices about changes of this user that did not make it (and other news of a shared model). */
export class Notices {
  readonly el = document.createElement("div");
  #timeout: number;

  constructor(timeout = 12_000) {
    this.#timeout = timeout;
    this.el.className = "notices";
    this.el.id = "notices";
    this.el.setAttribute("aria-live", "polite");
    document.body.appendChild(this.el);
  }

  /** Show `text` for a while; `warn` for a change that was lost. With something to do about it, it stays until it is closed. */
  show(text: string, kind: "warn" | "info" = "warn", action?: { label: string; run: () => void }): HTMLElement {
    const n = document.createElement("div");
    n.className = `notice ${kind}`;
    n.setAttribute("role", kind === "warn" ? "alert" : "status");
    const body = span("body");
    body.textContent = text;
    if (action) {
      const act = document.createElement("button");
      act.className = "link";
      act.textContent = action.label;
      act.addEventListener("click", action.run);
      body.append(" ", act);
      n.dataset.stays = "";
    }
    const close = document.createElement("button");
    close.className = "close";
    close.textContent = "×";
    close.title = t("Close");
    close.setAttribute("aria-label", t("Close"));
    close.addEventListener("click", () => n.remove());
    n.append(body, close);
    // Below the header, which has more than one row in a narrow window (bug 150).
    const header = document.querySelector("header");
    if (header) this.el.style.top = `${header.getBoundingClientRect().bottom + 8}px`;
    this.el.appendChild(n);
    // At most five at a time: the oldest go first.
    while (this.el.children.length > 5) (this.el.querySelector(":scope > :not([data-stays])") ?? this.el.firstElementChild)?.remove();
    if (!action) window.setTimeout(() => n.remove(), this.#timeout);
    return n;
  }
}

/** The account button: who is signed in, with the menu of the server's things. */
export class AccountButton {
  readonly el = document.createElement("button");

  constructor(before: Element, open: (button: HTMLElement) => void) {
    this.el.id = "account-menu";
    this.el.className = "account";
    this.el.setAttribute("aria-haspopup", "menu");
    this.el.hidden = true;
    this.el.addEventListener("click", () => open(this.el));
    before.before(this.el);
  }

  show(name: string | null) {
    this.el.hidden = false;
    this.el.textContent = name ? `${name} ▾` : t("Sign In");
    this.el.title = name ? t("Signed in to the Beam server as {name}", { name }) : t("Sign in to the Beam server to work on shared models");
  }
}
