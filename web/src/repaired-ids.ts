// What Beam repaired in a damaged file (story 159): objects without an id, or with another object's,
// got new ids when the file was read. The user hears which ones; the core tells each once.

import type { RepairedId } from "./generated/RepairedId";
import { dialog } from "./exchange";
import { t } from "./i18n";
import { label } from "./palette";

/** The list stays readable, however damaged the file is. */
const SHOWN = 100;

const KINDS: Record<string, string> = {
  Model: t("Model"),
  Folder: t("Folder"),
  Profile: t("Specialization"),
  ArchimateDiagramModel: t("View"),
  SketchModel: t("View"),
  CanvasModel: t("View"),
  DiagramObject: t("Figure"),
  Connection: t("Connection"),
  DiagramModelConnection: t("Connection"),
};

/** `opened`: the file was opened; otherwise it came into the open model or onto the server. */
export async function tellRepairs(repaired: RepairedId[], opened: boolean): Promise<void> {
  if (repaired.length === 0) return;
  const p = (text: string) => Object.assign(document.createElement("p"), { textContent: text });
  const list = document.createElement("ul");
  list.className = "repaired-ids";
  for (const r of repaired.slice(0, SHOWN)) {
    const li = document.createElement("li");
    const what = document.createElement("b");
    what.textContent = [KINDS[r.kind] ?? label(r.kind), r.name && t("“{name}”", { name: r.name })].filter(Boolean).join(" ");
    const why = r.was === null ? t("had no id") : t("had the id of another object");
    li.append(what, " ", r.view === null ? why : `${t("in the view “{view}”", { view: r.view })}, ${why}`);
    li.title = r.was === null ? r.id : `${r.was} → ${r.id}`;
    list.appendChild(li);
  }
  if (repaired.length > SHOWN)
    list.appendChild(Object.assign(document.createElement("li"), { textContent: t("and {count} more", { count: repaired.length - SHOWN }) }));
  await dialog(
    t("Damaged File Repaired"),
    [
      p(t("In this file some objects had no id, or the same id as another object. Beam gave them ids of their own. Nothing was removed.")),
      list,
      p(t("Where an id was there twice, what referred to it now belongs to the last object that had it, as in Archi. Please check these objects.")),
      p(opened ? t("The file itself stays as it is until you save.") : t("The file itself stays as it is.")),
    ],
    [{ label: t("OK"), value: "ok", primary: true }],
    "repaired",
  );
}
