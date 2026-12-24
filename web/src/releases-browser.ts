// Releases in IndexedDB (story 56), in a database of their own: a new store in autosave's database
// would need its next version, which waits for every open tab of an older Beam, and an older Beam
// could not open it any more. What is known about a release and its file are two records, so that
// a list does not read the files.

import { done, request } from "./autosave-browser";
import type { Release, ReleaseStore } from "./releases";

const DB = "beam-releases";
const RELEASES = "releases";
const FILES = "files";
const BY_MODEL = "model";
const UNIQUE = "name";

export function idbReleaseStore(): ReleaseStore {
  let db: Promise<IDBDatabase> | null = null;
  const connect = () =>
    new Promise<IDBDatabase>((resolve, reject) => {
      const r = indexedDB.open(DB, 1);
      r.onupgradeneeded = () => {
        const releases = r.result.createObjectStore(RELEASES, { keyPath: "id" });
        releases.createIndex(BY_MODEL, "model");
        // Two tabs cannot both make "Target 2027 1.0".
        releases.createIndex(UNIQUE, ["model", "name", "version"], { unique: true });
        r.result.createObjectStore(FILES, { keyPath: "id" });
      };
      r.onsuccess = () => {
        // A newer Beam in another tab wants to change the database: do not stand in its way.
        r.result.onversionchange = () => {
          r.result.close();
          db = null;
        };
        r.result.onclose = () => (db = null);
        resolve(r.result);
      };
      r.onerror = () => reject(r.error ?? new Error("IndexedDB could not be opened"));
    });
  const open = async () => {
    try {
      return await (db ??= connect());
    } catch (e) {
      // Blocked now may be allowed later: the next call tries again.
      db = null;
      throw e;
    }
  };
  /** One transaction over both stores: all of `work` or nothing. */
  async function write(work: (releases: IDBObjectStore, files: IDBObjectStore) => void) {
    const tx = (await open()).transaction([RELEASES, FILES], "readwrite");
    const finished = done(tx);
    try {
      work(tx.objectStore(RELEASES), tx.objectStore(FILES));
    } catch (e) {
      tx.abort();
      await finished.catch(() => undefined);
      throw e;
    }
    await finished;
  }
  return {
    async list(model) {
      return (await request((await open()).transaction(RELEASES).objectStore(RELEASES).index(BY_MODEL).getAll(model))) as Release[];
    },
    async file(id) {
      const found = (await request((await open()).transaction(FILES).objectStore(FILES).get(id))) as { bytes: Uint8Array } | undefined;
      return found?.bytes ?? null;
    },
    add: (release, bytes) =>
      write((releases, files) => {
        releases.add(release);
        files.add({ id: release.id, bytes });
      }),
    async update(id, change) {
      let found = false;
      await write((releases) => {
        const read = releases.get(id) as IDBRequest<Release | undefined>;
        read.onsuccess = () => {
          if (!read.result) return;
          found = true;
          releases.put(change(read.result));
        };
      });
      return found;
    },
    remove: (id) =>
      write((releases, files) => {
        releases.delete(id);
        files.delete(id);
      }),
  };
}
