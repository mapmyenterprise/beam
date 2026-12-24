// What the user decides about a planned import (story 61.2), without a page: which changes are taken,
// object by object, field by field and by kind, and the selection the core gets for it
// (crates/archimate-core/src/import_review.rs, `ImportSelection`).
//
// Everything is taken unless something was decided. A decision remembers the change it was made about:
// when the import is planned again, it holds for the same change, sleeps while the change is not in
// the plan, and is asked for again when the change is another one now. Until then nothing of that
// object comes in.
//
// Figures and connections are decided together, as the drawing of their view. The core does it that way:
// Archi's importer replaces the contents of a view as a whole.

import type { ComparedField } from "./generated/ComparedField";
import type { ComparedKind } from "./generated/ComparedKind";
import type { FieldDifference } from "./generated/FieldDifference";
import type { ImportPlan } from "./generated/ImportPlan";
import type { ImportSelection } from "./generated/ImportSelection";
import type { ObjectChange } from "./generated/ObjectChange";
import type { ObjectChangeKind } from "./generated/ObjectChangeKind";

/** Whether what a checkbox stands for is taken: all of it, nothing, or a part. */
export type Taken = "on" | "off" | "some";

/** A kind of change that can be decided as a whole; `drawing`: the figures and connections of the views here. */
export type Kind = `${ComparedKind}|${ObjectChangeKind}` | "drawing";

export interface KindState {
  kind: Kind;
  count: number;
  state: Taken;
}

/** An object the decisions are about: its own change, and for a view the changes of its drawing. */
interface Unit {
  id: string;
  own: ObjectChange | null;
  drawing: ObjectChange[];
}

/** What is left out of an object. `take: false`: all of it. */
interface Choice {
  take: boolean;
  /** Fields left out (`fieldKey`), and `DRAWING`. */
  off: ReadonlySet<string>;
}

interface Decision extends Choice {
  /** What the whole change was when it was decided; for a part only the fields left out count. */
  seen: string;
  seenParts: ReadonlyMap<string, string>;
}

const DRAWING = "drawing";
const ALL: Choice = { take: true, off: new Set() };
const NONE: Choice = { take: false, off: new Set() };

/** Entries of a list with the same key are decided together, as in the core. */
export const fieldKey = (f: Pick<FieldDifference, "field" | "key">) => `${f.field}\n${f.key ?? ""}`;

/** What Archi's importer sets one by one; the others follow from something else that is decided. */
const SETTABLE = new Set<ComparedField>([
  "name",
  "documentation",
  "purpose",
  "viewpoint",
  "property",
  "specialization",
  "attribute",
  "feature",
  "source",
  "target",
  "folder",
]);
/** A new object without them would be another object. */
const NEEDED_WHEN_NEW = new Set<ComparedField>(["name", "source", "target"]);

/** Can this field be left out while the rest of the change comes in? */
export const canChoose = (c: ObjectChange, f: FieldDifference) =>
  SETTABLE.has(f.field) && c.object !== "figure" && c.object !== "connection" && (c.change !== "added" || !NEEDED_WHEN_NEW.has(f.field));

const choices = (c: ObjectChange | null) => (c ? [...new Set(c.fields.filter((f) => canChoose(c, f)).map(fieldKey))] : []);

/** The object a change is decided with: a figure's view, else itself. */
const unitId = (c: ObjectChange) => (c.object === "figure" || c.object === "connection" ? ((c.after ?? c.before)?.view ?? c.id) : c.id);
const isDrawn = (c: ObjectChange) => c.object === "figure" || c.object === "connection";

/** A change of a view that is in the open model already. */
const isViewHere = (object: ComparedKind, change: ObjectChangeKind) => object === "view" && change !== "added";

const sum = (states: Iterable<Taken>): Taken => {
  let all: Taken | null = null;
  for (const s of states) {
    if (s === "some" || (all && all !== s)) return "some";
    all = s;
  }
  return all ?? "on";
};

export class ImportDecisions {
  #units = new Map<string, Unit>();
  #changes: ObjectChange[] = [];
  /** Id in the plan of a matched object -> its id in the file, which stays the same when the matching changes. */
  #inFile = new Map<string, string>();
  #rules = new Set<Kind>();
  /** By the id in the file. */
  #decisions = new Map<string, Decision>();
  #asked = new Set<string>();
  /** Of the plan, by id, as far as they were needed. */
  #signatures = new Map<string, string>();

