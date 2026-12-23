// Presence in a shared model (backlog 19.5, docs/collaboration-concept.md §4): who else is on the
// model, which view each one looks at, what they selected, where their pointer is and what they are
// dragging. Never stored, never in the log. `PresenceBoard` keeps what the server tells; it answers
// the questions the UI asks (avatars, outlines on the open view, dots in the model tree, pointers,
// drag previews). `PresenceSender` sends this client's own presence at most ten times a second.
//
// No DOM and only type imports (tested in Node: web/unit/collab-presence.test.mjs).

import type { Peer } from "../generated/Peer";
import type { Presence } from "../generated/Presence";
import type { ServerMsg } from "../generated/ServerMsg";
import type { Timers } from "./connection";

/** Another connection to the model and what it does. */
export interface Other {
  peer: Peer;
  presence: Presence;
}

/** The figures and connections of the open view that the board needs. */
export interface ViewShape {
  id: string;
  nodes: { id: string; element_id: string | null }[];
  connections: { id: string; relationship_id: string | null }[];
}

export const NO_PRESENCE: Presence = { view: null, selection: [], pointer: null, dragging: null };

type Listener = () => void;

export class PresenceBoard {
  #you: Peer | null = null;
  /** By session, in the order they came. */
  #others = new Map<string, Other>();
  #listeners = new Set<Listener>();

  /** This connection, once the server answered `join`. */
  get you(): Peer | null {
    return this.#you;
  }

