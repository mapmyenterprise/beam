// The Beam server's REST side as the browser uses it (backlog 19.3, server stories 69, 70, 71):
// is there a server, who is signed in, sign in and out, the shared models (list, upload an
// .archimate as a new one, download the current file). The session is a cookie the server sets;
// every request sends it (same origin).
//
// Endpoints (relative to the app's root):
//   GET  api/me                     200 the account | 401 not signed in | anything else: no server
//   POST api/login {username, password}  200 the account | 401 wrong name or password | 429 too many tries
//   POST api/logout
//   GET  api/models                 200 [{ id, name, role, version?, updated? }]
//   POST api/models?name=<file>     body: the file's bytes → 200/201 { id, name, … }
//   GET  api/models/<id>/file       the current file (Archi's format)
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
  /** The model's version (number of committed transactions), if the server says. */
  version: number | null;
  /** Last change, ms since 1970, if the server says. */
  updated: number | null;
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
  const d = (data as { user?: unknown })?.user ?? data;
  const a = d as { id?: unknown; name?: unknown; username?: unknown };
  const id = typeof a.id === "string" ? a.id : typeof a.username === "string" ? a.username : "";
  const name = typeof a.name === "string" && a.name ? a.name : typeof a.username === "string" ? a.username : id;
  return { id, name };
}

function sharedModel(data: unknown): SharedModel {
  const m = data as { id?: unknown; name?: unknown; role?: unknown; version?: unknown; updated?: unknown };
  return {
    id: typeof m.id === "string" ? m.id : typeof m.id === "number" ? String(m.id) : "",
    name: typeof m.name === "string" ? m.name : "",
    role: m.role === "owner" || m.role === "editor" || m.role === "viewer" ? m.role : null,
    version: typeof m.version === "number" ? m.version : null,
    updated: typeof m.updated === "number" ? m.updated : typeof m.updated === "string" ? Date.parse(m.updated) || null : null,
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
    const list = Array.isArray(data) ? data : ((data as { models?: unknown[] }).models ?? []);
    return list.map(sharedModel);
  }

  /** A new shared model from an .archimate file (plain XML or Archi's archive). */
  async upload(fileName: string, bytes: Uint8Array): Promise<SharedModel> {
    const response = await this.#call(`models?name=${encodeURIComponent(fileName)}`, {
      method: "POST",
      headers: { "Content-Type": "application/octet-stream", Accept: "application/json" },
      body: bytes as BlobPart as BodyInit,
    });
    return sharedModel(await response.json());
  }

  /** The current file of a shared model, as the server writes it. */
  async download(id: string): Promise<{ name: string | null; bytes: Uint8Array }> {
    const response = await this.#call(`models/${encodeURIComponent(id)}/file`);
    return { name: dispositionName(response.headers.get("content-disposition")), bytes: new Uint8Array(await response.arrayBuffer()) };
  }
}
