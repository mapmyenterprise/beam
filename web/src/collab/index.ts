// Collaboration in the workbench (backlog 19.3 web client sync, 19.5 presence;
// docs/collaboration-concept.md §3–§6). A window on `<app>/m/<id>` works on a shared model: it signs
// in if needed, connects to the Beam server, takes the model from the server's snapshot and shows
// the connection state, the people on the model and what they do. Any other address is the local
// editor exactly as before; with a Beam server behind the app the header also offers the shared
// models (sign in, list, upload, share the open model).
//
// main.ts calls `initCollab` once with read access to what the workbench shows (`CollabHost`) and
// asks `Collab` for the window title, before replacing the model and at the start.

import { t } from "../i18n";
import { showMenuBelow, type MenuEntry } from "../menu";
import type { ArchiModel } from "../pkg/archimate";
import type { ModelSession } from "../session";
import type { RenderView } from "../generated/RenderView";
import type { ServerMsg } from "../generated/ServerMsg";
import type { Role } from "../generated/Role";
import { ServerApi, type Account } from "./api";
import { Connection, type LinkStatus } from "./connection";
import { drawPresence, LAYER, markViews } from "./overlay";
import { loginPage, sharedModelsDialog } from "./pages";
import { PresenceBoard, PresenceSender } from "./presence";
import { appRoot, routeOf, sharedUrl, socketUrl } from "./route";
import { describeStatus, sharedTitle, type StatusView } from "./status";
import { AccountButton, Avatars, Notices, StatusBadge } from "./ui";

