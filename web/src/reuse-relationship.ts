// Archi's "New Connection" dialog (`CreateDiagramArchimateConnectionWithDialogCommand`,
// `ChooseRelationDialog`, story 99): when relationships of the chosen type already link the two
// concepts, "Select" shows one of them on the view, "New" creates another. Unlike in Archi, where Esc
// means "New", closing the dialog with Esc creates nothing.

import { dialog, para } from "./exchange";
import type { Ref } from "./generated/Ref";
import { t } from "./i18n";
import { label } from "./palette";

/** The relationship to show, "new" for another one, null for neither. */
export async function chooseRelationship(existing: Ref[], source: string, target: string): Promise<string | null> {
  const list = document.createElement("select");
  list.className = "relationship-list";
  list.size = Math.min(8, Math.max(4, existing.length));
  for (const r of existing) list.add(new Option(r.name, r.id));
  list.selectedIndex = 0;
  list.addEventListener("dblclick", () => list.closest("dialog")!.close("select"));
  const answer = dialog(
    `${t("New Connection")}: ${label(existing[0].kind)}`,
    [
      para(t("A relationship of this type already exists between '{source}' and '{target}'.", { source, target })),
      para(t('Select the relationship to show and click "Select", or click "New" to create a new relationship.')),
      list,
    ],
    [
      { label: t("New"), value: "new" },
      { label: t("Select"), value: "select", primary: true },
    ],
    "reuse-dialog",
  );
  switch (await answer) {
    case "select":
      return list.value;
    case "new":
      return "new";
    default:
      return null;
  }
}
