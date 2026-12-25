// Collaboration in the workbench (backlog 19.3 web client sync, 19.5 presence;
// docs/collaboration-concept.md §3–§6). A window on `<app>/m/<id>` works on a shared model: it signs
// in if needed, connects to the Beam server, follows the model through the core's sync client
// (shared.ts) and shows the connection state, the changes waiting, the people on the model and what
// they do, and notices when one of the user's changes did not make it. Any other address is the
// local editor exactly as before; with a Beam server behind the app the header also offers the
// shared models (sign in, list, upload, share the open model).
//
// main.ts calls `initCollab` once with read access to what the workbench shows (`CollabHost`) and
// asks `Collab` for the window title, before replacing the model and at the start.

import { actionLabel, lang, t } from "../i18n";
import { showMenuBelow, type MenuEntry } from "../menu";
import { ArchiModel } from "../pkg/archimate";
import type { EditError } from "../generated/EditError";
import type { Peer } from "../generated/Peer";
import type { RenderView } from "../generated/RenderView";
import type { Notice } from "../generated/Notice";
import type { ModelSession } from "../session";
import { ApiError, ServerApi, type Account } from "./api";
import { Connection, FINAL_REFUSALS } from "./connection";
import { drawPresence, LAYER, markViews } from "./overlay";
import { changePasswordDialog, usersDialog } from "./accounts";
import { auditDialog } from "./audit";
import { describeApiError } from "./errors";
import { HealthWatch, statusDialog } from "./health";
import { tokensDialog } from "./tokens";
import { loginPage, sharedModelsDialog } from "./pages";
import { PresenceBoard, PresenceSender } from "./presence";
import { appRoot, inviteToken, routeOf, servedByBeam, sharedUrl, socketUrl } from "./route";
import { SharedSession } from "./shared";
import {
  actionPhrase,
  describeStatus,
  discardedNotice,
  partialNotice,
  refusalText,
  rejectedNotice,
  sharedTitle,
  undoSkippedNotice,
  type Dropped,
  type StatusView,
} from "./status";
import { AccountButton, Avatars, Notices, StatusBadge } from "./ui";

/** What collaboration reads from the workbench. */
export interface CollabHost {
  session: ModelSession;
  canvas: HTMLElement;
  /** The model tree and the search results (views get presence dots in both). */
  tree: HTMLElement;
  results: HTMLElement;
  /** The view in the live canvas. */
  view(): RenderView | null;
  /** Selected figures and connections on the canvas. */
  selection(): string[];
  /** What the Properties tab shows (a concept picked in the tree). */
  inspected(): string | null;
  /** The figures being moved right now and by how much, before the move is committed. */
  dragging(): { ids: string[]; dx: number; dy: number } | null;
  zoom(): number;
  openView(id: string): void;
  viewName(id: string): string | null;
  /** Crypto-random bits for the id generators. */
  seed(): bigint;
  download(name: string, content: BlobPart, type: string): void;
  /** Why the core refused an edit, in words (main.ts `describeRefusal`). */
  explain(error: EditError): string;
  /** The title and the buttons depend on the connection state: draw them again. */
  updateButtons(): void;
  /** The History tab shows author names and versions, which the server confirms: draw it again. */
  updateHistory(): void;
  /** The Save button, which downloads the current file of a shared model. */
  saveButton: HTMLButtonElement;
}

export interface Collab {
  /** This window shows a shared model. */
  readonly shared: boolean;
  /** The model being opened right now is the shared one (from the server): autosave does not keep it. */
  readonly openingShared: boolean;
  /** Own changes the server has not confirmed. */
  readonly pending: number;
  /** At the start: open the shared model of a `/m/<id>` address. `false`: the local editor goes on. */
  start(): Promise<boolean>;
  /** The window title of a shared model, `null` for a local one. */
  title(): string | null;
  /** The name of a user id (the author of a change to the shared model); `null` when not known (yet). */
  authorName(id: string): string | null;
  /** May the window leave the shared model (asks when changes still wait for the server)? */
  mayLeave(): boolean;
}

const POINTER_KEY = "beam.sharePointer";

function readFlag(key: string, fallback: boolean): boolean {
  try {
    const v = localStorage.getItem(key);
    return v === null ? fallback : v === "1";
  } catch {
    return fallback;
  }
}

function writeFlag(key: string, value: boolean) {
  try {
    localStorage.setItem(key, value ? "1" : "0");
  } catch {
    // Not remembered.
  }
}

function fromBase64(s: string): Uint8Array {
  const bin = atob(s);
  const bytes = new Uint8Array(bin.length);
  for (let i = 0; i < bin.length; i++) bytes[i] = bin.charCodeAt(i);
  return bytes;
}

