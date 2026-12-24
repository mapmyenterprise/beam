// Releases (story 56): approved states of a model, kept while work goes on. A release is the
// `.archimate` file of that moment, byte for byte, and what is known about it. File, name, version
// and time never change; its status and notes can, and every status is kept with its date.
// Releases belong to the model's id, not to a working copy: autosave (52) starts a new copy each
// time a file is opened and removes old ones. No DOM in here: the Node tests use a store in memory;
// `releases-browser.ts` has the IndexedDB store.

export const RELEASE_FORMAT = 1;
export const RELEASE_KIND = "beam-release";
export const MAX_NAME = 100;
export const MAX_VERSION = 40;
export const MAX_NOTES = 10_000;

export const STATUSES = ["draft", "approved", "retired"] as const;
export type ReleaseStatus = (typeof STATUSES)[number];

/** What is kept about a release besides its file. */
export interface Release {
  beamFormat: number;
  kind: typeof RELEASE_KIND;
  id: string;
  /** The model's id. */
  model: string;
  name: string;
  version: string;
  created: number;
  fileName: string;
  modelName: string;
  elements: number;
  relationships: number;
  views: number;
  /** Size of the file in bytes. */
  size: number;
  /** Every status it had, the current one last. */
  statuses: { status: ReleaseStatus; at: number }[];
  notes: string;
}

export interface ReleaseStore {
  /** What is kept about the releases of a model, without their files. */
  list(model: string): Promise<Release[]>;
  file(id: string): Promise<Uint8Array | null>;
  /** Both or nothing; a `ConstraintError` when the model has a release with that name and version. */
  add(release: Release, file: Uint8Array): Promise<void>;
  /** Read, change and write in one step; `false` when it is gone. */
  update(id: string, change: (release: Release) => Release): Promise<boolean>;
  remove(id: string): Promise<void>;
}

/** `quota`: the browser's storage is full. `exists`: name and version are taken. `gone`: deleted meanwhile (another tab). */
export type ReleaseProblem = "quota" | "exists" | "gone" | "failed";

export class ReleaseError extends Error {
  readonly problem: ReleaseProblem;
  constructor(problem: ReleaseProblem, message: string) {
    super(message);
    this.problem = problem;
  }
}

/** Every failure of the store as a `ReleaseError`. */
async function guarded<T>(work: () => Promise<T>): Promise<T> {
  try {
    return await work();
  } catch (e) {
    if (e instanceof ReleaseError) throw e;
    const name = (e as { name?: string } | null)?.name;
    const message = e instanceof Error ? e.message : String(e);
    // The same signs of a full storage as in autosave.ts.
    const full = name === "QuotaExceededError" || /quota/i.test(message);
    throw new ReleaseError(full ? "quota" : name === "ConstraintError" ? "exists" : "failed", message);
  }
}

/** What the user says about a new release. */
export interface NewRelease {
  name: string;
  version: string;
  status: ReleaseStatus;
  notes: string;
}

/** The model a release is made of. */
export interface ReleaseSource {
  model: string;
  modelName: string;
  fileName: string;
  elements: number;
  relationships: number;
  views: number;
  file: Uint8Array;
}

export const statusOf = (r: Release): ReleaseStatus => r.statuses[r.statuses.length - 1].status;

/** "Target 2027 1.0": how a release is called where there is one line. */
export const titleOf = (r: Pick<Release, "name" | "version">) => (r.version ? `${r.name} ${r.version}` : r.name);

/** Is the name with this version taken? As people read it: case and spaces around do not count. */
export function isTaken(releases: Release[], name: string, version: string): boolean {
  const same = (a: string, b: string) => a.trim().toLowerCase() === b.trim().toLowerCase();
  return releases.some((r) => same(r.name, name) && same(r.version, version));
}

/** A version to offer after `version`: its last number plus one ("1.0" → "1.1"); "" when it ends in none. */
export function nextVersion(version: string): string {
  const m = /^(.*?)(\d{1,9})$/.exec(version);
  return m ? m[1] + String(Number(m[2]) + 1).padStart(m[2].length, "0") : "";
}

/** The name of the exported file, without characters a file system refuses. */
export function exportName(r: Pick<Release, "name" | "version" | "fileName">): string {
  const base = `${r.fileName.replace(/\.[^.]*$/, "") || "model"}-${titleOf(r)}`;
  return base.replace(/[\p{Cc}\p{Cf}\\/:*?"<>|]/gu, "_").slice(0, 180) + ".archimate";
}

export class Releases {
  readonly #store: ReleaseStore;
  readonly #o: { newId(): string; now(): number };

  constructor(store: ReleaseStore, options: { newId(): string; now(): number }) {
    this.#store = store;
    this.#o = options;
  }

  /** The releases of a model, the newest first. `newer`: how many a newer Beam wrote; they are left as they are. */
  async list(model: string): Promise<{ releases: Release[]; newer: number }> {
    const all = (await guarded(() => this.#store.list(model))).filter((r) => r.kind === RELEASE_KIND);
    const releases = all.filter((r) => r.beamFormat <= RELEASE_FORMAT).sort((a, b) => b.created - a.created);
    return { releases, newer: all.length - releases.length };
  }

  /** Keep the state in `source`. */
  async create(what: NewRelease, source: ReleaseSource): Promise<Release> {
    const { file, ...from } = source;
    const [name, version] = [what.name.trim().slice(0, MAX_NAME), what.version.trim().slice(0, MAX_VERSION)];
    if (!name) throw new ReleaseError("failed", "a release needs a name");
    const at = this.#o.now();
    const release: Release = {
      beamFormat: RELEASE_FORMAT,
      kind: RELEASE_KIND,
      id: this.#o.newId(),
      ...from,
      name,
      version,
      created: at,
      size: file.length,
      statuses: [{ status: what.status, at }],
      notes: what.notes.slice(0, MAX_NOTES),
    };
    return guarded(async () => {
      if (isTaken(await this.#store.list(from.model), name, version)) throw new ReleaseError("exists", "the name and version are taken");
      await this.#store.add(release, file);
      return release;
    });
  }

  /** Set status and notes, all that can change. Another status is added with its date. */
  async change(id: string, to: { status: ReleaseStatus; notes: string }): Promise<void> {
    const at = this.#o.now();
    const found = await guarded(() =>
      this.#store.update(id, (r) => ({
        ...r,
        notes: to.notes.slice(0, MAX_NOTES),
        statuses: statusOf(r) === to.status ? r.statuses : [...r.statuses, { status: to.status, at }],
      })),
    );
    if (!found) throw new ReleaseError("gone", "the release is gone");
  }

  /** The `.archimate` file of a release. */
  async file(id: string): Promise<Uint8Array> {
    const file = await guarded(() => this.#store.file(id));
    if (!file) throw new ReleaseError("gone", "the release is gone");
    return file;
  }

  remove(id: string): Promise<void> {
    return guarded(() => this.#store.remove(id));
  }
}