  /** The import was planned (again): the decisions go on with the new plan. */
  setPlan(plan: Pick<ImportPlan, "comparison" | "matches">) {
    this.#changes = plan.comparison.changes;
    this.#units = new Map();
    this.#signatures = new Map();
    this.#inFile = new Map(plan.matches.map((m) => [m.existing, m.imported]));
    for (const c of this.#changes) {
      const id = unitId(c);
      let unit = this.#units.get(id);
      if (!unit) this.#units.set(id, (unit = { id, own: null, drawing: [] }));
      if (isDrawn(c)) unit.drawing.push(c);
      else unit.own = c;
    }
    this.#ask();
  }

  // ── reading ──

  /** Was anything decided that keeps a part of the file out? */
  get any(): boolean {
    return this.#rules.size > 0 || [...this.#units.values()].some((u) => this.#decisions.has(this.#key(u.id)));
  }

  /** Is this change taken? `some`: not all of its fields. */
  state(c: ObjectChange): Taken {
    const unit = this.#units.get(unitId(c));
    if (!unit) return "on";
    const choice = this.#choice(unit);
    if (!choice.take) return "off";
    if (!choice.off.size) return "on";
    if (isDrawn(c)) return choice.off.has(DRAWING) ? "off" : "on";
    const parts = choices(c);
    // Only the order of its figures differs: that belongs to the drawing.
    if (!parts.length && unit.drawing.length) return choice.off.has(DRAWING) ? "off" : "on";
    const off = parts.filter((f) => choice.off.has(f)).length;
    return off === 0 ? "on" : off === parts.length && c.change !== "added" ? "off" : "some";
  }

  stateOf(changes: readonly ObjectChange[]): Taken {
    return sum(
      (function* (d: ImportDecisions) {
        for (const c of changes) yield d.state(c);
      })(this),
    );
  }

  /** `null`: the field cannot be decided alone. */
  field(c: ObjectChange, f: FieldDifference): Taken | null {
    const unit = this.#units.get(unitId(c));
    if (!unit || !canChoose(c, f)) return null;
    const choice = this.#choice(unit);
    return choice.take && !choice.off.has(fieldKey(f)) ? "on" : "off";
  }