export function initCollab(host: CollabHost): Collab {
  const root = appRoot(new URL(location.href));
  const route = routeOf(new URL(location.href));
  const api = new ServerApi(root);
  const header = document.querySelector("header")!;
  const notices = new Notices();
  const health = new HealthWatch(api, notices);
  const board = new PresenceBoard();
  const badge = new StatusBadge(document.getElementById("autosave") ?? host.saveButton, () => link?.retryNow());
  const language = document.getElementById("language") ?? header.lastElementChild!;
  const avatars = new Avatars(language);
  const account = new AccountButton(language, (button) => showMenuBelow(button, accountEntries()));

  let server = false;
  let me: Account | null = null;
  /** The shared model of this window, while it shows one. */
  let shared: SharedSession | null = null;
  let link: Connection | null = null;
  /** The shared model had arrived at the last look (to send the presence again after a reconnect). */
  let joined = false;
  let sharePointer = readFlag(POINTER_KEY, true);
  /** Authors of the shared model's changes by user id; `null` while the server is asked for one. */
  const authors = new Map<string, string | null>();

  const sender = new PresenceSender((presence) => link?.send({ type: "presence", presence }) ?? false, {
    now: () => performance.now(),
    setTimeout: (f, ms) => window.setTimeout(f, ms),
    clearTimeout: (h) => window.clearTimeout(h as number),
  });

  const statusView = (): StatusView | null =>
    shared ? describeStatus({ link: shared.link, joined: shared.joined, pending: shared.state.pending, role: shared.role }, t, Date.now()) : null;

  function showState() {
    badge.show(statusView());
    host.updateButtons();
  }

  // ───── presence: what this window does, what the others do ─────

  /** This window's view and selection, after every redraw of the canvas or a click in the tree. */
  function trackLocal() {
    if (!shared?.opened) return;
    const view = host.view();
    const selection = host.selection();
    const inspected = host.inspected();
    sender.update({
      view: view?.id ?? null,
      selection: selection.length ? selection : inspected && inspected !== view?.id ? [inspected] : [],
      dragging: host.dragging(),
    });
  }

  function drawOthers() {
    const svg = host.canvas.querySelector<SVGSVGElement>(":scope > svg");
    const view = host.view();
    if (svg && view) {
      if (shared?.opened) drawPresence(svg, view, board, host.zoom(), true);
      else svg.querySelector(`:scope > g.${LAYER}`)?.remove();
    }
    markTree();
    avatars.show(
      shared ? board.people() : [],
      (id) => host.viewName(id),
      (id) => host.openView(id),
    );
  }

  let marking = false;
  function markTree() {
    marking = true;
    const views = shared?.opened ? board.viewsOpen() : new Map<string, Peer[]>();
    markViews(host.tree, views);
    markViews(host.results, views);
    treeWatch.takeRecords();
    marking = false;
  }

  // The canvas and the tree are drawn again after every change: draw presence into them again.
  new MutationObserver(() => {
    if (!shared) return;
    drawOthers();
    trackLocal();
  }).observe(host.canvas, { childList: true });
  const treeWatch = new MutationObserver(() => {
    if (!marking && shared) markTree();
  });
  treeWatch.observe(host.tree, { childList: true, subtree: true });
  treeWatch.observe(host.results, { childList: true, subtree: true });
  host.tree.parentElement?.addEventListener("click", () => queueMicrotask(trackLocal));
  board.subscribe(() => drawOthers());

  host.canvas.addEventListener("pointermove", (ev) => {
    if (!shared?.opened || !sharePointer) return;
    const svg = host.canvas.querySelector<SVGSVGElement>(":scope > svg");
    const ctm = svg?.getScreenCTM();
    if (!ctm) return;
    const p = new DOMPoint(ev.clientX, ev.clientY).matrixTransform(ctm.inverse());
    sender.update({ pointer: [Math.round(p.x), Math.round(p.y)] });
  });
  host.canvas.addEventListener("pointerleave", () => {
    if (shared) sender.update({ pointer: null });
  });

  // ───── the shared model ─────

  /** A change of this user that did not make it, in words. */
  const explain = (e: EditError) => host.explain(e);

  function tell(n: Notice) {
    if (n.kind === "unsupported") {
      notices.show(t("{action} cannot be shared yet and was taken back.", { action: actionLabel(n.label) }));
      return;
    }
    const action = actionPhrase(n.label, actionLabel(n.label), lang === "en");
    if (n.kind === "partial") {
      notices.show(partialNotice(action, n.leftOut, t));
      return;
    }
    const d: Dropped = {
      action,
      name: n.subject,
      error: n.error,
      by: n.by ? (collab.authorName(n.by) ?? t("someone else")) : null,
    };
    const text =
      n.kind === "discarded"
        ? discardedNotice(d, t, explain)
        : n.kind === "rejected"
          ? rejectedNotice(d, t, explain)
          : undoSkippedNotice(d, n.kind === "redoSkipped", t, explain);
    notices.show(text);
  }

  /** A model with the core's sync client started, empty until the first snapshot; `null` without one. */
  function placeholder(): ArchiModel | null {
    const shared = (ArchiModel as unknown as { forCollaboration?: (seed: bigint) => ArchiModel }).forCollaboration;
    if (typeof shared !== "function") {
      console.warn("Beam: this build has no sync client; edits of the shared model stay in this window");
      return null;
    }
    return shared(host.seed());
  }

  function enter(id: string) {
    link = new Connection({ url: socketUrl(root, id) });
    let shownAt = "";
    const session = new SharedSession({
      model: id,
      link,
      session: host.session,
      board,
      placeholder,
      fromSnapshot: (file) => ArchiModel.fromBytes(fromBase64(file), host.seed()),
      fileName: (model) => `${(model.summary() as { name: string }).name || t("(unnamed model)")}.archimate`,
      notice: tell,
      changed: () => {
        // A new connection: the server knows nothing of this window's presence yet.
        const now = session.joined;
        if (now && !joined) sender.resend();
        joined = now;
        showState();
        const at = `${session.state.version}+${session.state.pending}`;
        if (session.opened && at !== shownAt) host.updateHistory();
        shownAt = at;
      },
    });
    shared = session;
    link.onMessage((msg) => {
      // A refusal that may pass shows as offline and is tried again; this one stays.
      if (msg.type === "refused" && FINAL_REFUSALS.has(msg.reason)) notices.show(refusalText(msg.reason, t));
      // Signed out elsewhere, a new password, the account disabled: no use in waiting for the next try.
      if (msg.type === "refused" && msg.reason === "signed-out") void checkSignedIn();
    });
    link.onStatus((status) => {
      // A link that keeps failing may be a session that ended: ask the server once.
      if (status.state === "waiting" && status.attempt === 2) void checkSignedIn();
    });
    host.saveButton.title = t("Download the current file of this shared model (Ctrl+S)");
    session.start();
  }

  let checking = false;
  async function checkSignedIn() {
    if (checking) return;
    checking = true;
    try {
      await askToSignInAgain();
    } finally {
      checking = false;
    }
  }

  async function askToSignInAgain() {
    const probe = await api.probe();
    if (!probe.server || probe.account || !link) return;
    const paused = link;
    paused.close();
    me = await loginPage(api, t("Your session on the server has ended. Sign in again to go on with the shared model."), t("Leave the Shared Model"));
    showAccount();
    if (me && paused === link) paused.connect();
    else if (!me) goHome();
  }

  /** Ask the server for the authors it knows; the History tab is drawn again when they are there. */
  async function loadAuthors(model: string) {
    try {
      for (const a of await api.authors(model)) authors.set(a.id, a.former === null ? a.name : t("Former user #{n}", { n: a.former }));
      host.updateHistory();
    } catch {
      // They stay unknown.
    }
  }

  /**
   * The window stops following the shared model (another model was opened in it): the link closes,
   * the address goes back to the app's root. Called from the session's `open` event, so nothing of
   * the workbench is touched here; main.ts draws everything for the new model right after.
   */
  function leave() {
    if (!shared) return;
    shared.close();
    shared = null;
    link = null;
    sender.stop();
    board.clear();
    authors.clear();
    // Presence pieces are plain DOM (no call into the model): taken away here.
    drawOthers();
    badge.show(null);
    host.saveButton.title = t("Save (Ctrl+S)");
    history.pushState(null, "", root.href);
  }

  /** Back to the local editor in this window (it opens the copy it had kept, if any). */
  function goHome() {
    location.assign(root.href);
  }

  // A model opened from a file, the sample or New replaces the shared one: this window leaves it.
  host.session.subscribe((change) => {
    if (change.kind === "open" && shared && !shared.opening) leave();
  });
  window.addEventListener("online", () => link?.retryNow());

  // ───── account, shared models ─────

  function showAccount() {
    if (!server) return;
    account.show(me?.name ?? null);
    void health.look(me?.admin ?? false);
  }
  window.addEventListener("focus", () => void health.look((server && me?.admin) || false));

  async function signIn(): Promise<boolean> {
    const who = await loginPage(api, null, t("Cancel"));
    if (who) me = who;
    showAccount();
    return who !== null;
  }

  async function signOut() {
    try {
      await api.logout();
    } catch {
      // Signed out on the server or not: here the session is gone.
    }
    me = null;
    if (shared) goHome();
    showAccount();
  }

  async function openList() {
    if (!me && !(await signIn())) return;
    await sharedModelsDialog({
      api,
      me: me?.id ?? null,
      current: shared?.model ?? null,
      openFile: () => {
        const m = host.session.model;
        if (!m || shared) return null;
        const name = (m.summary() as { name: string }).name || host.session.fileName.replace(/\.archimate$/i, "");
        return { name, bytes: m.toBytes() };
      },
      open: (id) => {
        if (id === shared?.model || !collab.mayLeave()) return;
        location.assign(sharedUrl(root, id).href);
      },
      download: (name, bytes) => host.download(name, bytes, "application/octet-stream"),
    });
  }

  const saveJson = (name: string, bytes: Uint8Array) => host.download(name, bytes, "application/json");

  /** What the server has about the user, as a file (story 76). */
  async function exportMyData() {
    try {
      const { name, bytes } = await api.exportUserData();
      saveJson(name, bytes);
    } catch (e) {
      notices.show(describeApiError(e));
    }
  }

  function accountEntries(): MenuEntry[] {
    if (!me) return [{ label: t("Sign In…"), action: () => void signIn() }];
    return [
      { heading: t("Signed in as {name}", { name: me.name }) },
      { label: t("Shared Models…"), action: () => void openList() },
      ...(shared ? [{ label: t("Leave the Shared Model"), action: () => collab.mayLeave() && goHome() }] : []),
      "-",
      { label: t("Change Password…"), action: () => void changePasswordDialog(api) },
      { label: t("Access Tokens…"), action: () => void tokensDialog(api) },
      { label: t("Export My Data"), action: () => void exportMyData() },
      ...(me.admin
        ? [
            "-" as const,
            { label: t("Users…"), action: () => void usersDialog(api, me!.id, saveJson) },
            { label: t("Audit Log…"), action: () => void auditDialog(api, (name, bytes) => host.download(name, bytes, "text/csv")) },
            { label: t("Server Status…"), action: () => void statusDialog(api) },
          ]
        : []),
      "-",
      {
        label: t("Show My Pointer to Others"),
        checked: sharePointer,
        action: () => {
          sharePointer = !sharePointer;
          writeFlag(POINTER_KEY, sharePointer);
          if (!sharePointer) sender.update({ pointer: null });
        },
      },
      "-",
      { label: t("Sign Out"), action: () => void signOut() },
    ];
  }

  const collab: Collab = {
    get shared() {
      return shared !== null;
    },
    get openingShared() {
      return shared?.opening ?? false;
    },
    get pending() {
      return shared?.state.pending ?? 0;
    },
    async start() {
      // Only a page a Beam server served asks it who is signed in (bug 140): the static app (the
      // release ZIP on any web server) makes no request, so it logs no 404 either.
      const probe = servedByBeam(document) ? await api.probe() : { server: false as const };
      server = probe.server;
      me = probe.server ? probe.account : null;
      showAccount();
      if (route.kind !== "shared") return false;
      if (!server) {
        notices.show(t("This address opens a shared model, but there is no Beam server here."));
        history.replaceState(null, "", root.href);
        return false;
      }
      // An invite link (story 139): the token lives in this variable only, from the address to the
      // one request that uses it; it is never logged or stored.
      let invite = inviteToken(location.hash);
      if (!me) {
        me = await loginPage(
          api,
          invite ? t("Sign in to accept the invitation to this shared model.") : t("Sign in to open this shared model."),
          t("Work Without the Server"),
        );
        showAccount();
        if (!me) {
          invite = null;
          history.replaceState(null, "", root.href);
          return false;
        }
      }
      if (invite) {
        const token = invite;
        invite = null;
        try {
          await api.acceptInvite(route.model, token);
        } catch (e) {
          // Without an answer the link may still work: it stays in the address, for a reload.
          if (!(e instanceof ApiError && e.kind === "network")) history.replaceState(null, "", root.href);
          notices.show(describeApiError(e));
          return false;
        }
        // The token is used up: out of the address bar and the history entry.
        history.replaceState(null, "", location.pathname + location.search);
      }
      enter(route.model);
      showState();
      return true;
    },
    title() {
      const view = statusView();
      return view && shared?.opened ? sharedTitle(host.session.fileName.replace(/\.archimate$/i, ""), view) : null;
    },
    authorName(id) {
      if (id === me?.id) return me.name;
      const known = board.nameOf(id) ?? authors.get(id);
      if (known === undefined && shared) {
        authors.set(id, null);
        void loadAuthors(shared.model);
      }
      return known ?? null;
    },
    mayLeave() {
      return collab.pending === 0 || confirm(t("Some of your changes have not reached the server yet. Leave the shared model anyway?"));
    },
  };
  return collab;
}
