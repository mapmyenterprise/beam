// UI language (backlog 29, docs/DECISIONS.md): English is the source. A text is its own key,
// t("Delete from view"); a language file maps the English text to the translation
// (src/i18n/<lang>.json). Missing entries fall back to English. `{name}` marks a parameter.
// Contributors add a language by copying de.json, translating the values and adding it to LANGUAGES.

import de from "./i18n/de.json";

/** Languages offered in the picker: code -> name in that language. */
export const LANGUAGES: Record<string, string> = { en: "English", de: "Deutsch" };
const TABLES: Record<string, Record<string, string>> = { de };
const KEY = "beam.lang";

function initial(): string {
  try {
    const saved = localStorage.getItem(KEY);
    if (saved && saved in LANGUAGES) return saved;
  } catch {
    // Storage blocked: follow the browser.
  }
  const browser = (navigator.language || "en").slice(0, 2).toLowerCase();
  return browser in LANGUAGES ? browser : "en";
}

/** The current UI language. */
export const lang = initial();

/** The text in the current language; `{key}` placeholders are filled from `params`. */
export function t(text: string, params?: Record<string, string | number>): string {
  const table = TABLES[lang];
  let s = table && Object.hasOwn(table, text) ? table[text] : text;
  if (params) s = s.replace(/\{(\w+)\}/g, (m, k: string) => (Object.hasOwn(params, k) ? String(params[k]) : m));
  return s;
}

/** The undo label of an import with the name of its file, as the core makes it (`import_review.rs`), or of a release (56). */
const NAMED_LABEL = /^(Import Model|Import Open Exchange File|Import CSV|Restore Release): /;

/** An undo label in the current language. Of an import or a release the part up to the colon: then comes a name. */
export function actionLabel(label: string): string {
  const what = NAMED_LABEL.exec(label)?.[1];
  return what ? t(what) + label.slice(what.length) : t(label);
}

/** Switch language: remembered, then the page reloads so every part is drawn again. */
export function setLanguage(code: string) {
  try {
    localStorage.setItem(KEY, code);
  } catch {
    // Not remembered; the reload shows the browser's language again.
  }
  location.reload();
}

/** Translate the static page (index.html): text nodes and title/placeholder/aria-label attributes. */
export function translateStatic(root: ParentNode = document.body) {
  if (lang === "en") return;
  const table = TABLES[lang] ?? {};
  const walker = document.createTreeWalker(root, NodeFilter.SHOW_TEXT);
  for (let n = walker.nextNode(); n; n = walker.nextNode()) {
    const text = n.textContent ?? "";
    const key = text.trim();
    if (key && table[key]) n.textContent = text.replace(key, table[key]);
  }
  root.querySelectorAll<HTMLElement>("[title], [placeholder], [aria-label]").forEach((e) => {
    for (const a of ["title", "placeholder", "aria-label"]) {
      const v = e.getAttribute(a);
      if (v && table[v]) e.setAttribute(a, table[v]);
    }
  });
}