  /** The kinds of change in the plan, in the order of the comparison. */
  kinds(): KindState[] {
    const found = new Map<Kind, { count: number; states: Set<Taken> }>();
    const add = (kind: Kind, state: Taken) => {
      let entry = found.get(kind);
      if (!entry) found.set(kind, (entry = { count: 0, states: new Set() }));
      entry.count++;
      entry.states.add(state);
    };
    for (const c of this.#changes) add(isDrawn(c) ? "drawing" : `${c.object}|${c.change}`, this.state(c));
    // The drawing of a view is a kind of its own, after the views.
    const drawing = found.get("drawing");
    found.delete("drawing");
    if (drawing) found.set("drawing", drawing);
    return [...found].map(([kind, { count, states }]) => ({ kind, count, state: sum(states) }));
  }

  counts(): { taken: number; total: number } {
    return { taken: this.#changes.filter((c) => this.state(c) !== "off").length, total: this.#changes.length };
  }

  /** The changes that come in, whole or in part. */
  taken(): ObjectChange[] {
    return this.#changes.filter((c) => this.state(c) !== "off");
  }

  /** What the plan changes in the drawing of a view that is here already. */
  drawingOf(view: string): ObjectChange[] {
    return this.#units.get(view)?.drawing ?? [];
  }

  /** Objects whose decision was made about another change than the one the plan has now. */
  get asked(): { id: string; change: ObjectChange }[] {
    return [...this.#asked].flatMap((id) => {
      const u = this.#units.get(id);
      const change = u?.own ?? u?.drawing[0];
      return change ? [{ id, change }] : [];
    });
  }

  // ── deciding ──

  /** Take these changes, or leave them out. */
  set(changes: readonly ObjectChange[], on: boolean) {
    const touched = new Map<string, { own: boolean; drawing: boolean }>();
    for (const c of changes) {
      const id = unitId(c);
      const t = touched.get(id) ?? { own: false, drawing: false };
      if (isDrawn(c)) t.drawing = true;
      else t.own = true;
      touched.set(id, t);
    }
    for (const [id, { own, drawing }] of touched) {
      const unit = this.#units.get(id);
      if (!unit) continue;
      const off = this.#off(unit);
      const parts = [...(own ? choices(unit.own) : []), ...(drawing ? [DRAWING] : [])];
      for (const p of parts) {
        if (on) off.delete(p);
        else off.add(p);
      }
      // An object with nothing to choose in it comes in whole or not at all.
      const whole = own && (!unit.drawing.length || drawing || unit.own?.change === "added");
      this.#decide(unit, whole ? (on ? ALL : NONE) : { take: true, off });
    }
    this.#ask();
  }

  setField(c: ObjectChange, f: FieldDifference, on: boolean) {
    const unit = this.#units.get(unitId(c));
    if (!unit || !canChoose(c, f)) return;
    const off = this.#off(unit);
    if (on) off.delete(fieldKey(f));
    else off.add(fieldKey(f));
    this.#decide(unit, { take: true, off });
    this.#ask();
  }

  /** Take all changes of a kind, or leave them out, whatever was decided about single ones. */
  setKind(kind: Kind, on: boolean) {
    const ofKind = this.#changes.filter((c) => (kind === "drawing" ? isDrawn(c) : `${c.object}|${c.change}` === kind));
    if (on) this.#rules.delete(kind);
    this.set(ofKind, on);
    if (on) return;
    // As a rule it is one decision, and holds for what comes to it when the import is planned again.
    this.#rules.add(kind);
    for (const c of ofKind) {
      const unit = this.#units.get(unitId(c))!;
      const d = this.#decisions.get(this.#key(unit.id));
      if (d && same(d, this.#default(unit))) this.#decisions.delete(this.#key(unit.id));
    }
    this.#ask();
  }

  /** Answer for an object that is asked for again: take it now, or leave out what was left out. */
  answer(id: string, take: boolean) {
    const unit = this.#units.get(id);
    const old = this.#decisions.get(this.#key(id));
    if (!unit || !old) return;
    if (!old.take || !old.off.size) this.#decide(unit, take ? ALL : NONE);
    else {
      const changed = new Set(this.#changedParts(unit, old));
      this.#decide(unit, { take: true, off: new Set([...old.off].filter((p) => !take || !changed.has(p))) });
    }
    this.#ask();
  }

  // ── for the core ──

  selection(): ImportSelection {
    const out: ImportSelection = { asArchi: false, reject: [], rules: [], accept: [], fields: [], drawings: [] };
    for (const rule of this.#rules) {
      const [object, change] = rule.split("|") as [ComparedKind, ObjectChangeKind];
      if (rule === "drawing") out.rules.push({ object: "figure", change: null, field: null });
      else if (!isViewHere(object, change)) out.rules.push({ object, change, field: null });
    }
    for (const unit of this.#units.values()) {
      // For the core a rule about views covers their drawings; here those are a kind of their own, so
      // the views are named one by one.
      const { own } = unit;
      const byRule = !!own && isViewHere(own.object, own.change) && this.#rules.has(`${own.object}|${own.change}`);
      if (!byRule && !this.#decisions.has(this.#key(unit.id))) continue;
      const choice = this.#choice(unit);
      if (!choice.take) {
        out.reject.push(unit.id);
        continue;
      }
      if (this.#default(unit) !== ALL) out.accept.push(unit.id);
      if (choice.off.has(DRAWING)) out.drawings.push(unit.id);
      for (const f of choice.off) {
        if (f === DRAWING) continue;
        // An empty key and none are one here, and two for the core.
        const entries = unit.own?.fields.filter((d) => fieldKey(d) === f) ?? [];
        for (const key of new Set(entries.map((d) => d.key))) out.fields.push({ id: unit.id, field: entries[0].field, key });
      }
    }
    return out;
  }

  // ── inside ──

  #key(id: string): string {
    return this.#inFile.get(id) ?? id;
  }

  /** What the kinds left out say about an object. */
  #default(unit: Unit): Choice {
    if (!this.#rules.size) return ALL;
    const { own, drawing } = unit;
    const ownOff = !!own && this.#rules.has(`${own.object}|${own.change}`);
    const drawingOff = !!drawing.length && this.#rules.has(DRAWING);
    if (!ownOff && !drawingOff) return ALL;
    if ((ownOff || !choices(own).length) && (drawingOff || !drawing.length)) return NONE;
    return { take: true, off: new Set([...(ownOff ? choices(own) : []), ...(drawingOff ? [DRAWING] : [])]) };
  }

  #choice(unit: Unit): Choice {
    const d = this.#decisions.get(this.#key(unit.id));
    if (!d) return this.#default(unit);
    if (!d.take || !this.#asked.has(unit.id)) return d;
    // Asked for again: what was left out stays out until there is an answer.
    return d.off.size ? d : NONE;
  }

  /** What is left out of an object now, as parts. */
  #off(unit: Unit): Set<string> {
    const choice = this.#choice(unit);
    return new Set(choice.take ? choice.off : [...choices(unit.own), ...(unit.drawing.length ? [DRAWING] : [])]);
  }

  #decide(unit: Unit, choice: Choice) {
    const parts = [...choices(unit.own), ...(unit.drawing.length ? [DRAWING] : [])];
    // Decisions about parts that are not there (any more) do not count.
    let off = new Set([...choice.off].filter((p) => parts.includes(p)));
    let { take } = choice;
    if (parts.length && off.size === parts.length && unit.own?.change !== "added") [take, off] = [false, new Set<string>()];
    const next = { take, off };
    const key = this.#key(unit.id);
    if (same(next, this.#default(unit))) this.#decisions.delete(key);
    else this.#decisions.set(key, { ...next, seen: this.signature(unit.id), seenParts: new Map([...off].map((p) => [p, this.#part(unit, p)])) });
  }

  #ask() {
    this.#asked = new Set();
    for (const unit of this.#units.values()) {
      const d = this.#decisions.get(this.#key(unit.id));
      if (d && this.#changed(unit, d)) this.#asked.add(unit.id);
    }
  }

  #changed(unit: Unit, d: Decision): boolean {
    return d.take && d.off.size ? this.#changedParts(unit, d).length > 0 : d.seen !== this.signature(unit.id);
  }

  /** The parts left out that are another change now; those that are gone need no decision. */
  #changedParts(unit: Unit, d: Decision): string[] {
    return [...d.seenParts].filter(([part, seen]) => ![seen, ""].includes(this.#part(unit, part))).map(([part]) => part);
  }

  #part(unit: Unit, part: string): string {
    if (part === DRAWING) return unit.drawing.map((c) => this.#told(c)).join("\n");
    const fields = unit.own?.fields.filter((f) => fieldKey(f) === part) ?? [];
    return fields.length ? JSON.stringify(fields.map((f) => this.#values(f))) : "";
  }

  /** The change of an object as text: another text is another change. */
  signature(id: string): string {
    const unit = this.#units.get(id);
    if (!unit) return "";
    let text = this.#signatures.get(id);
    if (text === undefined) {
      text = `${unit.own ? this.#told(unit.own) : ""}\n${this.#part(unit, DRAWING)}`;
      this.#signatures.set(id, text);
    }
    return text;
  }

  /** Objects whose change is another one than in `before`, or was not there. */
  differentFrom(before: ReadonlyMap<string, string>): ObjectChange[] {
    const out: ObjectChange[] = [];
    for (const [id, unit] of this.#units) {
      const change = unit.own ?? unit.drawing[0];
      if (before.get(this.#key(id)) !== this.signature(id)) out.push(change);
    }
    return out;
  }

  /** All changes as text, for `differentFrom`. */
  signatures(): Map<string, string> {
    return new Map([...this.#units.keys()].map((id) => [this.#key(id), this.signature(id)]));
  }

  /** As the core tells changes apart: the order of lists and the way of writing do not count. */
  #told(c: ObjectChange): string {
    const fields = c.fields.filter((f) => f.field !== "order" && f.field !== "stored").map((f) => [f.field, f.key, ...this.#values(f)]);
    return JSON.stringify([c.object, c.id === unitId(c) ? "" : c.id, c.change, (c.after ?? c.before)?.kind, fields]);
  }

  #values(f: FieldDifference): (string | null)[] {
    const id = (x: string | null) => x && this.#key(x);
    return [id(f.beforeId) ?? f.before, id(f.afterId) ?? f.after];
  }
}

const same = (a: Choice, b: Choice) => a.take === b.take && a.off.size === b.off.size && [...a.off].every((p) => b.off.has(p));
