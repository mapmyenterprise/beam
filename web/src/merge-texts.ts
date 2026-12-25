// What a merge of two versions (story 177) asks, in words, for people who never used a version control
// system: "here" is the open model, the other version is called by its file. Plain texts; the page puts
// them into text nodes.

import { FIELD, LISTS, OBJECT, typeName } from "./change-texts";
import type { MergeConflict } from "./generated/MergeConflict";
import type { MergeConflictKind } from "./generated/MergeConflictKind";
import { t } from "./i18n";
import { RULE_TEXT } from "./rule-texts";

/** The headings, in the order they are listed; suggestions and mere information at the end. */
export const MERGE_KINDS: Record<MergeConflictKind, string> = {
  updateUpdate: t("Both changed the same"),
  deleteUpdate: t("One deleted what the other changed"),
  deleteUse: t("One deleted what the other uses now"),
  moveMove: t("Both moved it, to different places"),
  invalidRelationship: t("Relationships that ArchiMate does not allow"),
  junction: t("Junctions that do not fit together"),
  cycle: t("Each put one into the other"),
  connectionEnds: t("A connection was drawn between the old ends of a relationship"),
  damagedId: t("Ids that were in a file twice"),
  leftOut: t("Cannot be kept"),
  duplicate: t("Added by both, it seems"),
  nesting: t("Nested without a relationship"),
  order: t("Both changed the order"),
};
export const KIND_ORDER = Object.keys(MERGE_KINDS) as MergeConflictKind[];

const quoted = (name: string | null) => (name ? t("“{name}”", { name }) : t("(unnamed)"));

/** What it is about: “Customer”, (Business Actor) on “Overview”: Name. */
export function subjectText(c: MergeConflict): { name: string; rest: string } {
  const type = c.objectType ? typeName(c.objectType) : OBJECT[c.object];
  const of = c.object === "figure" || c.object === "connection" ? `${OBJECT[c.object]}, ${type}` : type;
  const field = c.field === "order" ? `${FIELD.order} ${LISTS[c.key ?? ""] ?? ""}` : c.field ? FIELD[c.field] + (c.key ? ` ${c.key}` : "") : "";
  const view = c.view ? ` ${t("on {view}", { view: quoted(c.view.name) })}` : "";
  return { name: quoted(c.name), rest: ` (${of})${view}${field && `: ${field}`}` };
}

/** What the heading and the values do not say; "" if they say all. */
export function reasonOf(c: MergeConflict): string {
  const names = c.about.map((a) => a.name || a.id).join(", ") + (c.aboutCount > c.about.length ? ", …" : "");
  switch (c.kind) {
    case "deleteUpdate":
      return c.aboutCount ? t("With it: {names}.", { names }) : "";
    case "deleteUse":
      return c.aboutCount ? t("Used by: {names}.", { names }) : "";
    case "invalidRelationship":
    case "junction":
      return c.violation ? t("Together, the two versions give a relationship that is not possible: {reason}.", { reason: RULE_TEXT[c.violation.reason] }) : "";
    case "cycle":
      return c.aboutCount ? t("With it: {names}.", { names }) : "";
    case "leftOut":
      return c.field ? t("The specialization is one for another type.") : t("What it needs is not there any more.");
    case "duplicate":
      return t("Two objects that look the same. As one, they keep what each side says; where the sides differ, you are asked.");
    case "nesting":
      return t("The relationship this figure was nested for is gone.");
    case "damagedId":
      return t("In these files, the same id can mean different objects.");
    default:
      return "";
  }
}
