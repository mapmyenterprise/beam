// Autosave and the local model library (backlog 52). The open model is kept in the browser as a
// working copy, so a reload, a crash or a language switch loses at most a few seconds of work
// (REL-2). A copy is its base (the model with every image, at `baseVersion`) and a journal of
// its transactions, one entry per transaction, written about a second after a change.
// `ArchiModel.restore` replays the journal after the base: model, log, undo and redo come back as
// they were; the entries before the base come back as history (backlog 24).
// One tab at a time holds a copy, through a lock (REL-5). No DOM in here: the Node tests use a
// store in memory; `autosave-browser.ts` has the IndexedDB store and the Web Locks.

import type { ArchiModel } from "./pkg/archimate";
import type { ModelSession, Change } from "./session";
import type { TabsState } from "./editor-tabs";
import type { KeptFile } from "./model-file";

export const COPY_FORMAT = 1;
export const COPY_KIND = "beam-working-copy";
/** A new base after this many transactions, so a restore stays quick (it replays only those after it). */
const REBASE_AFTER = 500;
/** Clean copies (saved, or never changed) kept for the recent list. */
const KEEP_CLEAN = 10;

/** What the library keeps about a working copy. */
export interface CopyMeta {
  beamFormat: number;
  kind: typeof COPY_KIND;
  id: string;
  fileName: string;
  /** The model's name, for the list. */
  modelName: string;
  created: number;
  /** Time of the last write. */
  updated: number;
  /** The model's version in the base; the journal holds the transactions after it. */
  baseVersion: number;
  version: number;
  /** The version last saved to a file, `null` when it never was. */
  savedVersion: number | null;
  tabs: TabsState | null;
  /** The file Save writes into (story 63); it goes when the copy is removed. */
  file?: KeptFile | null;
}

/** Changes since the last save (or never saved after a change)? */
export const unsaved = (m: CopyMeta) => m.savedVersion !== m.version;

export interface StoredCopy {
  meta: CopyMeta;
  base: Uint8Array;
  /** The journal in order, one transaction as JSON each; those up to `baseVersion` are history only. */
  journal: string[];
}

export interface CopyStore {
  list(): Promise<CopyMeta[]>;
  read(id: string): Promise<StoredCopy | null>;
  /** One atomic write: the metadata, a new base (the journal stays whole), new journal entries. */
  write(meta: CopyMeta, change: { base?: Uint8Array; journal?: { seq: number; json: string }[] }): Promise<void>;
  remove(id: string): Promise<void>;
}

export interface CopyLocks {
  /** Hold the copy's lock until `release`; `false` when another tab holds it after `waitMs`. */
  acquire(id: string, waitMs: number): Promise<boolean>;
  release(id: string): void;
  /** Ids of the copies any tab holds, this one included. */
  held(): Promise<Set<string>>;
}

export interface AutosaveError {
  /** `quota`: the browser's storage is full (REL-6). */
  kind: "quota" | "failed";
  message: string;
}

export interface AutosaveOptions {
  store: CopyStore;
  locks: CopyLocks;
  /** `ArchiModel.restore` (passed in, so this module needs no WASM import). */
  restore(base: Uint8Array, baseVersion: number, log: string, saved: number | null | undefined, seed: bigint): ArchiModel;
  seed(): bigint;
  newId(): string;
  now(): number;
  /** The open tabs, kept with the copy. */
  tabs(): TabsState | null;
  /** Autosave stopped: the storage is full, or writing failed otherwise. */
  failed(error: AutosaveError): void;
  /** A write finished. */
  written?(meta: CopyMeta): void;
  /** Keep the model just opened as a working copy? Default yes; a shared model lives on the server (19.3). */
  keep?(): boolean;
  /** Milliseconds from a change to its write, and at most while changes keep coming. */
  delay?: number;
  maxDelay?: number;
}

/** A copy for the recent list. */
export interface LibraryEntry {
  meta: CopyMeta;
  /** The copy this tab has open. */
  current: boolean;
  /** Another tab has it open: it cannot be opened here. */
  elsewhere: boolean;
}

