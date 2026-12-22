// A stand-in for the Beam server in one page (backlog 19.3, 19.5): the REST endpoints and the
// model's WebSocket, answered by the test through Playwright's request and WebSocket routing. It
// speaks the protocol of `archimate_core::sync` with the generated types, so the UI can be tested
// without starting `beam-server`; collab-server.spec.ts runs two browsers against the real one.
import { readFileSync } from "node:fs";
import type { Page, WebSocketRoute } from "@playwright/test";
import type { ClientMsg } from "../src/generated/ClientMsg";
import type { Peer } from "../src/generated/Peer";
import type { PeerState } from "../src/generated/PeerState";
import type { Presence } from "../src/generated/Presence";
import type { ServerMsg } from "../src/generated/ServerMsg";

export const BASIC = readFileSync(new URL("../../tests/fixtures/basic.archimate", import.meta.url));

export const peer = (session: string, user: string, name: string, color: string, role: Peer["role"] = "editor"): Peer => ({ session, user, name, color, role });
export const ME = peer("s-me", "u-peter", "Peter Steinbacher", "#2563eb", "owner");
export const ANNA = peer("s-anna", "u-anna", "Anna Berg", "#e11d48");
export const presence = (p: Partial<Presence>): Presence => ({ view: null, selection: [], pointer: null, dragging: null, ...p });

export interface MockOptions {
  model?: string;
  file?: Buffer;
  version?: number;
  you?: Peer;
  peers?: PeerState[];
  /** Signed in from the start (else the first `api/me` says 401 until a login). */
  signedIn?: boolean;
  password?: string;
}

export class MockServer {
  readonly page: Page;
  readonly o: Required<MockOptions>;
  /** Every message the client sent, in order. */
  readonly received: ClientMsg[] = [];
  readonly sockets: WebSocketRoute[] = [];
  signedIn: boolean;
  logins = 0;
  /** New connections are closed at once (the server is unreachable). */
  offline = false;

  constructor(page: Page, options: MockOptions = {}) {
    this.page = page;
    this.o = { model: "m-1", file: BASIC, version: 3, you: ME, peers: [], signedIn: true, password: "secret", ...options };
    this.signedIn = this.o.signedIn;
  }

  async install() {
    const account = { id: this.o.you.user, name: this.o.you.name };
    await this.page.route("**/api/me", (route) =>
      this.signedIn ? route.fulfill({ json: account }) : route.fulfill({ status: 401, contentType: "application/json", body: '{"error":"not signed in"}' }),
    );
    await this.page.route("**/api/login", async (route) => {
      const body = route.request().postDataJSON() as { username: string; password: string };
      this.logins++;
      if (body.password !== this.o.password) return route.fulfill({ status: 401, json: { error: "invalid credentials" } });
      this.signedIn = true;
      return route.fulfill({ json: account });
    });
    await this.page.route("**/api/logout", (route) => {
      this.signedIn = false;
      return route.fulfill({ status: 204 });
    });
    await this.page.routeWebSocket(/\/api\/models\/[^/]+\/ws$/, (ws) => {
      if (this.offline) return void ws.close({ code: 4001, reason: "offline" });
      this.sockets.push(ws);
      ws.onMessage((data) => {
        const msg = JSON.parse(String(data)) as ClientMsg;
        this.received.push(msg);
        if (msg.type === "join") this.answerJoin(ws, msg);
      });
    });
  }

  /** `joined` with the peers, then the snapshot (or a catch-up for a reconnect at the current version). */
  answerJoin(ws: WebSocketRoute, msg: Extract<ClientMsg, { type: "join" }>) {
    if (msg.model !== this.o.model) return this.sendTo(ws, { type: "refused", reason: "unknown model" });
    this.sendTo(ws, { type: "joined", you: this.o.you, peers: [{ peer: this.o.you, presence: presence({}) }, ...this.o.peers] });
    if (msg.version === this.o.version) this.sendTo(ws, { type: "catchup", transactions: [] });
    else this.sendTo(ws, { type: "snapshot", version: this.o.version, file: this.o.file.toString("base64") });
  }

  sendTo(ws: WebSocketRoute, msg: ServerMsg) {
    ws.send(JSON.stringify(msg));
  }

  /** Send to the open connection. */
  send(msg: ServerMsg) {
    this.sendTo(this.sockets[this.sockets.length - 1], msg);
  }

  /** The server goes away: the open connection closes, and new ones fail until `offline` is cleared. */
  async drop() {
    this.offline = true;
    await this.sockets[this.sockets.length - 1].close({ code: 4000, reason: "gone" });
  }

  of<T extends ClientMsg["type"]>(type: T): Extract<ClientMsg, { type: T }>[] {
    return this.received.filter((m): m is Extract<ClientMsg, { type: T }> => m.type === type);
  }
}
