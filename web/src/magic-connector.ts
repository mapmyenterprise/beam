// Archi's Magic Connector (`MagicConnectionCreationTool`, story 90a): the menus that open when a
// connection from a concept ends on another concept (the relationships Archi allows, both ways) or
// on empty space (a new element with a relationship to it). What is allowed, and the one-step
// "Create Element" command, come from the core (crates/archimate-core/src/magic.rs and
// edit/magic.rs), checked against real Archi (tests/build-fixture-magic-connector.ajs).

import { t } from "./i18n";
import type { MenuEntry } from "./menu";
import type { MagicGroup } from "./generated/MagicGroup";
import type { MagicRelation } from "./generated/MagicRelation";
import { elementIcon, fitIcons, label } from "./palette";

/** `ArchiLabelProvider.getRelationshipPhrase`: [forward, reverse]. */
const PHRASES: Record<string, [string, string]> = {
  CompositionRelationship: [t("Composed of"), t("Composed in")],
  AggregationRelationship: [t("Aggregates"), t("Aggregated in")],
  AssignmentRelationship: [t("Assigned to"), t("Has Assigned")],
  RealizationRelationship: [t("Realizes"), t("Realized by")],
  ServingRelationship: [t("Serves"), t("Served by")],
  AccessRelationship: [t("Accesses"), t("Accessed by")],
  InfluenceRelationship: [t("Influences"), t("Influenced by")],
  TriggeringRelationship: [t("Triggers"), t("Triggered by")],
  FlowRelationship: [t("Flows to"), t("Flows from")],
  SpecializationRelationship: [t("Specializes"), t("Specialized by")],
  AssociationRelationship: [t("Associated to"), t("Associated from")],
};

/** The relationship types in Archi's menu order. */
export const RELATIONSHIP_TYPES = Object.keys(PHRASES);

/** The tool's group texts (`MagicConnectionCreationTool_0…9`). */
export const GROUP_TEXT: Record<string, string> = {
  Strategy: t("Strategy"),
  Business: t("Business"),
  Application: t("Application"),
  Technology: t("Technology"),
  Physical: t("Physical"),
  Motivation: t("Motivation"),
  "Implementation & Migration": t("Implementation & Migration"),
  Other: t("Other"),
};

/** "Assigned to", "Has Assigned", …: how Archi's menu names a relationship type in a direction. */
export function relationshipPhrase(kind: string, reverse: boolean): string {
  return PHRASES[kind]?.[reverse ? 1 : 0] ?? label(kind);
}

/** An element type's palette icon for a menu entry (cropped like the palette's, once in the page). */
export function menuIcon(kind: string): Element {
  const holder = document.createElement("span");
  const svg = elementIcon(kind);
  holder.append(svg);
  fitIcons(holder); // uses the size the palette measured, if it did
  if (svg.dataset.fill) requestAnimationFrame(() => svg.parentElement && fitIcons(svg.parentElement));
  return svg;
}

/**
 * The menu for a connection from one concept to another (`addConnectionActions(menu, source,
 * target)`): the types allowed from source to target, a line, then those allowed the other way
 * ("Has Assigned", "Realized by", …), which create the relationship from target to source.
 * The type name is shown on the right.
 */
export function connectionEntries(forward: string[], reverse: string[], pick: (kind: string, reverse: boolean) => void): MenuEntry[] {
  const item = (kind: string, rev: boolean): MenuEntry => ({ label: relationshipPhrase(kind, rev), hint: label(kind), action: () => pick(kind, rev) });
  return [...forward.map((k) => item(k, false)), ...(forward.length && reverse.length ? (["-"] as MenuEntry[]) : []), ...reverse.map((k) => item(k, true))];
}

/**
 * The menu for a connection to empty space. Archi's default: relationship ▸ group ▸ element type;
 * `elementsFirst` (Ctrl held, Archi's `MAGIC_CONNECTOR_POLARITY` toggled): group ▸ element type ▸
 * relationship. `allowed`: the view's viewpoint (Archi hides what it does not allow). Physical has its
 * own group in both orders (Archi leaves it out of the elements-first menu).
 */
export function newElementEntries(
  menu: MagicRelation[],
  groups: MagicGroup[],
  allowed: (kind: string) => boolean,
  elementsFirst: boolean,
  pick: (relationship: string, kind: string) => void,
): MenuEntry[] {
  const element = (kind: string, submenu?: MenuEntry[], action?: () => void): MenuEntry => ({
    label: label(kind),
    icon: () => menuIcon(kind),
    submenu,
    action,
  });
  if (!elementsFirst) {
    return menu
      .filter((r) => allowed(r.kind))
      .map((r) => {
        const sub: MenuEntry[] = r.groups
          .map((g) => ({ g, kinds: g.kinds.filter(allowed) }))
          .filter(({ kinds }) => kinds.length)
          .map(({ g, kinds }) => ({ label: GROUP_TEXT[g.label] ?? g.label, submenu: kinds.map((k) => element(k, undefined, () => pick(r.kind, k))) }));
        return { label: relationshipPhrase(r.kind, false), hint: label(r.kind), submenu: sub };
      })
      .filter((e) => e.submenu.length);
  }
  const relationsFor = (kind: string) => menu.filter((r) => allowed(r.kind) && r.groups.some((g) => g.kinds.includes(kind))).map((r) => r.kind);
  return groups
    .map((g) => {
      const items = g.kinds
        .filter((k) => allowed(k))
        .map((k) => ({ k, rels: relationsFor(k) }))
        .filter(({ rels }) => rels.length)
        .map(({ k, rels }) =>
          element(
            k,
            rels.map((rel) => ({ label: relationshipPhrase(rel, false), hint: label(rel), action: () => pick(rel, k) })),
          ),
        );
      return { label: GROUP_TEXT[g.label] ?? g.label, submenu: items };
    })
    .filter((e) => e.submenu.length);
}
