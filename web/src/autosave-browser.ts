// The browser side of autosave (backlog 52): working copies in IndexedDB, which every target
// browser has (OPFS would need a worker for Safari), and one Web Lock per copy (REL-5).

import { COPY_KIND, type CopyLocks, type CopyMeta, type CopyStore, type StoredCopy } from "./autosave";

const DB = "beam";
const COPIES = "copies";
const BASES = "bases";
const JOURNAL = "journal";

function request<T>(r: IDBRequest<T>): Promise<T> {
  return new Promise((resolve, reject) => {
    r.onsuccess = () => resolve(r.result);
    r.onerror = () => reject(r.error ?? new Error("IndexedDB request failed"));
  });
}

function done(tx: IDBTransaction): Promise<void> {
  return new Promise((resolve, reject) => {
    tx.oncomplete = () => resolve();
    // A full storage aborts the transaction with a QuotaExceededError.
    tx.onabort = () => reject(tx.error ?? new DOMException("IndexedDB transaction aborted", "AbortError"));
    tx.onerror = () => reject(tx.error ?? new Error("IndexedDB transaction failed"));
  });
}

/** Journal keys of a copy: `[id, seq]`, from `from` to `to`. */
const journalRange = (id: string, from: number, to: number) => IDBKeyRange.bound([id, from], [id, to]);

export function idbStore(): CopyStore {
  let db: Promise<IDBDatabase> | null = null;
  const open = () =>
    (db ??= new Promise((resolve, reject) => {
      const r = indexedDB.open(DB, 1);
      r.onupgradeneeded = () => {
        r.result.createObjectStore(COPIES, { keyPath: "id" });
        r.result.createObjectStore(BASES, { keyPath: "id" });
        r.result.createObjectStore(JOURNAL, { keyPath: ["copy", "seq"] });
      };
      r.onsuccess = () => resolve(r.result);
      r.onerror = () => {
        db = null;
        reject(r.error ?? new Error("IndexedDB could not be opened"));
      };
    }));
  return {
    async list() {
      const all = (await request((await open()).transaction(COPIES).objectStore(COPIES).getAll())) as CopyMeta[];
      return all.filter((m) => m.kind === COPY_KIND);
    },
    async read(id): Promise<StoredCopy | null> {
      const tx = (await open()).transaction([COPIES, BASES, JOURNAL]);
      const [meta, base, entries] = (await Promise.all([
        request(tx.objectStore(COPIES).get(id)),
        request(tx.objectStore(BASES).get(id)),
        request(tx.objectStore(JOURNAL).getAll(journalRange(id, -Infinity, Infinity))),
      ])) as [CopyMeta | undefined, { bytes: Uint8Array } | undefined, { seq: number; json: string }[]];
      if (!meta || !base) return null;
      return { meta, base: base.bytes, journal: entries.filter((e) => e.seq > meta.baseVersion).map((e) => e.json) };
    },
    async write(meta, change) {
      const tx = (await open()).transaction([COPIES, BASES, JOURNAL], "readwrite");
      const finished = done(tx);
      try {
        tx.objectStore(COPIES).put(meta);
        const journal = tx.objectStore(JOURNAL);
        if (change.base) {
          tx.objectStore(BASES).put({ id: meta.id, bytes: change.base });
          journal.delete(journalRange(meta.id, -Infinity, meta.baseVersion));
        }
        for (const e of change.journal ?? []) journal.put({ copy: meta.id, seq: e.seq, json: e.json });
      } catch (e) {
        tx.abort();
        await finished.catch(() => undefined);
        throw e;
      }
      await finished;
    },
    async remove(id) {
      const tx = (await open()).transaction([COPIES, BASES, JOURNAL], "readwrite");
      tx.objectStore(COPIES).delete(id);
      tx.objectStore(BASES).delete(id);
      tx.objectStore(JOURNAL).delete(journalRange(id, -Infinity, Infinity));
      await done(tx);
    },
  };
}

const LOCK_PREFIX = "beam-copy-";

export function webLocks(): CopyLocks {
  const releases = new Map<string, () => void>();
  const locks = typeof navigator !== "undefined" ? navigator.locks : undefined;
  return {
    acquire(id, waitMs) {
      // Without Web Locks (an old browser) nothing guards the copy; every target browser has them.
      if (!locks) return Promise.resolve(true);
      return new Promise((resolve) => {
        const options: LockOptions = waitMs > 0 ? { signal: AbortSignal.timeout(waitMs) } : { ifAvailable: true };
        locks
          .request(LOCK_PREFIX + id, options, (lock) => {
            if (!lock) return resolve(false);
            resolve(true);
            return new Promise<void>((release) => releases.set(id, release));
          })
          .catch(() => resolve(false));
      });
    },
    release(id) {
      releases.get(id)?.();
      releases.delete(id);
    },
    async held() {
      if (!locks) return new Set(releases.keys());
      const state = await locks.query();
      return new Set((state.held ?? []).flatMap((l) => (l.name?.startsWith(LOCK_PREFIX) ? [l.name.slice(LOCK_PREFIX.length)] : [])));
    },
  };
}
