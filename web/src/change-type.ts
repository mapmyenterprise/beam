// Change Type (story 97): Archi's "Set Concept Type" menu (SetConceptTypeExtensionContributionFactory)
// for the concepts selected on the canvas or in the model tree. The change itself is one core command
// (edit/change_type.rs), which checks the relationship rules again when it runs. Archi asks before
// relationships become Associations; Beam also names them.

import type { Command, Outcome } from "./commands";
import { dialog, para } from "./exchange";
import type { Inspection } from "./generated/Inspection";
import type { MagicGroup } from "./generated/MagicGroup";
import { t } from "./i18n";
import { GROUP_TEXT, menuIcon, RELATIONSHIP_TYPES } from "./magic-connector";
import type { MenuEntry } from "./menu";
import { label } from "./palette";

export interface ChangeTypeHost {
  inspect(id: string): Inspection;
  groups(): MagicGroup[];
  /** Relationships that would become Associations if the elements among `ids` got type `kind`. */
  conversions(ids: string[], kind: string): string[];
  /** Relationship types at least one of the relationships among `ids` can change to. */
  relationshipTypes(ids: string[]): string[];
  dispatch(command: Command): Outcome | undefined;
  /** Add "(Changed from …)" to the documentation of converted relationships? */
  note(): boolean;
  /** The changed concepts, by their new ids. */
  changed(ids: string[]): void;
}

/** "Change Type ▸" for these concepts; greyed when none of them can change (e.g. only junctions). */
export function changeTypeEntry(host: ChangeTypeHost, ids: string[]): MenuEntry {
  const infos = ids.map((id) => host.inspect(id));
  const elements = infos.filter((i) => i.category === "element" && i.kind !== "Junction");
  const relationships = infos.filter((i) => i.category === "relationship");
  const entries: MenuEntry[] = [];
  if (elements.length) {
    for (const g of host.groups()) {
      const kinds = g.kinds.filter((k) => k !== "Junction");
      const submenu = kinds.map((kind) => ({
        label: label(kind),
        icon: () => menuIcon(kind),
        // Archi: enabled when any selected element has another type.
        disabled: elements.every((e) => e.kind === kind),
        action: () => void changeElements(host, ids, kind),
      }));
      if (submenu.length) entries.push({ label: GROUP_TEXT[g.label] ?? g.label, submenu });
    }
  }
  if (relationships.length) {
    const allowed = new Set(host.relationshipTypes(ids));
    const submenu = RELATIONSHIP_TYPES.map((kind) => ({
      label: label(kind),
      disabled: !allowed.has(kind),
      action: () => finish(host, host.dispatch({ type: "changeType", ids, kind, note: false })),
    }));
    if (elements.length) entries.push({ label: t("Relations"), submenu });
    else entries.push(...submenu);
  }
  return entries.length ? { label: t("Change Type"), submenu: entries } : { label: t("Change Type"), disabled: true };
}

async function changeElements(host: ChangeTypeHost, ids: string[], kind: string) {
  const convert = host.conversions(ids, kind);
  if (convert.length && !(await confirmConversions(host, convert))) return;
  // `convert` is what the user agreed to: if more is affected by now, the core refuses.
  finish(host, host.dispatch({ type: "changeType", ids, kind, convert, note: host.note() }));
}

function finish(host: ChangeTypeHost, result: Outcome | undefined) {
  if (Array.isArray(result)) host.changed(result as string[]);
}

/** Archi's question, with the relationships it is about. */
async function confirmConversions(host: ChangeTypeHost, ids: string[]): Promise<boolean> {
  const list = document.createElement("ul");
  list.className = "delete-views";
  const line = (text: string) => list.appendChild(Object.assign(document.createElement("li"), { textContent: text }));
  for (const id of ids.slice(0, 12)) {
    const r = host.inspect(id);
    line(`${label(r.kind)}${r.name ? ` "${r.name}"` : ""} (${r.source?.name ?? ""} - ${r.target?.name ?? ""})`);
  }
  if (ids.length > 12) line(t("… and {n} more", { n: ids.length - 12 }));
  const answer = await dialog(
    t("Change Type"),
    [
      para(
        t("Some connected relationships for the chosen elements will become invalid by this operation. They will be converted to Association relationships."),
      ),
      list,
    ],
    [
      { label: t("OK"), value: "ok", primary: true },
      { label: t("Cancel"), value: "" },
    ],
    "change-type-dialog",
  );
  return answer === "ok";
}
