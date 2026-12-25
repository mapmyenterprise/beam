// The browser side of autosave (backlog 52): working copies in IndexedDB, which every target
// browser has (OPFS would need a worker for Safari), and one Web Lock per copy (REL-5).

import { COPY_KIND, type CopyLocks, type CopyMeta, type CopyStore, type StoredCopy } from "./autosave";
import type { KeptFile } from "./model-file";

const DB = "beam";
const COPIES = "copies";
const BASES = "bases";
const JOURNAL = "journal";
/**
 * The files the copies belong to (story 63), by the copy's id, in a database of their own that is read only
 * when a copy is opened: some Chromium versions crash when a private window reads a file handle from IndexedDB.
 */
const FILES_DB = "beam-files";
const FILES = "files";

export function request<T>(r: IDBRequest<T>): Promise<T> {
  return new Promise((resolve, reject) => {
    r.onsuccess = () => resolve(r.result);
    r.onerror = () => reject(r.error ?? new Error("IndexedDB request failed"));
  });
}

export function done(tx: IDBTransaction): Promise<void> {
  return new Promise((resolve, reject) => {
    tx.oncomplete = () => resolve();
    // A full storage aborts the transaction with a QuotaExceededError.
    tx.onabort = () => reject(tx.error ?? new DOMException("IndexedDB transaction aborted", "AbortError"));
    tx.onerror = () => reject(tx.error ?? new Error("IndexedDB transaction failed"));
  });
}

/** Journal keys of a copy: `[id, seq]`, from `from` to `to`. */
const journalRange = (id: string, from: number, to: number) => IDBKeyRange.bound([id, from], [id, to]);

function fileStore() {
  let db: Promise<IDBDatabase> | null = null;
  const open = () =>
    (db ??= new Promise((resolve, reject) => {
      const r = indexedDB.open(FILES_DB, 1);
      r.onupgradeneeded = () => void r.result.createObjectStore(FILES);
      r.onsuccess = () => resolve(r.result);
      r.onerror = () => {
        db = null;
        reject(r.error ?? new Error("IndexedDB could not be opened"));
      };
    }));
  /** What is stored, as far as this page knows: most writes of a copy change nothing here. */
  const stored = new Map<string, KeptFile | null>();
  return {
    async read(id: string): Promise<KeptFile | null> {
      const file = ((await request((await open()).transaction(FILES).objectStore(FILES).get(id))) as KeptFile | undefined) ?? null;
      stored.set(id, file);
      return file;
    },
    async write(id: string, file: KeptFile | null) {
      if (stored.get(id) === file) return;
      const tx = (await open()).transaction(FILES, "readwrite");
      if (file) tx.objectStore(FILES).put(file, id);
      else tx.objectStore(FILES).delete(id);
      await done(tx);
      stored.set(id, file);
    },
  };
}

export function idbStore(): CopyStore {
  const files = fileStore();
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
      return { meta: { ...meta, file: await files.read(id) }, base: base.bytes, journal: entries.map((e) => e.json) };
    },
    async write({ file, ...meta }, change) {
      // Before the copy: the copy never says "saved" about a file that is not kept.
      await files.write(meta.id, file ?? null);
      const tx = (await open()).transaction([COPIES, BASES, JOURNAL], "readwrite");
      const finished = done(tx);
      try {
        tx.objectStore(COPIES).put(meta);
        const journal = tx.objectStore(JOURNAL);
        // A new base leaves the journal whole: the entries before it are the history (24).
        if (change.base) tx.objectStore(BASES).put({ id: meta.id, bytes: change.base });
        for (const e of change.journal ?? []) journal.put({ copy: meta.id, seq: e.seq, json: e.json });
      } catch (e) {
        tx.abort();
        await finished.catch(() => undefined);
        throw e;
      }
      await finished;
    },
    async remove(id) {
      await files.write(id, null);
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
