// Find / Replace (backlog 90c), Archi's dialog (`ED/ui/findreplace/FindReplaceDialog`) for the
// model tree: names of the model, elements and views, with options for relationships and user
// folders; Find (next or previous), Find All, Replace, Replace All. It stays open while you work,
// as Archi's does. Beyond Archi: documentation and property values can be searched too, and the
// number of matches shows while typing. The search and the replace are the core's (`find`,
// `Command::Replace`, one undo step).

import type { FindMatch } from "./generated/FindMatch";
import type { FindQuery } from "./generated/FindQuery";
import { t } from "./i18n";

export interface FindReplaceHost {
  find(query: FindQuery): FindMatch[];
  /** Replace in every match (`ids` null) or in the matches on `ids`; the changed objects, or undefined. */
  replace(query: FindQuery, replacement: string, ids: string[] | null): string[] | undefined;
  /** Select and reveal these objects in the model tree and show the first in the inspector. */
  select(ids: string[]): void;
  /** These objects from top to bottom of the model tree, as it is sorted (Archi searches in that order). */
  order(ids: string[]): string[];
  /** The first selected object of the tree (Find goes on from it, Replace works on it). */
  current(): string | null;
}

const KEY = "beam.findReplace";
let dlg: HTMLDialogElement | null = null;

function el<K extends keyof HTMLElementTagNameMap>(tag: K, props: Partial<HTMLElementTagNameMap[K]> = {}, ...children: (Node | string)[]) {
  const e = document.createElement(tag);
  Object.assign(e, props);
  e.append(...children);
  return e;
}

/** Saved options (Archi keeps them in its dialog settings). */
function remembered(): Partial<FindQuery> & { backward?: boolean } {
  try {
    return JSON.parse(localStorage.getItem(KEY) ?? "{}") as Partial<FindQuery>;
  } catch {
    return {};
  }
}

