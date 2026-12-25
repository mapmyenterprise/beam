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
//   POST api/models?name=<name>     body: the file's bytes → 201 { id, name, created, role, repaired? }
//   GET  api/models/<id>/authors    200 [{ id, name, former }]: who changed the model
//   GET  api/models/<id>/file       the current file (Archi's format), its version in X-Beam-Version
//   GET/POST api/me/tokens, DELETE api/me/tokens/<id>   access tokens for the REST API (story 65);
//                                   409 too-many-tokens
// Accounts (stories 137, 138; errors carry the server's `error` code in `ApiError.code`):
//   POST api/me/password {current, new}    204 | 403 wrong-password | 400 rules | 429 too-many-attempts
//   GET/POST api/users, PATCH/DELETE api/users/<id>, POST api/users/<id>/password   (administrators;
//                                   409 last-admin, 409 exists)
//   GET api/me/export, api/users/<id>/export (administrators)   what the server has about a user, as JSON (76)
// The server itself, for administrators (stories 74, 170):
//   GET api/status                  how the backups and the audit log are doing
//   GET api/audit?event=&user=&model=&from=&to=&before=   a page of the audit log; api/audit/export: as CSV
// Sharing (story 139):
//   GET api/models/<id>/grants, PUT/DELETE api/models/<id>/grants/<user name>   (owners; 409 last-owner)
//   GET/POST api/models/<id>/invites, DELETE api/models/<id>/invites/<invite>   (owners)
//   POST api/models/<id>/invites/accept {token}   200 the model | 404 invalid-invite | 410 invite-expired,
//                                   invite-used
//
// No DOM: `fetch` is passed in (tested in Node: web/unit/collab-api.test.mjs).

import type { RepairedId } from "../generated/RepairedId";
import type { Role } from "../generated/Role";

export interface Account {
  id: string;
  name: string;
  /** May manage users (the server checks it again with every request). */
  admin: boolean;
}

/** An account as administrators see it (`GET api/users`). */
export interface UserAccount {
  id: string;
  username: string;
  name: string;
  admin: boolean;
  disabled: boolean;
  created: number | null;
  /** ms since 1970; `null` when the user never signed in. */
  lastSignIn: number | null;
}

/** Someone with a role on a model (`GET api/models/<id>/grants`). */
export interface Grant {
  id: string;
  username: string;
  name: string;
  role: Role;
}

/** A link that still works (`GET api/models/<id>/invites`); never has the token. */
export interface Invite {
  id: string;
  role: Role;
  created: number | null;
  createdBy: string;
  expires: number | null;
  once: boolean;
  uses: number;
}

/** An invite just made: the only answer with its token; `path` is relative to the app's root. */
export interface NewInvite extends Invite {
  token: string;
  path: string;
}

/** An access token for the REST API (`GET api/me/tokens`); never has the token itself. */
export interface AccessToken {
  id: string;
  name: string;
  created: number | null;
  expires: number | null;
  /** ms since 1970, to the hour; `null` before the first use. */
  lastUsed: number | null;
  /** It may change models, not only read them. */
  writes: boolean;
}

/** An access token just made: the only answer with the token. */
export interface NewAccessToken extends AccessToken {
  token: string;
}

export interface SharedModel {
  id: string;
  name: string;
  role: Role | null;
  /** When it was put on the server, ms since 1970. */
  created: number | null;
  /** After an upload: the objects of a damaged file that got a new id. */
  repaired?: RepairedId[];
}

/** Someone who changed a shared model; `former`: n of "Former user #n" when the account was deleted. */
export interface Author {
  id: string;
  name: string;
  former: number | null;
}

/** Someone in the audit log; `name` is null for an id the server does not know. */
export interface AuditPerson {
  id: string;
  name: string | null;
  former: number | null;
}

/** `event` and `detail` as in crates/beam-server/src/store/audit.rs. */
export interface AuditEntry {
  seq: number;
  time: number;
  event: string;
  actor: AuditPerson | null;
  user: AuditPerson | null;
  model: { id: string; name: string | null } | null;
  detail: Record<string, string>;
}

/** What is not given does not count. Times in ms since 1970, `to` not included. */
export interface AuditFilter {
  /** Events, separated by commas. */
  event?: string;
  user?: string;
  model?: string;
  from?: number;
  to?: number;
}

/** `GET api/status`; times in ms since 1970. */
export interface ServerStatus {
  backup: {
    configured: boolean;
    lastGood: number | null;
    failure: { time: number; message: string } | null;
    /** Models that could not be read for the last good backup. */
    unreadable: string[];
    warning: "failed" | "old" | "unreadable" | null;
  };
  /** When an entry of the audit log could last not be written, since the server started. */
  auditLost: number | null;
}

