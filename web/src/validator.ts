// Validator tab (backlog 20): Archi's model Validator (com.archimatetool.hammer). The checks run
// in the core (crates/archimate-core/src/validator.rs); this shows them like Archi's Validator
// view: Errors, Warnings and Advice with Type, Description and Object, the explanation of the
// selected issue, and a way to reveal the object.

import { t } from "./i18n";

export interface ValidationIssue {
  severity: "error" | "warning" | "advice";
  name: string;
  description: string;
  /** Archi's HTML explanation; model text in it is escaped by the core. */
  explanation: string;
  object: string;
  object_label: string;
}

export interface ValidatorHandlers {
  validate(): ValidationIssue[] | null;
  /** Show the object: select it on its view or in the model tree, and inspect it. */
  reveal(id: string): void;
}

const CATEGORY: Record<ValidationIssue["severity"], string> = { error: t("Errors"), warning: t("Warnings"), advice: t("Advice") };

let issues: ValidationIssue[] | null = null;
let chosen = -1;

function h<K extends keyof HTMLElementTagNameMap>(tag: K, props: Partial<HTMLElementTagNameMap[K]> = {}, ...children: (Node | string)[]) {
  const e = document.createElement(tag);
  Object.assign(e, props);
  e.append(...children);
  return e;
}

/** Forget the last result (another model was opened). */
export function resetValidator() {
  issues = null;
  chosen = -1;
}

export function renderValidator(host: HTMLElement, handlers: ValidatorHandlers) {
  const run = h("button", { className: "primary", textContent: t("Validate") });
  run.dataset.action = "validate";
  run.title = t("Validate the model (Archi's Validator: all checks on)");
  run.addEventListener("click", () => {
    issues = handlers.validate();
    chosen = -1;
    renderValidator(host, handlers);
  });
  const head = h("div", { className: "val-head" }, run);
  if (issues === null) {
    host.replaceChildren(head, h("p", { className: "hint" }, t("Validate the model to list errors, warnings and advice, as Archi's Validator does.")));
    return;
  }
  const table = h("table", { className: "val-table" });
  table.append(h("thead", {}, h("tr", {}, h("th", {}, t("Type")), h("th", {}, t("Description")), h("th", {}, t("Object")))));
  const body = h("tbody");
  if (issues.length === 0) {
    // Archi's OKType.
    body.append(h("tr", { className: "val-ok" }, h("td", {}, t("OK")), h("td", {}, t("Everything is OK")), h("td")));
  }
  for (const severity of ["error", "warning", "advice"] as const) {
    const list = issues.map((issue, index) => ({ issue, index })).filter(({ issue }) => issue.severity === severity);
    if (list.length === 0) continue;
    const head = h(
      "tr",
      { className: `val-category ${severity}` },
      h("td", {
        colSpan: 3,
        textContent:
          list.length === 1
            ? t("{category} ({n} item)", { category: CATEGORY[severity], n: 1 })
            : t("{category} ({n} items)", { category: CATEGORY[severity], n: list.length }),
      }),
    );
    body.append(head);
    for (const { issue, index } of list) {
      const row = h(
        "tr",
        { className: `val-issue ${severity}${index === chosen ? " chosen" : ""}`, tabIndex: 0 },
        h("td", {}, issue.name),
        h("td", {}, issue.description),
        h("td", {}, issue.object_label),
      );
      row.dataset.object = issue.object;
      row.addEventListener("click", () => {
        chosen = index;
        renderValidator(host, handlers);
      });
      row.addEventListener("dblclick", () => handlers.reveal(issue.object));
      row.addEventListener("keydown", (e) => {
        if (e.key === "Enter") handlers.reveal(issue.object);
      });
      body.append(row);
    }
  }
  table.append(body);
  const counts = (["error", "warning", "advice"] as const)
    .map((s) => `${issues!.filter((i) => i.severity === s).length} ${CATEGORY[s].toLowerCase()}`)
    .join(", ");
  head.append(h("span", { className: "muted" }, counts));
  const explain = h("div", { className: "val-explain" });
  const issue = issues[chosen];
  if (issue) {
    const reveal = h("button", { textContent: t("Reveal Object") });
    reveal.addEventListener("click", () => handlers.reveal(issue.object));
    const text = h("div");
    text.innerHTML = issue.explanation; // static Archi texts; model text escaped in the core
    explain.append(h("strong", {}, issue.name), text, reveal);
  } else {
    explain.append(h("p", { className: "hint" }, t("Select an issue to see its explanation; double-click to reveal the object.")));
  }
  host.replaceChildren(head, h("div", { className: "val-body" }, h("div", { className: "val-list" }, table), explain));
}
