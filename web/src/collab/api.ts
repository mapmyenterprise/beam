// The Beam server's REST side as the browser uses it (backlog 19.3, server stories 69, 70, 71):
// is there a server, who is signed in, sign in and out, the shared models (list, upload an
// .archimate as a new one, download the current file). The session is a cookie the server sets;
// every request sends it (same origin).
//
// Endpoints of `beam-server` (crates/beam-server/src/api.rs), relative to the app's root; errors
// are `{ error: <code>, message }`:
//   GET  api/me                     200 { id, username, name, admin } | 401 not signed in |
//                                   anything else (404, index.html of a plain web server): no server
//   POST api/login {username, password}  200 the user and the session cookie | 401 | 429 too many tries
//   POST api/logout                 204
//   GET  api/models                 200 [{ id, name, created, role }]
//   POST api/models?name=<name>     body: the file's bytes → 201 { id, name, created, role }
//   GET  api/models/<id>/authors    200 [{ id, name, former }]: who changed the model
//   GET  api/models/<id>/file       the current file (Archi's format), its version in X-Beam-Version
//
// No DOM: `fetch` is passed in (tested in Node: web/unit/collab-api.test.mjs).

import type { Role } from "../generated/Role";

export interface Account {
  id: string;
  name: string;
}

export interface SharedModel {
  id: string;
  name: string;
  role: Role | null;
  /** When it was put on the server, ms since 1970. */
  created: number | null;
}

/** Someone who changed a shared model; `former`: n of "Former user #n" when the account was deleted. */
export interface Author {
  id: string;
  name: string;
  former: number | null;
}

/** No server answers (a plain web server or the release ZIP): local-only mode. */
export type Probe = { server: false } | { server: true; account: Account | null };

export type ApiErrorKind = "unauthorized" | "forbidden" | "not-found" | "rate-limited" | "too-large" | "invalid" | "server" | "network";

export class ApiError extends Error {
  readonly kind: ApiErrorKind;
  readonly status: number;
  constructor(kind: ApiErrorKind, status: number, message: string) {
    super(message);
    this.kind = kind;
    this.status = status;
  }
}

type Fetch = (input: string, init?: RequestInit) => Promise<Response>;

const KINDS: Record<number, ApiErrorKind> = {
  400: "invalid",
  401: "unauthorized",
  403: "forbidden",
  404: "not-found",
  413: "too-large",
  422: "invalid",
  429: "rate-limited",
};

function account(data: unknown): Account {
  const a = data as { id?: unknown; name?: unknown; username?: unknown };
  const id = typeof a.id === "string" ? a.id : "";
  const name = typeof a.name === "string" && a.name ? a.name : typeof a.username === "string" ? a.username : id;
  return { id, name };
}

function sharedModel(data: unknown): SharedModel {
  const m = data as { id?: unknown; name?: unknown; role?: unknown; created?: unknown };
  return {
    id: typeof m.id === "string" ? m.id : "",
    name: typeof m.name === "string" ? m.name : "",
    role: m.role === "owner" || m.role === "editor" || m.role === "viewer" ? m.role : null,
    created: typeof m.created === "number" ? m.created : null,
  };
}

/** The file name from a Content-Disposition header, if it has one. */
export function dispositionName(header: string | null): string | null {
  if (!header) return null;
  const star = /filename\*\s*=\s*(?:UTF-8|utf-8)''([^;]+)/.exec(header);
  if (star) return decodeURIComponent(star[1].trim());
  const plain = /filename\s*=\s*"?([^";]+)"?/.exec(header);
  return plain ? plain[1].trim() : null;
}

export class ServerApi {
  readonly root: URL;
  #fetch: Fetch;

  constructor(root: URL, fetchImpl: Fetch = (input, init) => fetch(input, init)) {
    this.root = root;
    this.#fetch = fetchImpl;
  }

  #url(path: string): string {
    return new URL(`api/${path}`, this.root).href;
  }

  async #call(path: string, init: RequestInit = {}): Promise<Response> {
    let response: Response;
    try {
      response = await this.#fetch(this.#url(path), { credentials: "same-origin", ...init });
    } catch (e) {
      throw new ApiError("network", 0, e instanceof Error ? e.message : String(e));
    }
    if (!response.ok) {
      let message = response.statusText;
      const body = (await response.text().catch(() => "")).trim();
      if (body) {
        try {
          const json = JSON.parse(body) as { error?: string; message?: string };
          message = json.message ?? json.error ?? body;
        } catch {
          message = body;
        }
      }
      throw new ApiError(KINDS[response.status] ?? "server", response.status, message);
    }
    return response;
  }

  /** Is a Beam server behind this app, and who is signed in? Never throws. */
  async probe(): Promise<Probe> {
    let response: Response;
    try {
      response = await this.#fetch(this.#url("me"), { credentials: "same-origin", headers: { Accept: "application/json" } });
    } catch {
      return { server: false };
    }
    if (response.status === 401) return { server: true, account: null };
    if (!response.ok || !(response.headers.get("content-type") ?? "").includes("json")) return { server: false };
    try {
      return { server: true, account: account(await response.json()) };
    } catch {
      return { server: false };
    }
  }

  async login(username: string, password: string): Promise<Account> {
    const response = await this.#call("login", {
      method: "POST",
      headers: { "Content-Type": "application/json", Accept: "application/json" },
      body: JSON.stringify({ username, password }),
    });
    const text = await response.text();
    return text ? account(JSON.parse(text)) : { id: username, name: username };
  }

  async logout(): Promise<void> {
    await this.#call("logout", { method: "POST" });
  }

  async models(): Promise<SharedModel[]> {
    const data = (await (await this.#call("models", { headers: { Accept: "application/json" } })).json()) as unknown;
    return Array.isArray(data) ? data.map(sharedModel) : [];
  }

  /**
   * A new shared model from an .archimate file (plain XML or Archi's archive), this user its
   * owner. `name` for the list; without it the server takes the model's own name.
   */
  async upload(bytes: Uint8Array, name?: string): Promise<SharedModel> {
    const query = name?.trim() ? `?name=${encodeURIComponent(name.trim())}` : "";
    const response = await this.#call(`models${query}`, {
      method: "POST",
      headers: { "Content-Type": "application/octet-stream", Accept: "application/json" },
      body: bytes as BlobPart as BodyInit,
    });
    return sharedModel(await response.json());
  }

  async authors(id: string): Promise<Author[]> {
    return (await (await this.#call(`models/${encodeURIComponent(id)}/authors`, { headers: { Accept: "application/json" } })).json()) as Author[];
  }

  /** The current file of a shared model as the server writes it, and its version. */
  async download(id: string): Promise<{ name: string | null; version: number | null; bytes: Uint8Array }> {
    const response = await this.#call(`models/${encodeURIComponent(id)}/file`);
    const version = Number(response.headers.get("x-beam-version") ?? NaN);
    return {
      name: dispositionName(response.headers.get("content-disposition")),
      version: Number.isFinite(version) ? version : null,
      bytes: new Uint8Array(await response.arrayBuffer()),
    };
  }
}
