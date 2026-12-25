// The WebSocket to the Beam server for one shared model (backlog 19.3, docs/collaboration-concept.md
// §3.2 and §6): the protocol's JSON messages (`archimate_core::sync`, types generated into
// src/generated), reconnect with exponential backoff and jitter, and the state of the link for the
// status indicator. It knows nothing about models: the sync session above it sends `join` when the
// link opens, resends what is pending and reads the answers.
//
// No DOM in here: the WebSocket and the timers are passed in, so it is tested in Node with a fake
// socket (web/unit/collab-connection.test.mjs). Only type imports, so Node's type stripping runs it.

import type { ClientMsg } from "../generated/ClientMsg";
import type { ServerMsg } from "../generated/ServerMsg";

/**
 * - `idle`: not started; `connecting`: a socket is opening; `open`: messages flow;
 * - `waiting`: the link was lost or could not be made, the next try is at `retryAt`;
 * - `refused`: the server said no for good (unknown model, no access, other protocol), no more
 *   tries; a refusal that may pass (rate limit, timeout, the server shutting down) is a lost
 *   link, tried again;
 * - `closed`: closed on purpose (the model was left).
 */
export type LinkState = "idle" | "connecting" | "open" | "waiting" | "refused" | "closed";

export interface LinkStatus {
  state: LinkState;
  /**
   * Failed tries since the link last worked: a socket that opens is not enough, the server has to
   * answer (`healthy`), so a server that accepts and drops at once is not asked every half second.
   */
  attempt: number;
  /** When the next try starts (ms, the timers' clock), while `waiting`. */
  retryAt: number | null;
  /** Why the server refused, while `refused`. */
  reason: string | null;
  /** The link was open before (a reconnect, not the first connect). */
  wasOpen: boolean;
}

/** The part of a browser WebSocket the connection uses. */
export interface SocketLike {
  send(data: string): void;
  close(code?: number, reason?: string): void;
  onopen: ((ev: unknown) => void) | null;
  onmessage: ((ev: { data: unknown }) => void) | null;
  onclose: ((ev: { code: number; reason: string }) => void) | null;
  onerror: ((ev: unknown) => void) | null;
}

export interface Timers {
  now(): number;
  setTimeout(f: () => void, ms: number): unknown;
  clearTimeout(handle: unknown): void;
}

export interface ConnectionOptions {
  /** The WebSocket URL (`ws(s)://…/api/models/<id>/ws`). */
  url: string;
  /** Opens a socket; default `new WebSocket(url)`. */
  socket?: (url: string) => SocketLike;
  timers?: Timers;
  /** 0 ≤ x < 1, for the jitter; default Math.random. */
  random?: () => number;
  /** First delay before a retry (ms); doubles per failed try up to `maxDelay`. */
  firstDelay?: number;
  maxDelay?: number;
  /** Where unreadable messages are reported; default console.warn. */
  warn?: (message: string, detail?: unknown) => void;
}

export const FIRST_DELAY = 500;
export const MAX_DELAY = 30_000;

/**
 * Refusals that trying again cannot change (beam-server's `hub::reason`): another protocol version,
 * an unknown model, no access, a message it could not read, too many connections of this user. The others (`rate-limit`, `timeout`,
 * `unavailable`, `storage`, `shutdown`) pass: the link is tried again after the backoff.
 */
export const FINAL_REFUSALS = new Set(["protocol", "not-found", "no-access", "bad-request", "too-many-connections"]);

/** Delay before try `attempt` (1, 2, …): exponential, capped, with jitter in [½, 1) of it. */
export function backoff(attempt: number, random: number, first = FIRST_DELAY, max = MAX_DELAY): number {
  const full = Math.min(max, first * 2 ** Math.max(0, attempt - 1));
  return Math.round(full * (0.5 + random / 2));
}

const browserTimers: Timers = {
  now: () => Date.now(),
  setTimeout: (f, ms) => globalThis.setTimeout(f, ms),
  clearTimeout: (h) => globalThis.clearTimeout(h as number),
};

/** A message from the server, and its JSON text as it came (for the core's sync client). */
type MessageListener = (msg: ServerMsg, text: string) => void;
type StatusListener = (status: LinkStatus) => void;

export class Connection {
  readonly url: string;
  #open: (url: string) => SocketLike;
  #timers: Timers;
  #random: () => number;
  #first: number;
  #max: number;
  #warn: (message: string, detail?: unknown) => void;
  #socket: SocketLike | null = null;
  #retry: unknown = null;
  #status: LinkStatus = { state: "idle", attempt: 0, retryAt: null, reason: null, wasOpen: false };
  #messages = new Set<MessageListener>();
  #statuses = new Set<StatusListener>();

