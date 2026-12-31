// What the header and the window title say about a shared model (backlog 19.3): synced, syncing,
// offline with the changes waiting, or refused (docs/collaboration-concept.md §3.6: with a server
// there is no local save, so the title shows the connection state instead of "unsaved").
// And the notices when the server or a rebase drops one of this user's changes (§3.3, §3.6).
//
// No DOM; the translation function is passed in (tested in Node: web/unit/collab-status.test.mjs).

import type { EditError } from "../generated/EditError";
import type { Role } from "../generated/Role";
import type { LinkStatus } from "./connection";

/** `t` of i18n.ts. */
export type Translate = (text: string, params?: Record<string, string | number>) => string;

export interface SyncState {
  link: LinkStatus;
  /** The model arrived (snapshot or catch-up) since the link opened. */
  joined: boolean;
  /** Own changes the server has not confirmed yet. */
  pending: number;
  role: Role | null;
}

export type Tone = "ok" | "busy" | "offline" | "error";

export interface StatusView {
  tone: Tone;
  /** Short text next to the dot, also in the window title. */
  text: string;
  /** Longer explanation (tooltip). */
  title: string;
  /** Offer "Retry now". */
  retry: boolean;
}

/** Why the server refused the connection for good (beam-server's `hub::reason`), in words. */
export function refusalText(reason: string, t: Translate): string {
  switch (reason) {
    case "protocol":
      return t("This Beam is a different version than the server's. Reload the page.");
    case "not-found":
      return t("This model is not on the server.");
    case "no-access":
      return t("You have no access to this model. Its owner can give you a role.");
    case "bad-request":
      return t("The server could not read a message from this window. Reload the page.");
    case "too-many-connections":
      return t("You have too many windows with shared models open. Close some and reload this page.");
    default:
      return t("The server refused the connection: {reason}", { reason });
  }
}

const waiting = (n: number, t: Translate) => (n === 1 ? t("1 change waiting") : t("{n} changes waiting", { n }));

export function describeStatus(s: SyncState, t: Translate, now: number): StatusView {
  const { link, pending } = s;
  const readOnly = s.role === "viewer" ? " " + t("You can view this model but not change it.") : "";
  switch (link.state) {
    case "refused":
      return { tone: "error", text: t("Not connected"), title: refusalText(link.reason ?? "", t), retry: false };
    case "closed":
      return { tone: "offline", text: t("Disconnected"), title: t("This window left the shared model."), retry: false };
    case "open":
      if (!s.joined) return { tone: "busy", text: t("Syncing…"), title: t("Loading the latest state from the server."), retry: false };
      if (pending > 0)
        return { tone: "busy", text: t("Syncing…"), title: t("{waiting} for the server.", { waiting: waiting(pending, t) }) + readOnly, retry: false };
      return { tone: "ok", text: t("Synced"), title: t("All changes are on the server.") + readOnly, retry: false };
    case "idle":
    case "connecting":
    case "waiting": {
      if (!link.wasOpen && link.state !== "waiting") return { tone: "busy", text: t("Connecting…"), title: t("Connecting to the server."), retry: false };
      const text = pending > 0 ? t("Offline, {waiting}", { waiting: waiting(pending, t) }) : t("Offline");
      const seconds = link.retryAt === null ? 0 : Math.max(0, Math.ceil((link.retryAt - now) / 1000));
      const next = link.state === "waiting" && seconds > 0 ? t("Trying again in {s} s.", { s: seconds }) : t("Trying to reconnect…");
      const lost = link.wasOpen ? t("The connection to the server was lost.") : t("The server cannot be reached.");
      const kept = pending > 0 ? " " + t("Your changes are kept and sent when the connection is back.") : "";
      return { tone: "offline", text, title: `${lost} ${next}${kept}`, retry: link.state === "waiting" };
    }
  }
}

/** The window title of a shared model: its name and the connection state. */
export function sharedTitle(name: string, status: StatusView): string {
  return `${name} (${status.text}) — Beam EA`;
}

/** Lower-case first letter of an undo label for the middle of a sentence ("Move" → "move"), in English. */
export function actionPhrase(label: string, translated: string, english: boolean): string {
  return english && label === translated ? translated.charAt(0).toLowerCase() + translated.slice(1) : translated;
}

/** What a notice needs to name: the change, the object it was about, who got in the way. */
export interface Dropped {
  /** The action in words, as `actionPhrase` gives it ("move"). */
  action: string;
  /** The object the change was about, if known ('Order'). */
  name: string | null;
  error: EditError | { error: string };
  /** Who made the change that got in the way, if known. */
  by: string | null;
}

/** Why, for the end of a notice: "deleted by Anna", "changed meanwhile by Bob", … */
export function droppedReason(d: Dropped, t: Translate, explain: (e: EditError) => string): string {
  switch (d.error.error) {
    case "not-found":
      return d.by ? t("deleted by {name}", { name: d.by }) : t("it was deleted meanwhile");
    case "changed":
      return d.by ? t("changed meanwhile by {name}", { name: d.by }) : t("it was changed meanwhile");
    case "invalid-parent":
      return d.by ? t("its place was changed by {name}", { name: d.by }) : t("its place was changed meanwhile");
    case "circle":
      return t("a relationship would then start or end at itself, directly or over others");
    case "forbidden":
      return t("you can view this model but not change it");
    case "empty":
      return t("nothing was left to change");
    case "not-undoable":
      return t("it is no longer in the shared history");
    default:
      return explain(d.error as EditError) || d.error.error;
  }
}

/** A change of this user the rebase dropped (concept §3.3): "Your move of 'Order' was discarded: deleted by Anna". */
export function discardedNotice(d: Dropped, t: Translate, explain: (e: EditError) => string): string {
  const reason = droppedReason(d, t, explain);
  return d.name
    ? t("Your {action} of '{name}' was discarded: {reason}", { action: d.action, name: d.name, reason })
    : t("Your {action} was discarded: {reason}", { action: d.action, reason });
}

/** A change the server refused (`reject`). */
export function rejectedNotice(d: Dropped, t: Translate, explain: (e: EditError) => string): string {
  const reason = droppedReason(d, t, explain);
  return d.name
    ? t("Your {action} of '{name}' was not accepted: {reason}", { action: d.action, name: d.name, reason })
    : t("Your {action} was not accepted: {reason}", { action: d.action, reason });
}

/** An import or a script run (or its undo or redo) that was shared without `n` objects (story 144). */
export function partialNotice(action: string, n: number, t: Translate): string {
  return n === 1
    ? t("Your {action} left out 1 object: it, or what it needs, was deleted meanwhile.", { action })
    : t("Your {action} left out {n} objects: they, or what they need, were deleted meanwhile.", { action, n });
}

/** An undo the server skipped (concept §3.6): "Can't undo move of 'Order': deleted by Bob". */
export function undoSkippedNotice(d: Dropped, redo: boolean, t: Translate, explain: (e: EditError) => string): string {
  const reason = droppedReason(d, t, explain);
  if (redo)
    return d.name
      ? t("Can't redo {action} of '{name}': {reason}", { action: d.action, name: d.name, reason })
      : t("Can't redo {action}: {reason}", { action: d.action, reason });
  return d.name
    ? t("Can't undo {action} of '{name}': {reason}", { action: d.action, name: d.name, reason })
    : t("Can't undo {action}: {reason}", { action: d.action, reason });
}
