// What administrators should know about the server (story 170): backups that fall behind, and an audit log
// with a gap. A notice says so when an administrator opens Beam or comes back to it; "Server Status…" in the
// account menu says it again with the reason and what to do.

import { t } from "../i18n";
import type { ServerApi, ServerStatus } from "./api";
import { button, el, openModal, when } from "./dialog";
import { describeApiError } from "./errors";
import type { Notices } from "./ui";

const GUIDE = "https://github.com/mapmyenterprise/beam-ea/blob/main/docs/operations/server.md#backup-and-restore";

/** One line about what is wrong; `null` when nothing is. */
export function describeWarning(s: ServerStatus): string | null {
  const last = s.backup.lastGood === null ? t("There is no good backup yet.") : t("The last good backup is from {time}.", { time: when(s.backup.lastGood) });
  switch (s.backup.warning) {
    case "failed":
      return `${t("The last backup of this server failed.")} ${last}`;
    case "old":
      return `${t("The backups of this server are behind.")} ${last}`;
    case "unreadable":
      return t("The last backup of this server is not complete: a model could not be read.");
  }
  return s.auditLost === null ? null : t("The audit log has a gap: an entry could not be written.");
}

/** "Server Status…": how the backups and the audit log are doing, and what to do. */
export function statusDialog(api: ServerApi): Promise<void> {
  const content = el("div");
  const status = el("p", "note", t("Loading…"));
  status.setAttribute("role", "status");
  const buttons = el("div", "buttons");
  buttons.append(button(t("Close"), () => modal.close(), "primary"));
  const modal = openModal("server-status", t("Server Status"), el("h3", "", t("Server Status")), content, status, buttons);
  api.status().then(
    (s) => {
      status.textContent = "";
      content.append(...backups(s.backup), ...auditLog(s));
    },
    (e: unknown) => {
      status.textContent = describeApiError(e);
      status.classList.add("error");
    },
  );
  return modal.closed;
}

function state(bad: boolean, text: string): HTMLParagraphElement {
  return el("p", bad ? "state bad" : "state", text);
}

function backups(b: ServerStatus["backup"]): Node[] {
  const out: Node[] = [el("h4", "", t("Backups"))];
  if (!b.configured) {
    out.push(state(false, t("This server makes no backups of its own. The guide for operators says how to turn them on (backup_dir).")), guide());
    return out;
  }
  const last = b.lastGood === null ? t("There is no good backup yet.") : t("The last good backup is from {time}.", { time: when(b.lastGood) });
  out.push(state(b.warning === "old" || (b.warning !== null && b.lastGood === null), last));
  if (b.failure) {
    out.push(state(true, t("The attempt at {time} failed. The next one is an hour later. The reason:", { time: when(b.failure.time) })));
    out.push(el("pre", "reason", b.failure.message));
  }
  if (b.unreadable.length) {
    out.push(
      state(true, t("These models could not be read for it: {names}. Older backups are kept until all can be read again.", { names: b.unreadable.join(", ") })),
    );
  }
  if (b.warning === null) return out;
  const steps = el("ul");
  if (b.failure) steps.append(el("li", "", t("Remove the reason. Often the disk is full, or the folder for the backups is not there or cannot be written.")));
  if (b.unreadable.length) steps.append(el("li", "", t("Open the models named here. For one that does not open, the last good copy is in an older backup.")));
  const byHand = el("li", "", t("Then make a backup by hand, on the machine of the server, and see whether it works:"));
  byHand.append(el("pre", "", "docker compose exec beam /app/beam-server backup"));
  steps.append(byHand);
  out.push(el("h5", "", t("What to do")), steps, guide());
  return out;
}

function auditLog(s: ServerStatus): Node[] {
  const bad = s.auditLost !== null;
  const text = bad
    ? t(
        "An entry could not be written, the last time on {time}; most likely the disk is full. It is in the server's own log instead, under NOT IN THE AUDIT LOG. This is shown until the server starts again.",
        { time: when(s.auditLost) },
      )
    : t("Every entry since the start of the server was written.");
  return [el("h4", "", t("Audit log")), state(bad, text)];
}

function guide(): HTMLParagraphElement {
  const link = Object.assign(el("a", "", t("The guide for operators")), { href: GUIDE, target: "_blank", rel: "noopener noreferrer" });
  const p = el("p");
  p.append(link);
  return p;
}

const HOUR = 60 * 60 * 1000;

/** Looks at the server's status for an administrator and shows a notice that stays until it is closed. */
export class HealthWatch {
  #api: ServerApi;
  #notices: Notices;
  #asked = -Infinity;
  /** The warning that was shown: the same one is not shown twice. */
  #shown: string | null = null;
  #notice: HTMLElement | null = null;

  constructor(api: ServerApi, notices: Notices) {
    this.#api = api;
    this.#notices = notices;
  }

  /**
   * Ask, at most once an hour. Only called when the user does something (signs in, comes back to the
   * window): a request by a timer would keep a session alive that nobody uses.
   */
  async look(admin: boolean): Promise<void> {
    if (!admin) return this.#forget();
    if (performance.now() - this.#asked < HOUR) return;
    this.#asked = performance.now();
    let status: ServerStatus;
    try {
      status = await this.#api.status();
    } catch {
      // Offline or signed out: said elsewhere. The next look asks again.
      this.#asked = -Infinity;
      return;
    }
    const text = describeWarning(status);
    if (text === this.#shown) return;
    this.#notice?.remove();
    this.#shown = text;
    this.#notice = text === null ? null : this.#notices.show(text, "warn", { label: t("What to do…"), run: () => void statusDialog(this.#api) });
  }

  /** Signed out, or somebody else signed in. */
  #forget() {
    this.#notice?.remove();
    this.#notice = this.#shown = null;
    this.#asked = -Infinity;
  }
}