  constructor(options: ConnectionOptions) {
    this.url = options.url;
    this.#open = options.socket ?? ((url) => new WebSocket(url) as unknown as SocketLike);
    this.#timers = options.timers ?? browserTimers;
    this.#random = options.random ?? Math.random;
    this.#first = options.firstDelay ?? FIRST_DELAY;
    this.#max = options.maxDelay ?? MAX_DELAY;
    this.#warn = options.warn ?? ((message, detail) => console.warn(message, detail));
  }

  get status(): LinkStatus {
    return { ...this.#status };
  }

  get isOpen(): boolean {
    return this.#status.state === "open";
  }

  /** Call `listener` with every message from the server; returns the function that stops it. */
  onMessage(listener: MessageListener): () => void {
    this.#messages.add(listener);
    return () => this.#messages.delete(listener);
  }

  /** Call `listener` whenever the link's state changes; returns the function that stops it. */
  onStatus(listener: StatusListener): () => void {
    this.#statuses.add(listener);
    return () => this.#statuses.delete(listener);
  }

  /** Open the link (again after `close`). */
  connect() {
    if (this.#status.state === "connecting" || this.#status.state === "open") return;
    this.#cancelRetry();
    this.#set({ state: "connecting", retryAt: null, reason: null });
    let socket: SocketLike;
    try {
      socket = this.#open(this.url);
    } catch (e) {
      this.#warn("Beam: cannot open the connection to the server", e);
      this.#lost();
      return;
    }
    this.#socket = socket;
    socket.onopen = () => {
      if (this.#socket !== socket) return;
      this.#set({ state: "open", wasOpen: true });
    };
    socket.onmessage = (ev) => {
      if (this.#socket !== socket) return;
      const msg = this.#parse(ev.data);
      if (!msg) return;
      if (msg.type === "refused" && FINAL_REFUSALS.has(msg.reason)) this.#set({ state: "refused", reason: msg.reason });
      for (const listener of this.#messages) listener(msg, ev.data as string);
    };
    socket.onclose = () => {
      if (this.#socket !== socket) return;
      this.#socket = null;
      if (this.#status.state === "refused" || this.#status.state === "closed") return;
      this.#lost();
    };
    // A failed socket also fires `close`, which decides about the retry.
    socket.onerror = () => undefined;
  }

  /** Send a message; `false` when the link is not open (nothing is queued here). */
  send(msg: ClientMsg): boolean {
    return this.sendRaw(JSON.stringify(msg));
  }

  /** Send a message that is JSON text already (as the core's sync client writes them). */
  sendRaw(text: string): boolean {
    if (this.#status.state !== "open" || !this.#socket) return false;
    this.#socket.send(text);
    return true;
  }

  /** The server answered as it should (the model arrived): the backoff starts over. */
  healthy() {
    if (this.#status.state === "open" && this.#status.attempt !== 0) this.#set({ attempt: 0 });
  }

  /** Try again now instead of waiting (the browser is online again, or the user asked). */
  retryNow() {
    if (this.#status.state === "waiting") this.connect();
  }

  /** Drop the link and make it again (the model lost track of the server: a new join asks for what is missing). */
  reconnect() {
    if (this.#status.state !== "open" && this.#status.state !== "connecting") return;
    const socket = this.#socket;
    this.#socket = null;
    socket?.close(4000, "resync");
    this.#lost();
  }

  /** Close on purpose: no more tries. */
  close() {
    this.#cancelRetry();
    const socket = this.#socket;
    this.#socket = null;
    this.#set({ state: "closed", retryAt: null });
    socket?.close(1000, "closed");
  }

  /** The link is gone or could not be made: try again after the backoff. */
  #lost() {
    const attempt = this.#status.attempt + 1;
    const delay = backoff(attempt, this.#random(), this.#first, this.#max);
    this.#retry = this.#timers.setTimeout(() => {
      this.#retry = null;
      this.connect();
    }, delay);
    this.#set({ state: "waiting", attempt, retryAt: this.#timers.now() + delay });
  }

  #cancelRetry() {
    if (this.#retry !== null) this.#timers.clearTimeout(this.#retry);
    this.#retry = null;
  }

  #parse(data: unknown): ServerMsg | null {
    if (typeof data !== "string") {
      this.#warn("Beam: a message from the server is not text", data);
      return null;
    }
    try {
      const msg = JSON.parse(data) as ServerMsg;
      if (msg && typeof msg === "object" && typeof msg.type === "string") return msg;
    } catch {
      // Reported below.
    }
    this.#warn("Beam: unreadable message from the server", data);
    return null;
  }

  #set(change: Partial<LinkStatus>) {
    this.#status = { ...this.#status, ...change };
    const status = this.status;
    for (const listener of this.#statuses) listener(status);
  }
}
