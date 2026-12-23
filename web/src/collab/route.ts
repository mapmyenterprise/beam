// Where a shared model lives in the address bar (backlog 19.3): `<app>/m/<model id>` opens the model
// from the server; every other address is the local editor as before. The app can sit in a folder
// of a web server (the release ZIP, base "./" in vite.config.ts), so every URL here is relative to
// the app's root, not to the host. index.html sets `<base href>` to that root on a `/m/<id>`
// address, so the app's relative asset URLs still work there.
//
// No DOM (tested in Node: web/unit/collab-api.test.mjs).

export type Route = { kind: "local" } | { kind: "shared"; model: string };

/**
 * `beam-server` puts `<meta name="beam-server">` into the `index.html` it serves (bug 140): only then
 * does the app ask the server anything. A static web server (the release ZIP) serves the file as built.
 */
export function servedByBeam(doc: { querySelector(selector: string): unknown }): boolean {
  return doc.querySelector('meta[name="beam-server"]') !== null;
}

const SHARED = /^(.*\/)m\/([^/]+)\/?$/;

export function routeOf(url: URL): Route {
  const m = SHARED.exec(url.pathname);
  return m ? { kind: "shared", model: decodeURIComponent(m[2]) } : { kind: "local" };
}

/** The app's root: the folder of index.html (`https://host/beam/` for `https://host/beam/m/abc`). */
export function appRoot(url: URL): URL {
  const m = SHARED.exec(url.pathname);
  const path = m ? m[1] : url.pathname.replace(/[^/]*$/, "");
  return new URL(path, url.origin);
}

/** The address of a shared model. */
export function sharedUrl(root: URL, model: string): URL {
  return new URL(`m/${encodeURIComponent(model)}`, root);
}

/** A server endpoint below `api/`. */
export function apiUrl(root: URL, path: string): URL {
  return new URL(`api/${path}`, root);
}

/** The model's WebSocket (`ws:` or `wss:` like the page). */
export function socketUrl(root: URL, model: string): string {
  const url = apiUrl(root, `models/${encodeURIComponent(model)}/ws`);
  url.protocol = url.protocol === "https:" ? "wss:" : "ws:";
  return url.href;
}

/**
 * The token of an invite link: `<app>/m/<id>#invite=<token>` (story 139). It sits in the fragment, so
 * it never reaches a server log or a `Referer`; the app reads it, uses it once and removes it from
 * the address.
 */
export function inviteToken(hash: string): string | null {
  const token = new URLSearchParams(hash.replace(/^#/, "")).get("invite");
  // Whatever it holds goes to the server once, which says whether it is valid.
  return token && token.length <= 256 ? token : null;
}
