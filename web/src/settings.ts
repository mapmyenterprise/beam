// Settings (Archi: Preferences): one dialog with a section list on the left. Sections register
// themselves; each draws its own controls and saves changes at once (kept in this browser).

import { t } from "./i18n";

export interface SettingsSection {
  id: string;
  label: string;
  render(root: HTMLElement): void;
}

const sections: SettingsSection[] = [];

export function addSettingsSection(section: SettingsSection) {
  sections.push(section);
}

/** Open Settings at `section` (default: the first); resolves when closed. */
export function openSettings(section?: string): Promise<void> {
  return new Promise((resolve) => {
    const dlg = document.createElement("dialog");
    dlg.className = "app-dialog settings-dialog";
    const h = document.createElement("h3");
    h.textContent = t("Settings");
    const nav = document.createElement("nav");
    const body = document.createElement("div");
    body.className = "settings-body";
    const show = (id: string) => {
      const s = sections.find((x) => x.id === id) ?? sections[0];
      for (const b of nav.querySelectorAll<HTMLButtonElement>("button")) b.classList.toggle("active", b.dataset.section === s.id);
      body.replaceChildren();
      body.dataset.section = s.id;
      s.render(body);
    };
    for (const s of sections) {
      const b = Object.assign(document.createElement("button"), { type: "button", textContent: s.label });
      b.dataset.section = s.id;
      b.addEventListener("click", () => show(s.id));
      nav.append(b);
    }
    const close = Object.assign(document.createElement("button"), { type: "button", textContent: t("Close"), className: "primary" });
    close.addEventListener("click", () => dlg.close());
    const buttons = document.createElement("div");
    buttons.className = "buttons";
    buttons.append(close);
    const main = document.createElement("div");
    main.className = "settings-main";
    main.append(nav, body);
    dlg.append(h, main, buttons);
    // Enter in a text field must not close the dialog.
    dlg.addEventListener("keydown", (ev) => {
      if (ev.key === "Enter" && (ev.target as HTMLElement).tagName === "INPUT") (ev.target as HTMLInputElement).blur();
    });
    dlg.addEventListener("close", () => {
      dlg.remove();
      resolve();
    });
    document.body.append(dlg);
    show(section ?? sections[0].id);
    dlg.showModal();
  });
}
