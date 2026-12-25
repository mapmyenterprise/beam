// A shared model in this window (backlog 19.3; docs/collaboration-concept.md §3.3, §3.6, §6): the
// link to the server and the core's sync client, joined together. Messages about the model go to
// the core (`archimate_core::sync::SyncClient` through WASM), which rebases the user's own pending
// changes and says what to send and what to tell the user; presence goes to the PresenceBoard.
// Local edits go through the ModelSession as always; for a shared model it asks the core after
// each one, and the report comes back here.
//
// The model is the core's from the start: an empty placeholder with the sync client started,
// replaced by the first snapshot (then it opens in the session). After a reconnect the core joins
// with its confirmed version and sends its pending changes again with their transaction ids.
//
// No DOM and only type imports (tested in Node: web/unit/collab-shared.test.mjs).

import type { ArchiModel } from "../pkg/archimate";
import type { Role } from "../generated/Role";
import type { ServerMsg } from "../generated/ServerMsg";
import type { Notice } from "../generated/Notice";
import type { SyncReport } from "../generated/SyncReport";
import type { SyncState } from "../generated/SyncState";
import type { ModelSession, SyncingModel } from "../session";
import type { Connection, LinkStatus } from "./connection";
import type { PresenceBoard } from "./presence";

/** Server messages for the core's sync client; the others are presence. */
const SYNC_MESSAGES = new Set<ServerMsg["type"]>(["joined", "snapshot", "catchup", "ack", "applied", "reject", "refused"]);

/** The wire format's version (`archimate_core::sync::PROTOCOL`), for a client without the core's sync client. */
export const PROTOCOL = 1;

export interface SharedOptions {
  /** The shared model's id on the server. */
  model: string;
  link: Connection;
  session: ModelSession;
  board: PresenceBoard;
  /**
   * A shared model (`ArchiModel.forCollaboration`), empty until the first snapshot; `null` when this
   * build's core has no sync client (then the model comes from the snapshot and edits stay here).
   */
  placeholder(): ArchiModel | null;
  /** The model from a snapshot's file (without the core's sync client). */
  fromSnapshot(file: string): ArchiModel;
  /** The file name to show for the model once it arrived. */
  fileName(model: ArchiModel): string;
  /** One of the user's changes did not make it. */
  notice(notice: Notice): void;
  /** The state changed (connection, changes waiting, role). */
  changed(): void;
}

export class SharedSession {
  readonly model: string;
  #o: SharedOptions;
  /** The model following the server; in the session once the first snapshot arrived. */
  #following: ArchiModel | null;
  #opened = false;
  #opening = false;
  #state: SyncState = { status: "offline", version: 0, pending: 0 };
  /** The mark of the snapshot's version, for the next join (without the core's sync client, which keeps its own). */
  #mark: string | undefined;
  #role: Role | null = null;
  #link: LinkStatus;
  #stop: (() => void)[] = [];

  constructor(options: SharedOptions) {
    this.model = options.model;
    this.#o = options;
    this.#following = options.placeholder();
    this.#link = options.link.status;
    this.#stop.push(
      options.link.onStatus((s) => this.#onLink(s)),
      options.link.onMessage((msg, text) => this.#onMessage(msg, text)),
    );
  }

  /** The core's view: synced, syncing, offline, …, with the confirmed version and the changes waiting. */
  get state(): SyncState {
    return this.#state;
  }

  get link(): LinkStatus {
    return this.#link;
  }

  get role(): Role | null {
    return this.#role;
  }

  /** The model arrived since the link last opened. */
  get joined(): boolean {
    return this.#state.status === "synced" || this.#state.status === "syncing";
  }

  /** The session's model is being replaced by this shared model right now. */
  get opening(): boolean {
    return this.#opening;
  }

  /** The model came from the server and is open. */
  get opened(): boolean {
    return this.#opened;
  }

  /** Edits are shared (the core has a sync client). */
  get syncing(): boolean {
    return this.#following !== null;
  }

  start() {
    this.#o.link.connect();
  }

  /** Leave the shared model: no more messages, the link closes. */
  close() {
    for (const stop of this.#stop) stop();
    this.#stop = [];
    this.#o.link.close();
    // A placeholder that never made it into the session is not anyone else's to free.
    if (!this.#opened) this.#following?.free();
    this.#following = null;
  }

  #core(): SyncingModel {
    return this.#following as unknown as SyncingModel;
  }

  #onLink(status: LinkStatus) {
    const before = this.#link.state;
    this.#link = status;
    // Only the backoff started over (`healthy`): joined already, and the server ends a link that joins twice.
    if (status.state === "open" && before === "open") return this.#o.changed();
    if (status.state === "open") {
      if (this.#following) this.#o.link.sendRaw(this.#core().syncJoin(this.model));
      else this.#o.link.send({ type: "join", model: this.model, protocol: PROTOCOL, version: this.#opened ? this.#state.version : null, mark: this.#mark });
      this.#state = { ...this.#state, status: "joining" };
    } else {
      if (this.#following) this.#core().syncDisconnected();
      this.#state = { ...this.#state, status: "offline" };
      this.#o.board.clear();
    }
    this.#o.changed();
  }

  #onMessage(msg: ServerMsg, text: string) {
    this.#o.board.receive(msg);
    if (msg.type === "joined") this.#role = msg.you.role;
    if (!SYNC_MESSAGES.has(msg.type)) return;
    if (!this.#following) return this.#plain(msg);
    let report: SyncReport | null;
    if (this.#opened) report = this.#o.session.receive(text);
    else {
      report = this.#core().syncReceive(text);
      if (report.reload) this.#open(this.#following);
    }
    if (report) this.#handle(report);
  }

  /** What the core said: send its messages, tell its notices, follow its state. */
  #handle(report: SyncReport) {
    for (const message of report.send) this.#o.link.sendRaw(message);
    for (const notice of report.notices) this.#o.notice(notice);
    this.#state = report.status;
    if (this.joined) this.#o.link.healthy();
    // The model lost track of the server (a message missing, or ops that did not apply here):
    // a new join asks for what is needed.
    if (report.status.status === "resync") this.#o.link.reconnect();
    this.#o.changed();
  }

  #open(model: ArchiModel) {
    this.#opening = true;
    try {
      this.#o.session.open(model, this.#o.fileName(model), this.#following ? (r) => this.#handle(r) : null);
    } finally {
      this.#opening = false;
    }
    this.#opened = true;
  }

  /** Without the core's sync client: the model from the snapshot; edits are not shared. */
  #plain(msg: ServerMsg) {
    if (msg.type === "snapshot") {
      const model = this.#o.fromSnapshot(msg.file);
      model.markSaved();
      this.#open(model);
      this.#mark = msg.mark;
      this.#state = { status: "synced", version: msg.version, pending: 0 };
    } else if (msg.type === "catchup" && this.#opened) this.#state = { ...this.#state, status: "synced" };
    if (this.joined) this.#o.link.healthy();
    this.#o.changed();
  }
}
