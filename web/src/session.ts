// The open model and every change to it (backlog 48): one funnel for commands, undo and redo,
// imports, merges, script runs and opening another model. After each change the session reads
// from the core's transaction log what happened and tells its listeners, which refresh what they
// show. No DOM in here, so it can be tested without a browser (79), and a change from another
// collaborator (E8) will arrive through the same event.

import type { ArchiModel } from "./pkg/archimate";
import type { Command, EditError, Outcome } from "./commands";
import type { ChangeInfo } from "./generated/ChangeInfo";
import type { SyncReport } from "./generated/SyncReport";
import type { SyncState } from "./generated/SyncState";

/** `broken`: the core failed inside (a Rust panic); editing has stopped (backlog 51). */
export type ChangeKind = "open" | "do" | "undo" | "redo" | "replace" | "broken";

/**
 * Why a command did not run: the core refused it (`EditError`), it was not a valid command, or the
 * core failed inside earlier and editing has stopped.
 */
export type Refusal = EditError | { error: "invalid-command"; message: string } | { error: "broken"; message: string };

/** What `dispatch` gives back. */
export type Result<T> = { ok: true; value: T } | { ok: false; error: Refusal };

/**
 * The WASM model's sync methods (backlog 19.3, docs/architecture/collaboration-client.md);
 * a shared model is made with `ArchiModel.forCollaboration(seed)`.
 */
export interface SyncingModel {
  isShared(): boolean;
  syncJoin(model: string): string;
  syncDisconnected(): void;
  syncReceive(msg: string): SyncReport;
  syncFlush(): SyncReport;
  syncState(): SyncState;
}

/** One change to the open model, or another model opened. */
export interface Change {
  kind: ChangeKind;
  /** The model's version after the change (the number of the last logged transaction). */
  version: number;
  /** The undo label ("Rename", "Import CSV", …); the file name when a model is opened; the error when broken. */
  label: string;
  /** Ids the change touched (also for imports and script runs, which commit their difference); empty for `open`. */
  touched: string[];
  /**
   * Whose model tree rows can look different (the core's `ChangeInfo::rows`); `null`: everything
   * can be different (another model, a shared model loaded again).
   */
  rows: string[] | null;
  /** The relationships have to be checked against Archi's rules again. */
  rules: boolean;
  /** The property keys in use may be others. */
  keys: boolean;
  /** Label expressions may give another text (anything but places and sizes changed). */
  texts: boolean;
}

/** What a change without details stands for: read everything again. */
const EVERYTHING = { touched: [], rows: null, rules: true, keys: true, texts: true };

const changeOf = ({ seq, ...c }: ChangeInfo): Change => ({ ...c, version: seq });

type Listener = (change: Change) => void;

const IMAGE_TYPES: [RegExp, string][] = [
  [/\.jpe?g$/i, "image/jpeg"],
  [/\.gif$/i, "image/gif"],
  [/\.svg$/i, "image/svg+xml"],
];

/** Blob URLs of all images a model holds, by archive path; the caller revokes them. */
export function imageUrls(model: Pick<ArchiModel, "imagePaths" | "image">): Map<string, string> {
  const urls = new Map<string, string>();
  for (const path of model.imagePaths()) {
    const bytes = model.image(path);
    if (!bytes) continue;
    const type = IMAGE_TYPES.find(([re]) => re.test(path))?.[1] ?? "image/png";
    urls.set(path, URL.createObjectURL(new Blob([bytes], { type })));
  }
  return urls;
}

export class ModelSession {
  #model: ArchiModel | null = null;
  #fileName = "model.archimate";
  #version = 0;
  #listeners = new Set<Listener>();
  /** Blob URLs of the model's images (archive path → URL), rebuilt when the set of images changes. */
  #images = new Map<string, string>();
  #imageKey: string | null = null;
  /** Set when the core failed inside: its message. Nothing changes the model afterwards. */
  #broken: string | null = null;
  /** A shared model: gets what the core reports after each local change (what to send, notices). */
  #following: ((report: SyncReport) => void) | null = null;

  get model(): ArchiModel | null {
    return this.#model;
  }

  get fileName(): string {
    return this.#fileName;
  }

  get version(): number {
    return this.#version;
  }

  /** The core's failure message once it failed inside (a Rust panic), else `null`. */
  get broken(): string | null {
    return this.#broken;
  }

  /** Call `listener` after every change; returns the function that stops it. */
  subscribe(listener: Listener): () => void {
    this.#listeners.add(listener);
    return () => this.#listeners.delete(listener);
  }

  /** The open model follows a shared one on the server (19.3). */
  get following(): boolean {
    return this.#following !== null;
  }

  /**
   * Make `next` the open model (the previous one is freed). `follow`: `next` follows a shared model
   * (its sync client started): after every local change the core looks at it, and `follow` gets
   * its report (the messages to send, the notices).
   */
  open(next: ArchiModel, fileName: string, follow: ((report: SyncReport) => void) | null = null) {
    this.#model?.free();
    this.#model = next;
    this.#following = follow;
    this.#broken = null;
    this.#fileName = fileName;
    this.#version = next.version();
    this.#imageKey = null;
    this.#loadImages();
    this.#emit({ kind: "open", version: this.#version, label: fileName, ...EVERYTHING });
  }