/** The wire format's version (`archimate_core::sync::PROTOCOL`); the server refuses another one. */
export const PROTOCOL = 1;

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
  /** A model from the bytes of an .archimate file (plain XML or Archi's archive). */
  modelFromBytes(bytes: Uint8Array): ArchiModel;
  download(name: string, content: BlobPart, type: string): void;
  /** The title and the buttons depend on the connection state: draw them again. */
  updateButtons(): void;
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
  const board = new PresenceBoard();
  const badge = new StatusBadge(document.getElementById("autosave") ?? host.saveButton, () => link?.retryNow());
  const language = document.getElementById("language") ?? header.lastElementChild!;
  const avatars = new Avatars(language);
  const account = new AccountButton(language, (button) => showMenuBelow(button, accountEntries()));

  let server = false;
  let me: Account | null = null;
  /** The shared model of this window, while it shows one. */
  let modelId: string | null = null;
  let link: Connection | null = null;
  let linkStatus: LinkStatus | null = null;
  /** The model arrived since the link last opened. */
  let joined = false;
  /** The server version the window's model is at, once it has one. */
  let version: number | null = null;
  let role: Role | null = null;
  let opening = false;
  let sharePointer = readFlag(POINTER_KEY, true);
  let pending = 0;

  const sender = new PresenceSender((presence) => link?.send({ type: "presence", presence }) ?? false, {
    now: () => performance.now(),
    setTimeout: (f, ms) => window.setTimeout(f, ms),
    clearTimeout: (h) => window.clearTimeout(h as number),
  });

  const statusView = (): StatusView | null =>
    modelId && linkStatus ? describeStatus({ link: linkStatus, joined, pending, role }, t, Date.now()) : null;

  function showState() {
    badge.show(statusView());
    host.updateButtons();
  }

  // ───── presence: what this window does, what the others do ─────

  /** This window's view and selection, after every redraw of the canvas or a click in the tree. */
  function trackLocal() {
    if (!modelId) return;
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
      if (modelId) drawPresence(svg, view, board, host.zoom(), true);
      else svg.querySelector(`:scope > g.${LAYER}`)?.remove();
    }
    markTree();
    avatars.show(modelId ? board.people() : [], host.viewName, host.openView);
  }

  let marking = false;
  function markTree() {
    marking = true;
    const views = modelId ? board.viewsOpen() : new Map();
    markViews(host.tree, views);
    markViews(host.results, views);
    treeWatch.takeRecords();
    marking = false;
  }

  // The canvas and the tree are drawn again after every change: draw presence into them again.
  new MutationObserver(() => {
    if (!modelId) return;
    drawOthers();
    trackLocal();
  }).observe(host.canvas, { childList: true });
  const treeWatch = new MutationObserver(() => {
    if (!marking && modelId) markTree();
  });
  treeWatch.observe(host.tree, { childList: true, subtree: true });
  treeWatch.observe(host.results, { childList: true, subtree: true });
  host.tree.parentElement?.addEventListener("click", () => queueMicrotask(trackLocal));
  board.subscribe(() => drawOthers());

  host.canvas.addEventListener("pointermove", (ev) => {
    if (!modelId || !sharePointer) return;
    const svg = host.canvas.querySelector<SVGSVGElement>(":scope > svg");
    const ctm = svg?.getScreenCTM();
    if (!ctm) return;
    const p = new DOMPoint(ev.clientX, ev.clientY).matrixTransform(ctm.inverse());
    sender.update({ pointer: [Math.round(p.x), Math.round(p.y)] });
  });
  host.canvas.addEventListener("pointerleave", () => {
    if (modelId) sender.update({ pointer: null });
  });

  // ───── the shared model ─────

  function receive(msg: ServerMsg) {
    board.receive(msg);
    switch (msg.type) {
      case "joined":
        role = msg.you.role;
        sender.resend();
        break;
      case "snapshot":
        openSnapshot(msg.file, msg.version);
        link?.healthy();
        break;
      case "catchup":
        // Step 2 (with collab-core's sync state): apply the transactions after `version`.
        joined = true;
        link?.healthy();
        break;
      case "refused":
        notices.show(t("The server refused the connection: {reason}", { reason: msg.reason }));
        break;
      default:
        break;
    }
    showState();
  }

  function openSnapshot(file: string, at: number) {
    let model: ArchiModel;
    try {
      model = host.modelFromBytes(fromBase64(file));
    } catch (e) {
      notices.show(t("The model from the server cannot be read: {error}", { error: e instanceof Error ? e.message : String(e) }));
      link?.close();
      return;
    }
    const name = (model.summary() as { name: string }).name || t("(unnamed model)");
    model.markSaved();
    opening = true;
    try {
      host.session.open(model, `${name}.archimate`);
    } finally {
      opening = false;
    }
    version = at;
    joined = true;
  }

  function onLink(status: LinkStatus) {
    linkStatus = status;
    if (status.state === "open") {
      joined = false;
      link?.send({ type: "join", model: modelId!, protocol: PROTOCOL, version });
    } else {
      joined = false;
      board.clear();
      // A link that keeps failing may be a session that ended: ask the server once.
      if (status.state === "waiting" && status.attempt === 2) void checkSignedIn();
    }
    showState();
  }

  async function checkSignedIn() {
    const probe = await api.probe();
    if (!probe.server || probe.account || !link) return;
    link.close();
    me = await loginPage(api, t("Your session on the server has ended. Sign in again to go on with the shared model."), t("Leave the Shared Model"));
    showAccount();
    if (me) {
      link.connect();
    } else leave();
  }

  function enter(id: string) {
    modelId = id;
    link = new Connection({ url: socketUrl(root, id) });
    link.onStatus(onLink);
    link.onMessage(receive);
    host.saveButton.title = t("Download the current file of this shared model (Ctrl+S)");
    link.connect();
  }

  /** Back to the local editor: the link closes, the address goes to the app's root. */
  function leave() {
    if (!modelId) return;
    link?.close();
    link = null;
    linkStatus = null;
    modelId = null;
    joined = false;
    version = null;
    role = null;
    pending = 0;
    sender.stop();
    board.clear();
    host.saveButton.title = t("Save (Ctrl+S)");
    history.pushState(null, "", root.href);
    drawOthers();
    showState();
  }

  // A model opened from a file, the sample or New replaces the shared one: this window leaves it.
  host.session.subscribe((change) => {
    if (change.kind === "open" && !opening) leave();
  });
  window.addEventListener("online", () => link?.retryNow());

  // ───── account, shared models ─────

  function showAccount() {
    if (server) account.show(me?.name ?? null);
  }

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
    leave();
    showAccount();
  }

  async function openList() {
    if (!me && !(await signIn())) return;
    await sharedModelsDialog({
      api,
      current: modelId,
      openFile: () => {
        const m = host.session.model;
        return m && !modelId ? { name: host.session.fileName, bytes: m.toBytes() } : null;
      },
      open: (id) => {
        if (id === modelId) return;
        if (!collab.mayLeave()) return;
        location.assign(sharedUrl(root, id).href);
      },
      download: (name, bytes) => host.download(name, bytes as BlobPart, "application/octet-stream"),
    });
  }

  function accountEntries(): MenuEntry[] {
    if (!me) return [{ label: t("Sign In…"), action: () => void signIn() }];
    return [
      { heading: t("Signed in as {name}", { name: me.name }) },
      { label: t("Shared Models…"), action: () => void openList() },
      ...(modelId ? [{ label: t("Leave the Shared Model"), action: () => collab.mayLeave() && leave() }] : []),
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
      return modelId !== null;
    },
    get openingShared() {
      return opening;
    },
    get pending() {
      return pending;
    },
    async start() {
      const probe = await api.probe();
      server = probe.server;
      me = probe.server ? probe.account : null;
      showAccount();
      if (route.kind !== "shared") return false;
      if (!server) {
        notices.show(t("This address opens a shared model, but there is no Beam server here."));
        history.replaceState(null, "", root.href);
        return false;
      }
      if (!me) {
        me = await loginPage(api, t("Sign in to open this shared model."), t("Work Without the Server"));
        showAccount();
        if (!me) {
          history.replaceState(null, "", root.href);
          return false;
        }
      }
      enter(route.model);
      showState();
      return true;
    },
    title() {
      const view = statusView();
      return view ? sharedTitle(host.session.fileName.replace(/\.archimate$/i, ""), view) : null;
    },
    mayLeave() {
      return pending === 0 || confirm(t("Some of your changes have not reached the server yet. Leave the shared model anyway?"));
    },
  };
  return collab;
}