/** No server answers (a plain web server or the release ZIP): local-only mode. */
export type Probe = { server: false } | { server: true; account: Account | null };

export type ApiErrorKind = "unauthorized" | "forbidden" | "not-found" | "rate-limited" | "too-large" | "invalid" | "server" | "network";

export class ApiError extends Error {
  readonly kind: ApiErrorKind;
  readonly status: number;
  /** The server's error code (`wrong-password`, `last-admin`, `invite-used`, ...), `null` when it sent none. */
  readonly code: string | null;
  constructor(kind: ApiErrorKind, status: number, message: string, code: string | null = null) {
    super(message);
    this.kind = kind;
    this.status = status;
    this.code = code;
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
  const a = data as { id?: unknown; name?: unknown; username?: unknown; admin?: unknown };
  const id = typeof a.id === "string" ? a.id : "";
  const name = typeof a.name === "string" && a.name ? a.name : typeof a.username === "string" ? a.username : id;
  return { id, name, admin: a.admin === true };
}

const str = (v: unknown) => (typeof v === "string" ? v : "");
const time = (v: unknown) => (typeof v === "number" ? v : null);
const roleOf = (v: unknown): Role => (v === "owner" || v === "editor" ? v : "viewer");

function userAccount(data: unknown): UserAccount {
  const u = data as Record<string, unknown>;
  const a = account(u);
  return {
    id: a.id,
    username: str(u.username) || a.id,
    name: a.name,
    admin: a.admin,
    disabled: u.disabled === true,
    created: time(u.created),
    lastSignIn: time(u.lastSignIn),
  };
}

function grant(data: unknown): Grant {
  const g = data as { user?: Record<string, unknown>; role?: unknown };
  const u = userAccount(g.user ?? {});
  return { id: u.id, username: u.username, name: u.name, role: roleOf(g.role) };
}

function invite(data: unknown): Invite {
  const i = data as Record<string, unknown>;
  return {
    id: str(i.id),
    role: roleOf(i.role),
    created: time(i.created),
    createdBy: str(i.createdBy),
    expires: time(i.expires),
    once: i.once !== false,
    uses: typeof i.uses === "number" ? i.uses : 0,
  };
}

function accessToken(data: unknown): AccessToken {
  const a = data as Record<string, unknown>;
  return {
    id: str(a.id),
    name: str(a.name),
    created: time(a.created),
    expires: time(a.expires),
    lastUsed: time(a.lastUsed),
    writes: Array.isArray(a.scopes) && a.scopes.includes("model:write"),
  };
}

function auditQuery(filter: AuditFilter, more: Record<string, number | null> = {}): string {
  const query = new URLSearchParams();
  for (const [key, value] of Object.entries({ ...filter, ...more })) if (value !== undefined && value !== null) query.set(key, String(value));
  const text = query.toString();
  return text ? `?${text}` : "";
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
      let code: string | null = null;
      const body = (await response.text().catch(() => "")).trim();
      if (body) {
        try {
          const json = JSON.parse(body) as { error?: string; message?: string };
          message = json.message ?? json.error ?? body;
          code = typeof json.error === "string" ? json.error : null;
        } catch {
          message = body;
        }
      }
      throw new ApiError(KINDS[response.status] ?? "server", response.status, message, code);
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
    const body = await response.text();
    return body ? account(JSON.parse(body)) : { id: username, name: username, admin: false };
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
    const data = (await response.json()) as { repaired?: RepairedId[] };
    return { ...sharedModel(data), repaired: Array.isArray(data.repaired) ? data.repaired : [] };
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

  // ───── accounts (stories 137, 138) ─────

  /** Replace the own password; the server ends the user's other sessions. */
  async changePassword(current: string, next: string): Promise<void> {
    await this.#send("me/password", "POST", { current, new: next });
  }

  async tokens(): Promise<AccessToken[]> {
    const data = (await (await this.#call("me/tokens", { headers: { Accept: "application/json" } })).json()) as unknown;
    return Array.isArray(data) ? data.map(accessToken) : [];
  }

  /** A token that reads, with `writes` also changes models, valid `days` days. */
  async createToken({ name, days, writes }: { name: string; days: number; writes: boolean }): Promise<NewAccessToken> {
    const scopes = writes ? ["model:read", "model:write"] : ["model:read"];
    const data = (await (await this.#send("me/tokens", "POST", { name, days, scopes })).json()) as Record<string, unknown>;
    return { ...accessToken(data), token: str(data.token) };
  }

  async revokeToken(id: string): Promise<void> {
    await this.#call(`me/tokens/${encodeURIComponent(id)}`, { method: "DELETE" });
  }

  async users(): Promise<UserAccount[]> {
    const data = (await (await this.#call("users", { headers: { Accept: "application/json" } })).json()) as unknown;
    return Array.isArray(data) ? data.map(userAccount) : [];
  }

  async createUser(user: { username: string; password: string; name: string; admin: boolean }): Promise<UserAccount> {
    return userAccount(await (await this.#send("users", "POST", user)).json());
  }

  /** Change the display name, the administrator flag or whether the user may sign in. */
  async updateUser(id: string, change: { name?: string; admin?: boolean; disabled?: boolean }): Promise<UserAccount> {
    return userAccount(await (await this.#send(`users/${encodeURIComponent(id)}`, "PATCH", change)).json());
  }

  async resetPassword(id: string, password: string): Promise<void> {
    await this.#send(`users/${encodeURIComponent(id)}/password`, "POST", { password });
  }

  /** The history keeps the user as "Former user #n". */
  async deleteUser(id: string): Promise<void> {
    await this.#call(`users/${encodeURIComponent(id)}`, { method: "DELETE" });
  }

  /** What the server has about the user `id`, without one about the caller: a JSON file. */
  async exportUserData(id?: string): Promise<{ name: string; bytes: Uint8Array }> {
    const response = await this.#call(id === undefined ? "me/export" : `users/${encodeURIComponent(id)}/export`);
    const name = dispositionName(response.headers.get("content-disposition")) ?? "beam-data.json";
    return { name, bytes: new Uint8Array(await response.arrayBuffer()) };
  }

  // ───── the server itself, for administrators (stories 74, 170) ─────

  async status(): Promise<ServerStatus> {
    return (await (await this.#call("status", { headers: { Accept: "application/json" } })).json()) as ServerStatus;
  }

  /** A page of the audit log, the newest first; `before`: the `next` of the page before. */
  async audit(filter: AuditFilter, before: number | null): Promise<{ entries: AuditEntry[]; next: number | null; keepDays: number }> {
    const response = await this.#call(`audit${auditQuery(filter, { before })}`, { headers: { Accept: "application/json" } });
    return (await response.json()) as { entries: AuditEntry[]; next: number | null; keepDays: number };
  }

  /** The same as a CSV file; `more`: there are older entries than fit into one. */
  async exportAudit(filter: AuditFilter): Promise<{ bytes: Uint8Array; more: boolean }> {
    const response = await this.#call(`audit/export${auditQuery(filter)}`);
    return { bytes: new Uint8Array(await response.arrayBuffer()), more: response.headers.get("x-beam-more") === "true" };
  }

  // ───── sharing (story 139) ─────

  async grants(model: string): Promise<Grant[]> {
    const data = (await (await this.#call(`models/${encodeURIComponent(model)}/grants`, { headers: { Accept: "application/json" } })).json()) as unknown;
    return Array.isArray(data) ? data.map(grant) : [];
  }

  async setGrant(model: string, username: string, role: Role): Promise<void> {
    await this.#send(`models/${encodeURIComponent(model)}/grants/${encodeURIComponent(username)}`, "PUT", { role });
  }

  async removeGrant(model: string, username: string): Promise<void> {
    await this.#call(`models/${encodeURIComponent(model)}/grants/${encodeURIComponent(username)}`, { method: "DELETE" });
  }

  async invites(model: string): Promise<Invite[]> {
    const data = (await (await this.#call(`models/${encodeURIComponent(model)}/invites`, { headers: { Accept: "application/json" } })).json()) as unknown;
    return Array.isArray(data) ? data.map(invite) : [];
  }

  /** A link for `role` (editor or viewer), valid `days` days; `once`: for one person. */
  async createInvite(model: string, link: { role: Role; days: number; once: boolean }): Promise<NewInvite> {
    const data = (await (await this.#send(`models/${encodeURIComponent(model)}/invites`, "POST", link)).json()) as Record<string, unknown>;
    return { ...invite(data), token: str(data.token), path: str(data.path) };
  }

  async revokeInvite(model: string, id: string): Promise<void> {
    await this.#call(`models/${encodeURIComponent(model)}/invites/${encodeURIComponent(id)}`, { method: "DELETE" });
  }

  /** Use an invite link's token: the signed-in user gets its role. The token goes nowhere else. */
  async acceptInvite(model: string, token: string): Promise<SharedModel> {
    return sharedModel(await (await this.#send(`models/${encodeURIComponent(model)}/invites/accept`, "POST", { token })).json());
  }

  #send(path: string, method: string, body: unknown): Promise<Response> {
    return this.#call(path, { method, headers: { "Content-Type": "application/json", Accept: "application/json" }, body: JSON.stringify(body) });
  }
}