export class Autosave {
  #session: ModelSession;
  #o: AutosaveOptions;
  #meta: CopyMeta | null = null;
  /** The version the journal reaches (written or queued). */
  #written = 0;
  /** The base taken when the model was opened, until it is written. */
  #base: Uint8Array | null = null;
  #saved: number | null = null;
  /** Set while `open` makes a kept copy the session's model. */
  #adopting: CopyMeta | null = null;
  #timer: ReturnType<typeof setTimeout> | null = null;
  #since = 0;
  #queue: Promise<void> = Promise.resolve();
  #stopped = false;

  constructor(session: ModelSession, options: AutosaveOptions) {
    this.#session = session;
    this.#o = options;
    session.subscribe((change) => this.#changed(change));
  }

  /** The id of the copy the open model is kept in. */
  get copyId(): string | null {
    return this.#meta?.id ?? null;
  }

  /** What is kept about the open model's copy (its tabs, for a restore). */
  get meta(): CopyMeta | null {
    return this.#meta;
  }

  get stopped(): boolean {
    return this.#stopped;
  }

  /** The file the open model belongs to; a shared model has no working copy, so none. */
  get file(): KeptFile | null {
    return this.#meta?.file ?? null;
  }

  /** The open model belongs to `file` now; kept with the next write. */
  setFile(file: KeptFile | null) {
    if (this.#meta) this.#meta = { ...this.#meta, file };
  }

  /** The open model was saved to a file. */
  noteSaved() {
    const model = this.#session.model;
    if (!model) return;
    this.#saved = model.version();
    void this.flush();
  }

  /**
   * Write what is not kept yet; resolves when written. Takes what it writes from the model at
   * once, so call it before the model is replaced.
   */
  flush(): Promise<void> {
    this.#clearTimer();
    const meta = this.#meta;
    const model = this.#session.model;
    if (!meta || !model || this.#stopped || this.#session.broken !== null) return this.#queue;
    const version = model.version();
    let base = this.#base ?? undefined;
    this.#base = null;
    let baseVersion = meta.baseVersion;
    let modelName = meta.modelName;
    if (!base && version - baseVersion > REBASE_AFTER) {
      base = model.workingCopyBytes();
      baseVersion = version;
      modelName = (model.summary() as { name: string }).name;
    }
    // Every transaction is written, those a new base already holds too (they are the history).
    const from = Math.max(this.#written, meta.baseVersion);
    const journal = version > from ? model.transactionsSince(from).map((json, i) => ({ seq: from + 1 + i, json })) : [];
    const next: CopyMeta = {
      ...meta,
      fileName: this.#session.fileName,
      modelName,
      baseVersion,
      version,
      savedVersion: this.#saved,
      updated: this.#o.now(),
      tabs: this.#o.tabs(),
    };
    const first = meta.updated === 0;
    this.#meta = next;
    this.#written = version;
    this.#queue = this.#queue.then(async () => {
      if (this.#stopped) return;
      try {
        await this.#o.store.write(next, { base, journal });
        this.#o.written?.(next);
        if (first) await this.#prune();
      } catch (e) {
        this.#fail(e);
      }
    });
    return this.#queue;
  }

  /**
   * Make a kept copy the open model (after a reload or crash, or from the recent list); waits up
   * to `waitMs` for its lock (a page that is reloading still holds it for a moment).
   */
  async open(id: string, waitMs = 0): Promise<"ok" | "locked" | "missing"> {
    if (!(await this.#o.locks.acquire(id, waitMs))) return "locked";
    try {
      const copy = await this.#o.store.read(id);
      if (!copy) {
        this.#o.locks.release(id);
        return "missing";
      }
      if (copy.meta.beamFormat > COPY_FORMAT) throw new Error(`working copy format ${copy.meta.beamFormat} is newer than this Beam (${COPY_FORMAT})`);
      const m = copy.meta;
      const model = this.#o.restore(copy.base, m.baseVersion, `[${copy.journal.join(",")}]`, m.savedVersion, this.#o.seed());
      void this.flush();
      this.#adopting = m;
      try {
        this.#session.open(model, m.fileName);
      } finally {
        this.#adopting = null;
      }
      return "ok";
    } catch (e) {
      if (this.#meta?.id !== id) this.#o.locks.release(id);
      throw e;
    }
  }

  /** The kept copies, newest first. */
  async library(): Promise<LibraryEntry[]> {
    const [copies, held] = await Promise.all([this.#o.store.list(), this.#o.locks.held()]);
    const current = this.copyId;
    return copies
      .sort((a, b) => b.updated - a.updated)
      .map((meta) => ({ meta, current: meta.id === current, elsewhere: meta.id !== current && held.has(meta.id) }));
  }

  /** Remove a kept copy that no tab has open; `false` if one does. */
  async discard(id: string): Promise<boolean> {
    if (id === this.copyId || (await this.#o.locks.held()).has(id)) return false;
    await this.#o.store.remove(id);
    return true;
  }

  #changed(change: Change) {
    if (change.kind === "open") this.#opened();
    else if (change.kind === "broken") {
      // The core failed inside: the journal up to the failure is sound; nothing after it is.
      this.#clearTimer();
      this.#stopped = true;
    } else this.#schedule();
  }

  #opened() {
    const model = this.#session.model;
    const previous = this.#meta;
    if (previous) {
      const id = previous.id;
      void this.#queue.then(() => this.#o.locks.release(id));
    }
    this.#stopped = false;
    const adopted = this.#adopting;
    if (adopted) {
      this.#meta = adopted;
      this.#written = adopted.version;
      this.#saved = adopted.savedVersion;
      this.#base = null;
      return;
    }
    if (!model || this.#o.keep?.() === false) {
      this.#meta = null;
      this.#base = null;
      return;
    }
    const version = model.version();
    const now = this.#o.now();
    this.#meta = {
      beamFormat: COPY_FORMAT,
      kind: COPY_KIND,
      id: this.#o.newId(),
      fileName: this.#session.fileName,
      modelName: (model.summary() as { name: string }).name,
      created: now,
      updated: 0,
      baseVersion: version,
      version,
      savedVersion: null,
      tabs: null,
    };
    this.#saved = (model.history() as { dirty: boolean }).dirty ? null : version;
    this.#written = version;
    // Taken now (changes may follow before the first write), written right away: a crash
    // before the first change still finds the model.
    this.#base = model.workingCopyBytes();
    void this.#o.locks.acquire(this.#meta.id, 0);
    this.#timer = setTimeout(() => void this.flush(), 0);
  }

  #schedule() {
    if (this.#stopped || !this.#meta) return;
    const now = this.#o.now();
    if (this.#timer === null) this.#since = now;
    else clearTimeout(this.#timer);
    const wait = Math.max(0, Math.min(this.#o.delay ?? 500, this.#since + (this.#o.maxDelay ?? 2000) - now));
    this.#timer = setTimeout(() => void this.flush(), wait);
  }

  #clearTimer() {
    if (this.#timer !== null) clearTimeout(this.#timer);
    this.#timer = null;
  }

  #fail(e: unknown) {
    this.#stopped = true;
    this.#clearTimer();
    const name = (e as { name?: string } | null)?.name;
    const message = e instanceof Error ? e.message : String(e);
    this.#o.failed({ kind: name === "QuotaExceededError" || /quota/i.test(message) ? "quota" : "failed", message });
  }

  /** Keep every unsaved copy; of the clean ones the newest per file name, at most `KEEP_CLEAN`. */
  async #prune() {
    const entries = await this.library();
    // The open copy is the newest of its file, also when another has the same time (a coarse clock).
    const names = new Set<string>(entries.filter((e) => e.current).map((e) => e.meta.fileName));
    let kept = 0;
    for (const { meta, current, elsewhere } of entries) {
      if (current || elsewhere || unsaved(meta)) continue;
      if (!names.has(meta.fileName) && kept < KEEP_CLEAN) {
        names.add(meta.fileName);
        kept++;
      } else await this.#o.store.remove(meta.id);
    }
  }
}
