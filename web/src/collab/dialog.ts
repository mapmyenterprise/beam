// Small pieces the account and sharing dialogs have in common (stories 137-139): labelled fields,
// a dialog that removes itself, and a confirmation in the app's own dialog style. Every text goes in
// through textContent, so what the server sends is never read as HTML.

import { lang, t } from "../i18n";

/** A time as the user's locale writes it; empty when not known. */
export const when = (ms: number | null) => (ms === null ? "" : new Date(ms).toLocaleString(lang, { dateStyle: "short", timeStyle: "short" }));

export function el<K extends keyof HTMLElementTagNameMap>(tag: K, className = "", text = ""): HTMLElementTagNameMap[K] {
  const e = document.createElement(tag);
  if (className) e.className = className;
  if (text) e.textContent = text;
  return e;
}

export function button(label: string, onClick: () => void, className = ""): HTMLButtonElement {
  const b = el("button", className, label);
  b.type = "button";
  b.addEventListener("click", onClick);
  return b;
}

/** A label with its input inside (the label names the input for keyboard and screen reader users). */
export function field(label: string, input: HTMLElement, className = "field"): HTMLLabelElement {
  const l = el("label", className);
  l.append(el("span", "", label), input);
  return l;
}

export function input(name: string, options: Partial<HTMLInputElement> = {}): HTMLInputElement {
  const i = el("input");
  i.name = name;
  Object.assign(i, options);
  return i;
}

/** The line a dialog shows what went wrong in (`role=alert`). */
export function errorLine(): HTMLParagraphElement {
  const p = el("p", "error");
  p.setAttribute("role", "alert");
  p.hidden = true;
  return p;
}

export function showError(line: HTMLElement, text: string | null) {
  line.hidden = text === null;
  line.textContent = text ?? "";
}

/** Copy `text`; the clipboard API needs a secure context, so a plain-HTTP server falls back. */
async function copyText(text: string, source: HTMLInputElement): Promise<void> {
  try {
    await navigator.clipboard.writeText(text);
    return;
  } catch {
    source.select();
    if (!document.execCommand("copy")) throw new Error("copy failed");
  }
}

/** A secret that is shown only now (a link, a token): the text, a field with it called `id`, "Copy". */
export function copyBox(id: string, label: string, text: string, secret: string, manual: string): Node[] {
  const out = input(id, { type: "text", readOnly: true, value: secret, autocomplete: "off" });
  out.id = id;
  out.setAttribute("aria-label", label);
  const copied = el("span", "note");
  copied.setAttribute("role", "status");
  const copy = button(t("Copy"), () => {
    copyText(secret, out).then(
      () => (copied.textContent = t("Copied.")),
      () => (copied.textContent = manual),
    );
  });
  copy.id = `${id}-copy`;
  const row = el("div", "copy-row");
  row.append(out, copy);
  return [el("p", "", text), row, copied];
}

export interface Modal {
  dlg: HTMLDialogElement;
  /** Close and remove it; `closed` resolves. */
  close(): void;
  closed: Promise<void>;
}

/** A modal app dialog on the page; Esc and `close()` remove it. */
export function openModal(className: string, label: string, ...content: Node[]): Modal {
  const dlg = el("dialog", `app-dialog ${className}`);
  dlg.setAttribute("aria-label", label);
  dlg.append(...content);
  let done!: () => void;
  const closed = new Promise<void>((resolve) => (done = resolve));
  dlg.addEventListener("close", () => {
    dlg.remove();
    done();
  });
  document.body.appendChild(dlg);
  dlg.showModal();
  return { dlg, closed, close: () => dlg.close() };
}

/** Ask before something that cannot be undone; resolves to the answer. */
export function confirmDialog(title: string, text: string, action: string): Promise<boolean> {
  return new Promise((resolve) => {
    let yes = false;
    const ok = button(
      action,
      () => {
        yes = true;
        modal.close();
      },
      "primary danger",
    );
    const cancel = button(t("Cancel"), () => modal.close());
    const buttons = el("div", "buttons");
    buttons.append(cancel, ok);
    const p = el("p", "", text);
    const modal = openModal("confirm", title, el("h3", "", title), p, buttons);
    cancel.focus();
    void modal.closed.then(() => resolve(yes));
  });
}
