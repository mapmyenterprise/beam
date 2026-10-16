// The open model and every change to it (backlog 48): one funnel for commands, undo and redo,
// imports, merges, script runs and opening another model. After each change the session reads
// from the core's transaction log what happened and tells its listeners, which refresh what they
// show. No DOM in here, so it can be tested without a browser (79), and a change from another
// collaborator (E8) will arrive through the same event.

import type { ArchiModel } from "./pkg/archimate";
import type { Command, Outcome } from "./commands";

export type ChangeKind = "open" | "do" | "undo" | "redo" | "replace";

/** One change to the open model, or another model opened. */
export interface Change {
  kind: ChangeKind;
  /** The model's version after the change (the number of the last logged transaction). */
  version: number;
  /** The undo label ("Rename", "Import CSV", …); the file name when a model is opened. */
  label: string;
  /** Ids the change touched (also for imports and script runs, which commit their difference); empty for `open`. */
  touched: string[];
}

type Listener = (change: Change) => void;

const IMAGE_TYPES: [RegExp, string][] = [
  [/\.jpe?g$/i, "image/jpeg"],
  [/\.gif$/i, "image/gif"],
  [/\.svg$/i, "image/svg+xml"],
];

export class ModelSession {
  #model: ArchiModel | null = null;
  #fileName = "model.archimate";
  #version = 0;
  #listeners = new Set<Listener>();
  /** Blob URLs of the model's images (archive path → URL), rebuilt when the set of images changes. */
  #images = new Map<string, string>();
  #imageKey: string | null = null;

  get model(): ArchiModel | null {
    return this.#model;
  }

  get fileName(): string {
    return this.#fileName;
  }

  get version(): number {
    return this.#version;
  }

  /** Call `listener` after every change; returns the function that stops it. */
  subscribe(listener: Listener): () => void {
    this.#listeners.add(listener);
    return () => this.#listeners.delete(listener);
  }

  /** Make `next` the open model (the previous one is freed). */
  open(next: ArchiModel, fileName: string) {
    this.#model?.free();
    this.#model = next;
    this.#fileName = fileName;
    this.#version = next.version();
    this.#imageKey = null;
    this.#loadImages();
    this.#emit({ kind: "open", version: this.#version, label: fileName, touched: [] });
  }

  /** Run a command (one undo step). Throws the core's error (`EditError` JSON) if it is refused. */
  dispatch(command: Command): Outcome {
    const out = this.#need().execute(command) as Outcome;
    this.#sync();
    return out;
  }

  /** Undo the last change; its label, or `undefined` if there is nothing to undo. */
  undo(): string | undefined {
    const label = this.#model?.undo();
    if (label) this.#sync();
    return label;
  }

  redo(): string | undefined {
    const label = this.#model?.redo();
    if (label) this.#sync();
    return label;
  }

  /**
   * A change through a model method that is not a command yet: imports, merges and script runs,
   * which replace the whole model (49, 50). Listeners hear about it like any other change.
   */
  change<T>(f: (model: ArchiModel) => T): T {
    try {
      return f(this.#need());
    } finally {
      this.#sync();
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

  /** Tell the listeners what the core logged since the last known version. */
  #sync() {
    const model = this.#model;
    if (!model) return;
    this.#loadImages();
    const changes = model.changesSince(this.#version) as { seq: number; kind: ChangeKind; label: string; touched: string[] }[];
    for (const c of changes) {
      this.#version = c.seq;
      this.#emit({ kind: c.kind, version: c.seq, label: c.label, touched: c.touched });
    }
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
    this.#images = new Map();
    for (const path of paths) {
      const bytes = model?.image(path);
      if (!bytes) continue;
      const type = IMAGE_TYPES.find(([re]) => re.test(path))?.[1] ?? "image/png";
      this.#images.set(path, URL.createObjectURL(new Blob([bytes], { type })));
    }
  }
}