  /** Run a command (one undo step): its outcome, or why it did not run. */
  dispatch(command: Command): Result<Outcome> {
    if (this.#broken !== null) return { ok: false, error: { error: "broken", message: this.#broken } };
    try {
      const value = this.#need().execute(command) as Outcome;
      this.#sync();
      return { ok: true, value };
    } catch (e) {
      return { ok: false, error: this.#refusal(e) };
    }
  }

  /**
   * Undo the last change (of a shared model: the user's own last change); its label, or
   * `undefined` if there is nothing to undo (or it was skipped: the report says why).
   */
  undo(): string | undefined {
    const label = this.#guard(() => this.#model?.undo());
    if (label || this.#following) this.#sync();
    return label;
  }

  /** Undo the user's own change `seq` of a shared model as a whole; its label as for {@link undo}. */
  undoVersion(seq: number): string | undefined {
    const label = this.#guard(() => this.#model?.undoVersion(seq));
    this.#sync();
    return label;
  }

  redo(): string | undefined {
    const label = this.#guard(() => this.#model?.redo());
    if (label || this.#following) this.#sync();
    return label;
  }

  /**
   * A message from the server for the shared model (its JSON text): the core rebases the own
   * pending changes on it; listeners hear what changed. `null` when editing has stopped.
   */
  receive(message: string): SyncReport | null {
    const model = this.#model;
    if (!model || this.#broken !== null) return null;
    const report = this.#guard(() => (model as unknown as SyncingModel).syncReceive(message));
    if (report) this.#report(report);
    return report ?? null;
  }

  /**
   * A change through a model method instead of a command: imports, merges and script runs, which
   * commit a difference (49, 50). Listeners hear about it like any other change.
   */
  change<T>(f: (model: ArchiModel) => T): T {
    if (this.#broken !== null) throw new Error(this.#broken);
    try {
      return f(this.#need());
    } catch (e) {
      this.#refusal(e);
      throw e;
    } finally {
      this.#sync();
    }
  }

  /**
   * A long look at the open model that changes nothing (comparing it with another one). A failure
   * inside the core stops editing, as for a change; every error reaches the caller.
   */
  read<T>(f: (model: ArchiModel) => T): T {
    if (this.#broken !== null) throw new Error(this.#broken);
    try {
      return f(this.#need());
    } catch (e) {
      if (e instanceof WebAssembly.RuntimeError) this.#fail(e.message);
      throw e;
    }
  }

  /** The file was saved: the model is no longer dirty. */
  markSaved() {
    this.#model?.markSaved();
  }

  /** Blob URL of an image in the model (`images/…`), if it has one. */
  imageUrl(path: string): string | undefined {
    return this.#images.get(path);
  }

  #need(): ArchiModel {
    if (!this.#model) throw new Error("No model is open");
    return this.#model;
  }

  /** Read an error from the core; a Rust panic (`RuntimeError` in WebAssembly) stops editing. */
  #refusal(e: unknown): Refusal {
    const message = e instanceof Error ? e.message : String(e);
    if (e instanceof WebAssembly.RuntimeError) {
      this.#fail(message);
      return { error: "broken", message };
    }
    try {
      return JSON.parse(message) as EditError;
    } catch {
      return { error: "invalid-command", message };
    }
  }

  /** Run `f`; a panic in the core stops editing (and `f` gives `undefined`). */
  #guard<T>(f: () => T): T | undefined {
    if (this.#broken !== null) return undefined;
    try {
      return f();
    } catch (e) {
      if (e instanceof WebAssembly.RuntimeError) {
        this.#fail(e.message);
        return undefined;
      }
      throw e;
    }
  }

  /** The core failed inside: its state can no longer be trusted, so nothing may change it. */
  #fail(message: string) {
    if (this.#broken !== null) return;
    this.#broken = message;
    this.#emit({ kind: "broken", version: this.#version, label: message, ...EVERYTHING });
  }

  /** Tell the listeners what the core logged since the last known version. */
  #sync() {
    const model = this.#model;
    if (!model || this.#broken !== null) return;
    this.#loadImages();
    const changes = model.changesSince(this.#version) as ChangeInfo[];
    for (const c of changes) {
      this.#version = c.seq;
      this.#emit(changeOf(c));
    }
    // A shared model: the core queues the new local changes for the server (and takes back what
    // cannot be shared); the follower sends what it reports.
    const follow = this.#following;
    if (follow) {
      const report = this.#guard(() => (model as unknown as SyncingModel).syncFlush());
      if (report) {
        this.#report(report);
        follow(report);
      }
    }
  }

  /** What the core did to a shared model, told to the listeners like any other change. */
  #report(report: SyncReport) {
    const model = this.#model;
    if (!model) return;
    if (report.reload) {
      this.#loadImages();
      this.#version = model.version();
      this.#emit({ kind: "replace", version: this.#version, label: "", ...EVERYTHING });
    } else if (report.change) {
      this.#loadImages();
      const c = report.change;
      this.#version = c.seq;
      this.#emit(changeOf(c));
    } else this.#version = model.version();
  }

  #emit(change: Change) {
    for (const listener of this.#listeners) listener(change);
  }

  #loadImages() {
    const model = this.#model;
    const paths = model ? model.imagePaths() : [];
    const key = paths.join("\n");
    if (key === this.#imageKey) return;
    this.#imageKey = key;
    for (const url of this.#images.values()) URL.revokeObjectURL(url);
    this.#images = model ? imageUrls(model) : new Map<string, string>();
  }
}
