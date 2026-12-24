// What a planned import (story 61.2) says in words: why objects were matched, what does not fit and
// what the import does about it. Plain texts; the page puts them into text nodes.

import { count, FIELD, OBJECT, typeName } from "./change-texts";
import type { ConflictKind } from "./generated/ConflictKind";
import type { ConflictOutcome } from "./generated/ConflictOutcome";
import type { ImportConflict } from "./generated/ImportConflict";
import type { ImportMatch } from "./generated/ImportMatch";
import type { MatchReason } from "./generated/MatchReason";
import { t } from "./i18n";
import { RULE_TEXT } from "./rule-texts";

/** The name of an object that a conflict only knows by its id; `null`: not known. */
export type NameOf = (id: string) => string | null;

const REASON: Record<MatchReason, string> = {
  confirmed: t("confirmed by you"),
  property: t("same value of “{key}”"),
  name: t("same type and name"),
  folder: t("same folder"),
  ends: t("same relationship between the same objects"),
};

/** Why two objects are the same. */
export const reasonText = (m: ImportMatch, key: string | null) => REASON[m.reason].replace("{key}", () => key ?? "");

/** The headings conflicts are listed under, the ones that lose something first. */
export const CONFLICTS: Record<ConflictKind, string> = {
  danglingReference: t("Something they need is missing"),
  invalidRelationship: t("Relationships that ArchiMate does not allow"),
  differentType: t("The id or key belongs to an object of another type"),
  duplicateMatch: t("Several objects in the file for one"),
  unknownType: t("Unknown element types"),
  notSupported: t("Sketches and canvases"),
  ambiguousMatch: t("Not clear which object here is meant"),
  idTaken: t("The id is used by something else here"),
  changedOnBoth: t("Changed here and in the file"),
  changedHere: t("Changed here since the file was made"),
  deletedHereChangedThere: t("Deleted here, changed in the file"),
  deletedHere: t("Deleted here since the file was made"),
};
export const CONFLICT_ORDER = Object.keys(CONFLICTS) as ConflictKind[];

const quoted = (name: string | null) => (name ? t("“{name}”", { name }) : t("(unnamed)"));

/** Name an object: “Customer” (Business Actor), Serving: “A” → “B”. */
function subject(c: ImportConflict, nameOf: NameOf): string {
  if (c.object === "other" && c.field === "property")
    return t("Property “{key}” of {object}", { key: c.key ?? "", object: named({ id: c.id, name: null }, nameOf) });
  const type = c.objectType ? typeName(c.objectType) : OBJECT[c.object];
  if (c.object === "relationship" && c.ends.length === 2) {
    const [from, to] = c.ends.map((e) => named(e, nameOf));
    return `${type}${c.name ? ` ${quoted(c.name)}` : ""}: ${from} → ${to}`;
  }
  return `${c.name ? quoted(c.name) : c.imported || c.id} (${type})`;
}

/** An empty name is an object without one; no name at all is an object nobody knows but by its id. */
function named(o: { id: string; name: string | null }, nameOf: NameOf): string {
  const name = o.name ?? nameOf(o.id);
  return name === null ? o.id : quoted(name);
}

function problem(c: ImportConflict, nameOf: NameOf): string {
  const object = subject(c, nameOf);
  const existing = c.existing ? named({ id: c.existing, name: null }, nameOf) : "";
  const listed = c.needs.map((n) => named(n, nameOf));
  const needs = listed.join(", ") + (c.kind === "ambiguousMatch" && c.parts > listed.length ? ", …" : "");
  const field = c.field ? FIELD[c.field] + (c.key ? ` ${c.key}` : "") : "";
  switch (c.kind) {
    case "danglingReference":
      return t("{object} needs {needs}: neither here nor coming in.", { object, needs });
    case "invalidRelationship":
      return c.violation ? t("{object} is {reason}.", { object, reason: RULE_TEXT[c.violation.reason] }) : t("{object} does not fit the others.", { object });
    case "differentType":
      return t("{object} has the id or key of {existing}, which is something else here.", { object, existing });
    case "duplicateMatch":
      return listed.length
        ? t("{object} would be {existing}, but {needs} is that already.", { object, existing, needs })
        : t("{object} is in the file more than once.", { object });
    case "ambiguousMatch":
      return t("{object} could be any of {n} objects here: {needs}.", { object, n: count(c.parts), needs });
    case "idTaken":
      return t("{object} has an id that something else uses here.", { object });
    case "unknownType":
      return t("{object} has a type that ArchiMate does not have.", { object });
    case "notSupported":
      return t("{object} cannot be imported by Beam yet.", { object });
    case "changedHere":
      return t("{object}: “{field}” was changed here; the file has the old value.", { object, field });
    case "changedOnBoth":
      return t("{object}: “{field}” was changed here and in the file.", { object, field });
    case "deletedHere":
      return t("{object} was deleted here; the file still has it.", { object });
    case "deletedHereChangedThere":
      return t("{object} was deleted here and changed in the file.", { object });
  }
}

const OUTCOME: Record<ConflictOutcome, string> = {
  leftOut: t("It is left out."),
  partsLeftOut: t("Figures and connections of this view left out: {n}."),
  endsKept: t("It stays connected as it is here."),
  addedAsNew: t("It comes in as a new object."),
  newId: t("It comes in with a new id."),
  laterWins: t("The later one counts."),
  taken: t("The file wins, unless you untick it."),
};

/** What is wrong, and what the import does about it. */
export const conflictText = (c: ImportConflict, nameOf: NameOf) => ({
  problem: problem(c, nameOf),
  outcome: OUTCOME[c.outcome].replace("{n}", () => count(c.parts)),
});
