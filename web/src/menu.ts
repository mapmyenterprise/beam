// Popup menus (context menus, header drop-downs) with sections and fly-out submenus.

import { t } from "./i18n";

export interface MenuItem {
  label: string;
  action?: () => void;
  disabled?: boolean;
  /** Keyboard shortcut shown on the right. */
  hint?: string;
  submenu?: MenuEntry[];
  /** A toggle or choice: shows a check mark when true (`false` keeps the space). */
  checked?: boolean;
  /** A small picture before the label (made when the menu opens), e.g. an element type's icon. */
  icon?: () => Element;
}
/** `"-"` = separator; `{ heading }` = small section title. */
export type MenuEntry = MenuItem | "-" | { heading: string };

let open: HTMLElement[] = [];

export function closeMenu() {
  for (const m of open) m.remove();
  open = [];
}

export function menuOpen(): boolean {
  return open.length > 0;
}

/** Is `node` inside any open menu? */
export function inMenu(node: Node): boolean {
  return open.some((m) => m.contains(node));
}

function build(entries: MenuEntry[], level: number): HTMLElement {
  const menu = document.createElement("div");
  menu.className = "menu";
  menu.setAttribute("role", "menu");
  menu.dataset.level = String(level);
  for (const e of entries) {
    if (e === "-") {
      menu.appendChild(document.createElement("hr"));
      continue;
    }
    if ("heading" in e) {
      const t = document.createElement("div");
      t.className = "title";
      t.textContent = e.heading;
      menu.appendChild(t);
      continue;
    }
    const b = document.createElement("button");
    b.setAttribute("role", "menuitem");
    b.disabled = !!e.disabled;
    b.textContent = e.label;
    if (e.icon) b.prepend(e.icon());
    if (e.checked !== undefined) {
      b.setAttribute("role", "menuitemcheckbox");
      b.setAttribute("aria-checked", String(e.checked));
      const check = document.createElement("span");
      check.className = "check";
      check.textContent = e.checked ? "✓" : "";
      b.prepend(check);
    }
    if (e.hint || e.submenu) {
      const k = document.createElement("kbd");
      // Key names as the language shows them (Strg+Z in German): each part of the shortcut.
      k.textContent = e.submenu
        ? "▸"
        : e
            .hint!.split("+")
            .map((part) => t(part))
            .join("+");
      b.appendChild(k);
    }
    if (e.submenu) {
      b.setAttribute("aria-haspopup", "menu");
      const openSub = () => {
        // Close deeper menus, then open this one next to the item.
        for (const m of open.filter((m) => Number(m.dataset.level) > level)) m.remove();
        open = open.filter((m) => Number(m.dataset.level) <= level);
        const r = b.getBoundingClientRect();
        // A submenu goes the way its menu went, so deep menus do not fold back over their parents.
        place(build(e.submenu!, level + 1), r.right - 2, r.top - 4, r.left, menu.dataset.flipped === "1");
      };
      b.addEventListener("mouseenter", openSub);
      b.addEventListener("click", openSub);
    } else {
      b.addEventListener("mouseenter", () => {
        for (const m of open.filter((m) => Number(m.dataset.level) > level)) m.remove();
        open = open.filter((m) => Number(m.dataset.level) <= level);
      });
      b.addEventListener("click", () => {
        closeMenu();
        e.action?.();
      });
    }
    menu.appendChild(b);
  }
  return menu;
}

/**
 * Add a menu at (x, y), kept inside the window; `flipX` = where to go if it doesn't fit right
 * (or first, with `preferLeft`, when it fits there).
 */
function place(menu: HTMLElement, x: number, y: number, flipX?: number, preferLeft = false) {
  document.body.appendChild(menu);
  open.push(menu);
  const r = menu.getBoundingClientRect();
  const goLeft = flipX !== undefined && ((preferLeft && flipX - r.width + 2 >= 4) || x + r.width > window.innerWidth - 4);
  if (goLeft) menu.dataset.flipped = "1";
  const left = goLeft && flipX !== undefined ? flipX - r.width + 2 : x + r.width > window.innerWidth - 4 ? window.innerWidth - r.width - 4 : x;
  menu.style.left = `${Math.max(4, left)}px`;
  menu.style.top = `${Math.max(4, Math.min(y, window.innerHeight - r.height - 4))}px`;
}

/** Popup menu at a screen position. */
export function showMenu(x: number, y: number, title: string | null, entries: MenuEntry[]) {
  closeMenu();
  place(build(title ? [{ heading: title }, ...entries] : entries, 0), x + 2, y + 2);
}

/** Drop-down below a button. */
export function showMenuBelow(anchor: HTMLElement, entries: MenuEntry[]) {
  const r = anchor.getBoundingClientRect();
  closeMenu();
  place(build(entries, 0), r.left, r.bottom + 2);
}
