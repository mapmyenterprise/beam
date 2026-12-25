// What the user decides about a merge (story 177), without a page. The core takes the most exact decision:
// for a conflict, its object, its kind, all (crates/archimate-core/src/merge3.rs, `MergeDecisions`). On the
// page the last click counts: a decision for many replaces the ones made before for each of them.

import type { MergeChoice } from "./generated/MergeChoice";
import type { MergeConflict } from "./generated/MergeConflict";
import type { MergeConflictKind } from "./generated/MergeConflictKind";
import type { MergeDecisions } from "./generated/MergeDecisions";

type Conflict = Pick<MergeConflict, "id" | "kind" | "objectId" | "base" | "ours" | "theirs">;

/** "Here" or "there" for many does not mean them: nobody has to give way in a nesting, and two things are one or not. */
const APART: MergeConflictKind[] = ["nesting", "duplicate"];
export const isApart = (c: Pick<Conflict, "kind">) => APART.includes(c.kind);

/** What there was to decide: if it is another thing now, the decision is asked for again. */
const signature = (c: Conflict) => JSON.stringify([c.base, c.ours, c.theirs]);

export class MergeChoices {
  readonly #conflicts = new Map<string, MergeChoice>();
  readonly #objects = new Map<string, MergeChoice>();
  readonly #kinds = new Map<MergeConflictKind, MergeChoice>();
  #all: MergeChoice | null = null;

  /** What was decided for `c`, as the core finds it. */
  of(c: Conflict): MergeChoice | null {
    return this.#conflicts.get(c.id) ?? this.#objects.get(c.objectId) ?? this.#kinds.get(c.kind) ?? (isApart(c) ? null : this.#all);
  }

  get any(): boolean {
    return this.#conflicts.size + this.#objects.size + this.#kinds.size > 0 || this.#all !== null;
  }

  one(c: Conflict, choice: MergeChoice) {
    this.#conflicts.set(c.id, choice);
  }

  /** For all there is to decide about an object; `conflicts`: all of the merge. */
  object(id: string, choice: MergeChoice, conflicts: readonly Conflict[]) {
    for (const c of conflicts) {
      if (c.objectId !== id) continue;
      if (!isApart(c)) this.#conflicts.delete(c.id);
      // Decided for itself, else the object's decision would make two things one.
      else this.#conflicts.set(c.id, this.of(c) ?? "both");
    }
    this.#objects.set(id, choice);
  }

  kind(kind: MergeConflictKind, choice: MergeChoice, conflicts: readonly Conflict[]) {
    this.#kinds.set(kind, choice);
    for (const c of conflicts) {
      if (c.kind !== kind) continue;
      this.#conflicts.delete(c.id);
      if (this.of(c) !== choice) this.#conflicts.set(c.id, choice);
    }
  }

  all(choice: MergeChoice) {
    this.#all = choice;
    this.#objects.clear();
    // The id of a conflict begins with its kind.
    for (const id of [...this.#conflicts.keys()]) if (!APART.some((kind) => id.startsWith(`${kind}:`))) this.#conflicts.delete(id);
    for (const kind of [...this.#kinds.keys()]) if (!APART.includes(kind)) this.#kinds.delete(kind);
  }

  /**
   * The open model was changed: which conflicts are new, or about something else than in `before`. A decision
   * made for one of them or for its object is forgotten; one for its kind or for all still holds.
   */
  movedOn(before: readonly Conflict[], now: readonly Conflict[]): string[] {
    const seen = new Map(before.map((c) => [c.id, signature(c)]));
    const other = now.filter((c) => seen.get(c.id) !== signature(c));
    for (const c of other) {
      this.#conflicts.delete(c.id);
      this.#objects.delete(c.objectId);
    }
    return other.map((c) => c.id);
  }

  toJson(): string {
    const decisions: MergeDecisions = {
      conflicts: Object.fromEntries(this.#conflicts),
      objects: Object.fromEntries(this.#objects),
      kinds: Object.fromEntries(this.#kinds),
      all: this.#all,
    };
    return JSON.stringify(decisions);
  }
}