  /** The other connections (other people, and this user's other tabs). */
  others(): Other[] {
    return [...this.#others.values()];
  }

  /** Call `listener` after every change; returns the function that stops it. */
  subscribe(listener: Listener): () => void {
    this.#listeners.add(listener);
    return () => this.#listeners.delete(listener);
  }

  /** Take in a message from the server; `true` when it was about presence. */
  receive(msg: ServerMsg): boolean {
    switch (msg.type) {
      case "joined":
        this.#you = msg.you;
        this.#others = new Map(
          msg.peers.filter((p) => p.peer.session !== msg.you.session).map((p) => [p.peer.session, { peer: p.peer, presence: p.presence }]),
        );
        break;
      case "peerJoined":
        if (msg.peer.session === this.#you?.session) return true;
        this.#others.set(msg.peer.session, { peer: msg.peer, presence: this.#others.get(msg.peer.session)?.presence ?? NO_PRESENCE });
        break;
      case "peerLeft":
        if (!this.#others.delete(msg.session)) return true;
        break;
      case "presence": {
        const other = this.#others.get(msg.session);
        if (!other) return true;
        other.presence = msg.presence;
        break;
      }
      default:
        return false;
    }
    this.#emit();
    return true;
  }

  /** The link is gone: what others do is unknown until the next `joined`. */
  clear() {
    if (this.#others.size === 0) return;
    this.#others.clear();
    this.#emit();
  }

  /** The name of a user id (the author of a transaction), if someone with it is or was here. */
  nameOf(user: string): string | null {
    if (this.#you?.user === user) return this.#you.name;
    for (const o of this.#others.values()) if (o.peer.user === user) return o.peer.name;
    return null;
  }

  /**
   * One entry per person for the avatars: this user first, then the others in the order they came.
   * A person with several tabs is shown once, with the views of all of them.
   */
  people(): { peer: Peer; you: boolean; views: string[] }[] {
    const people = new Map<string, { peer: Peer; you: boolean; views: string[] }>();
    if (this.#you) people.set(this.#you.user, { peer: this.#you, you: true, views: [] });
    for (const o of this.#others.values()) {
      const person = people.get(o.peer.user) ?? { peer: o.peer, you: false, views: [] };
      if (o.presence.view && !person.views.includes(o.presence.view)) person.views.push(o.presence.view);
      people.set(o.peer.user, person);
    }
    return [...people.values()];
  }

  /** Views others have open, each with who has it open (for the dots in the model tree). */
  viewsOpen(): Map<string, Peer[]> {
    const views = new Map<string, Peer[]>();
    for (const o of this.#others.values()) {
      const view = o.presence.view;
      if (!view) continue;
      const peers = views.get(view) ?? [];
      if (!peers.some((p) => p.user === o.peer.user)) peers.push(o.peer);
      views.set(view, peers);
    }
    return views;
  }

  /**
   * Figures and connections of `view` that others selected, each with who selected it: the ones
   * they selected on the view itself, and the ones showing a concept they selected in the tree.
   */
  outlines(view: ViewShape): Map<string, Peer[]> {
    const outlined = new Map<string, Peer[]>();
    const add = (id: string, peer: Peer) => {
      const peers = outlined.get(id) ?? [];
      if (!peers.some((p) => p.session === peer.session)) peers.push(peer);
      outlined.set(id, peers);
    };
    for (const o of this.#others.values()) {
      if (o.presence.selection.length === 0) continue;
      const chosen = new Set(o.presence.selection);
      for (const n of view.nodes) if (chosen.has(n.id) || (n.element_id !== null && chosen.has(n.element_id))) add(n.id, o.peer);
      for (const c of view.connections) if (chosen.has(c.id) || (c.relationship_id !== null && chosen.has(c.relationship_id))) add(c.id, o.peer);
    }
    return outlined;
  }

  /** Pointers of others on `view` (view coordinates). */
  pointers(view: string): { peer: Peer; x: number; y: number }[] {
    return this.others()
      .filter((o) => o.presence.view === view && o.presence.pointer)
      .map((o) => ({ peer: o.peer, x: o.presence.pointer![0], y: o.presence.pointer![1] }));
  }

  /** Moves others are dragging on `view` right now, before they commit them. */
  dragging(view: string): { peer: Peer; ids: string[]; dx: number; dy: number }[] {
    return this.others()
      .filter((o) => o.presence.view === view && o.presence.dragging && o.presence.dragging.ids.length > 0)
      .map((o) => ({ peer: o.peer, ...o.presence.dragging! }));
  }

  #emit() {
    for (const listener of this.#listeners) listener();
  }
}

const samePresence = (a: Presence, b: Presence) => JSON.stringify(a) === JSON.stringify(b);

/** At most this often (ms): about ten times a second (concept §4). */
export const PRESENCE_INTERVAL = 100;

/**
 * This client's presence, sent at most once per `interval`: a change sends at once if the last one
 * went out long enough ago, else the newest state goes out when the interval is over (trailing).
 * Equal states are not sent again.
 */
export class PresenceSender {
  #send: (presence: Presence) => boolean;
  #timers: Timers;
  #interval: number;
  #current: Presence = NO_PRESENCE;
  #sent: Presence | null = null;
  #lastSent = -Infinity;
  #timer: unknown = null;

  /** `send` gives `false` when it could not send (offline): the state goes out after `resend`. */
  constructor(send: (presence: Presence) => boolean, timers: Timers, interval = PRESENCE_INTERVAL) {
    this.#send = send;
    this.#timers = timers;
    this.#interval = interval;
  }

  get current(): Presence {
    return this.#current;
  }

  /** Change some fields of this client's presence. */
  update(change: Partial<Presence>) {
    this.#current = { ...this.#current, ...change };
    this.#schedule();
  }

  /** The server forgot this client's presence (a new connection): send it again. */
  resend() {
    this.#sent = null;
    this.#schedule();
  }

  /** Stop the trailing send (the model was left). */
  stop() {
    if (this.#timer !== null) this.#timers.clearTimeout(this.#timer);
    this.#timer = null;
  }

  #schedule() {
    if (this.#timer !== null) return;
    if (this.#sent && samePresence(this.#sent, this.#current)) return;
    const wait = this.#lastSent + this.#interval - this.#timers.now();
    if (wait <= 0) this.#flush();
    else
      this.#timer = this.#timers.setTimeout(() => {
        this.#timer = null;
        this.#flush();
      }, wait);
  }

  #flush() {
    if (this.#sent && samePresence(this.#sent, this.#current)) return;
    const presence = this.#current;
    if (!this.#send(presence)) return;
    this.#sent = presence;
    this.#lastSent = this.#timers.now();
  }
}
