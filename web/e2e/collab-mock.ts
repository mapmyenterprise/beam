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
  /** The largest message the server says it takes. */
  maxMessage?: number;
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
  /** Paths of every request with `api/` in it, and of every WebSocket the page opened. */
  readonly requested: string[] = [];
  /** Requests for assets below /m/ (a page without its <base>): none expected. */
  readonly misplaced: string[] = [];
  readonly socketPaths: string[] = [];

  constructor(page: Page, options: MockOptions = {}) {
    this.page = page;
    this.o = { model: "m-1", file: BASIC, version: 3, you: ME, peers: [], signedIn: true, password: "secret", maxMessage: 8 << 20, ...options };
    this.signedIn = this.o.signedIn;
  }

  async install() {
    // As beam-server answers (crates/beam-server/src/api.rs): errors are `{ error, message }`.
    const account = { id: this.o.you.user, username: "peter", name: this.o.you.name, admin: false };
    // Exact paths at the root: under /m/<id> a relative "api/me" would go to /m/api/me, which a
    // real server answers with index.html, and these routes must not hide that.
    const at = (path: string) => (url: URL) => url.pathname === path;
    this.page.on("request", (r) => {
      if (r.url().includes("api/")) this.requested.push(new URL(r.url()).pathname);
      if (r.url().includes("/m/assets/")) this.misplaced.push(new URL(r.url()).pathname);
    });
    // beam-server marks the index.html it serves (bug 140), and at /m/<id> gives it a <base>, so that
    // the browser's preload scanner does not ask for /m/assets/…; so does the stand-in.
    await this.page.route(
      (url) => !url.pathname.includes(".") && !url.pathname.startsWith("/api/"),
      async (route) => {
        if (route.request().resourceType() !== "document") return route.fallback();
        const response = await route.fetch();
        const base = /\/m\/[^/]+$/.test(new URL(route.request().url()).pathname) ? '<base href="../">' : "";
        const html = (await response.text()).replace("<head>", `<head><meta name="beam-server" content="1">${base}`);
        await route.fulfill({ response, body: html });
      },
    );
    await this.page.route(at("/api/me"), (route) =>
      this.signedIn ? route.fulfill({ json: account }) : route.fulfill({ status: 401, json: { error: "unauthenticated", message: "Sign in first" } }),
    );
    await this.page.route(at("/api/login"), async (route) => {
      const body = route.request().postDataJSON() as { username: string; password: string };
      this.logins++;
      if (body.password !== this.o.password)
        return route.fulfill({ status: 401, json: { error: "invalid-credentials", message: "Wrong user name or password" } });
      this.signedIn = true;
      return route.fulfill({ json: account });
    });
    await this.page.route(at("/api/logout"), (route) => {
      this.signedIn = false;
      return route.fulfill({ status: 204 });
    });
    await this.page.routeWebSocket(
      (url) => /^\/api\/models\/[^/]+\/ws$/.test(url.pathname),
      (ws) => {
        this.socketPaths.push(new URL(ws.url()).pathname);
        if (this.offline) return void ws.close({ code: 4001, reason: "offline" });
        this.sockets.push(ws);
        ws.onMessage((data) => {
          const msg = JSON.parse(String(data)) as ClientMsg;
          this.received.push(msg);
          if (msg.type === "join") this.answerJoin(ws, msg);
        });
      },
    );
  }

  /** `joined` with the peers, then the snapshot (or a catch-up for a reconnect at the current version). */
  answerJoin(ws: WebSocketRoute, msg: Extract<ClientMsg, { type: "join" }>) {
    if (msg.model !== this.o.model) return this.sendTo(ws, { type: "refused", reason: "not-found" });
    this.sendTo(ws, { type: "joined", you: this.o.you, peers: [{ peer: this.o.you, presence: presence({}) }, ...this.o.peers], maxMessage: this.o.maxMessage });
    if (msg.version === this.o.version) this.sendTo(ws, { type: "catchup", transactions: [] });
    else this.sendTo(ws, { type: "snapshot", version: this.o.version, file: this.o.file.toString("base64"), mark: `tx-${this.o.version}@1` });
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
