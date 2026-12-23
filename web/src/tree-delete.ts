// The model tree's Delete (story 93): Archi deletes the selected concepts, views and user folders
// from the model and asks first (views/tree/actions/DeleteAction): with a warning when something is
// referenced in a view (DeleteCommandHandler.hasDiagramReferences), else because
// SHOW_WARNING_ON_DELETE_FROM_TREE is on by default. Beam also names the views.

import { dialog, para } from "./exchange";
import { t } from "./i18n";

/** Ask before a model tree Delete; `views` are the names of the views it changes. True = delete. */
export async function confirmTreeDelete(views: string[]): Promise<boolean> {
  const body: HTMLElement[] = [];
  if (views.length) {
    body.push(para(t("One or more of the elements you have selected is referenced in one or more Views.")));
    const list = document.createElement("ul");
    list.className = "delete-views";
    for (const name of views.slice(0, 12)) {
      const li = document.createElement("li");
      li.textContent = name;
      list.appendChild(li);
    }
    if (views.length > 12) {
      const li = document.createElement("li");
      li.textContent = t("… and {n} more", { n: views.length - 12 });
      list.appendChild(li);
    }
    body.push(list);
  }
  body.push(para(t("Are you sure you want to delete the selected element(s)?")));
  const answer = await dialog(
    t("Delete"),
    body,
    [
      { label: t("Yes"), value: "yes", primary: true },
      { label: t("No"), value: "no" },
    ],
    "delete-dialog",
  );
  return answer === "yes";
}