/** Open the dialog, or bring the open one to the front with the Find field selected. */
export function openFindReplace(host: FindReplaceHost) {
  if (dlg?.isConnected) {
    dlg.querySelector<HTMLInputElement>('[name="find"]')?.select();
    return;
  }
  const saved = remembered();
  const box = (name: string, label: string, on = false) => {
    const input = el("input", { type: "checkbox", name, checked: on });
    return el("label", { className: "opt" }, input, ` ${label}`);
  };
  const radio = (name: string, value: string, label: string, on: boolean) =>
    el("label", { className: "opt" }, el("input", { type: "radio", name, value, checked: on }), ` ${label}`);
  const find = el("input", { name: "find", type: "text", autocomplete: "off" });
  const replace = el("input", { name: "replace", type: "text", autocomplete: "off" });
  find.setAttribute("aria-label", t("Find:"));
  replace.setAttribute("aria-label", t("Replace With:"));
  const status = el("p", { className: "find-status" });
  status.setAttribute("role", "status");
  const fieldset = (legend: string, ...items: HTMLElement[]) => el("fieldset", {}, el("legend", {}, legend), ...items);
  const button = (label: string, action: () => void) => {
    const b = el("button", { type: "button" }, label);
    b.addEventListener("click", action);
    return b;
  };

  dlg = el("dialog", { className: "app-dialog find-replace" });
  const form = el("form", { method: "dialog" });
  form.append(
    el("label", { className: "opt row" }, el("span", {}, t("Find:")), find),
    el("label", { className: "opt row" }, el("span", {}, t("Replace With:")), replace),
    el(
      "div",
      { className: "find-groups" },
      fieldset(t("Direction"), radio("direction", "forward", t("Forward"), !saved.backward), radio("direction", "backward", t("Backward"), !!saved.backward)),
      fieldset(
        t("Options"),
        box("case_sensitive", t("Case Sensitive"), saved.case_sensitive),
        box("whole_word", t("Whole Word"), saved.whole_word),
        box("include_folders", t("Include Folders"), saved.include_folders),
        box("include_relations", t("Include Relations"), saved.include_relations),
      ),
      fieldset(
        t("Also search"),
        box("in_documentation", t("Documentation"), saved.in_documentation),
        box("in_properties", t("Property values"), saved.in_properties),
      ),
    ),
    status,
  );
  const value = (name: string) => form.querySelector<HTMLInputElement>(`[name="${name}"]`)!.checked;
  const query = (): FindQuery => ({
    text: find.value.replace(/[\r\n]/g, ""),
    case_sensitive: value("case_sensitive"),
    whole_word: value("whole_word"),
    include_folders: value("include_folders"),
    include_relations: value("include_relations"),
    in_documentation: value("in_documentation"),
    in_properties: value("in_properties"),
  });
  const backward = () => form.querySelector<HTMLInputElement>('[name="direction"][value="backward"]')!.checked;
  const save = () => {
    try {
      localStorage.setItem(KEY, JSON.stringify({ ...query(), text: undefined, backward: backward() }));
    } catch {
      // Not remembered.
    }
  };
  /** The objects with a match, each once. */
  const found = () => new Set(host.find(query()).map((m) => m.id));
  /** The same in the tree's order. */
  const targets = () => host.order([...found()]);
  const say = (text: string, notFound = false) => {
    status.textContent = text;
    status.classList.toggle("not-found", notFound);
  };
  // Beyond Archi: the number of matches while typing.
  const count = () => {
    const n = query().text ? found().size : 0;
    say(query().text ? (n === 1 ? t("1 match") : t("{n} matches", { n })) : "");
  };

  /** Archi's Find: the next (or previous) match after the selected object; no wrap-around. */
  const findNext = (): boolean => {
    const matches = found();
    const cur = host.current();
    const order = host.order([...new Set([...matches, ...(cur ? [cur] : [])])]);
    const at = cur ? order.indexOf(cur) : -1;
    const rest = backward() ? order.slice(0, at < 0 ? order.length : at).reverse() : order.slice(at + 1);
    const next = rest.find((id) => matches.has(id));
    if (!next) {
      say(t("Not Found"), true);
      return false;
    }
    host.select([next]);
    count();
    return true;
  };
  const findAll = () => {
    const ids = targets();
    if (!ids.length) return say(t("Not Found"), true);
    host.select(ids);
    count();
  };
  /** Archi's Replace: on the selected object if it matches, else Find. */
  const replaceOne = () => {
    const cur = host.current();
    if (cur && found().has(cur)) {
      host.replace(query(), replace.value.replace(/[\r\n]/g, ""), [cur]);
      host.select([cur]);
      count();
    } else findNext();
  };
  const replaceAll = () => {
    const changed = host.replace(query(), replace.value.replace(/[\r\n]/g, ""), null);
    if (!changed?.length) return say(t("Not Found"), true);
    host.select(changed);
    say(changed.length === 1 ? t("Replaced in 1 object") : t("Replaced in {n} objects", { n: changed.length }));
  };

  const run = (action: () => void) => () => {
    if (!query().text) return;
    save();
    action();
  };
  const buttons = el(
    "div",
    { className: "buttons" },
    // The submit button: without one, Enter does nothing in a form with two fields.
    el("button", { type: "submit", className: "primary" }, t("Find")),
    button(t("Find All"), run(findAll)),
    button(t("Replace"), run(replaceOne)),
    button(t("Replace All"), run(replaceAll)),
    button(t("Close"), () => dlg?.close()),
  );
  form.append(buttons);
  // Enter = Find (Archi's default button).
  form.addEventListener("submit", (ev) => {
    ev.preventDefault();
    run(findNext)();
  });
  form.addEventListener("input", count);
  form.addEventListener("change", save);
  dlg.addEventListener("keydown", (ev) => {
    // Ctrl+H here would open the browser's history.
    if ((ev.ctrlKey || ev.metaKey) && ev.key.toLowerCase() === "h") {
      ev.preventDefault();
      find.select();
    }
    if (ev.key === "Escape") dlg?.close();
  });
  dlg.addEventListener("close", () => {
    dlg?.remove();
    dlg = null;
  });
  dlg.append(el("h3", {}, t("Find/Replace")), form);
  document.body.appendChild(dlg);
  // Modeless, as Archi's: the model stays usable while the dialog is open.
  dlg.show();
  find.focus();
}
