// Order of the model tree like Archi's (story 103). Archi's TreeModelViewer sorts each folder's
// children with a ViewerComparator over java.text.Collator.getInstance(): folders first (only user
// folders are sorted, top-level folders keep the model's order), then concepts and views by the
// label the tree shows (without a relationship's " (source - target)"). The sort is stable.
//
// Java's Collator ignores white space and dashes at the first level ("Order Service" sorts as
// "OrderService", after "Orders"); the browser's Intl.Collator does not, so the comparison below
// compares without them first. Checked against Java's Collator in web/unit/tree-model.test.mjs
// (oracle: tests/build-fixture-tree-order.ajs).

import type { TreeNode } from "./generated/TreeNode";

/** Characters Java's default collation rules treat as ignorable: white space and dashes. */
const IGNORABLE = /[\-\s\u00A0\u2000-\u200B\u3000\uFEFF\u00AD\u2010-\u2015\u2212]/g;

/** A label prepared for comparing. */
export interface SortKey {
  label: string;
  /** The label without ignorable characters. */
  bare: string;
  /** How many ignorable characters it had. */
  ignored: number;
}

/** Labels compared like Archi's tree compares them (Java's Collator), in language `lang`. */
export class Collation {
  private readonly base: (a: string, b: string) => number;
  private readonly accent: (a: string, b: string) => number;
  private readonly full: (a: string, b: string) => number;

  constructor(lang: string) {
    this.base = new Intl.Collator(lang, { sensitivity: "base" }).compare;
    this.accent = new Intl.Collator(lang, { sensitivity: "accent" }).compare;
    this.full = new Intl.Collator(lang).compare;
  }

  key(label: string): SortKey {
    const bare = label.replace(IGNORABLE, "");
    return { label, bare, ignored: label.length - bare.length };
  }

  /** Letters first, then accents, then the ignored characters, then case (Java's levels, roughly). */
  compareKeys(a: SortKey, b: SortKey): number {
    if (a.label === b.label) return 0;
    return this.base(a.bare, b.bare) || this.accent(a.bare, b.bare) || a.ignored - b.ignored || this.full(a.bare, b.bare) || this.full(a.label, b.label);
  }

  compare(a: string, b: string): number {
    return this.compareKeys(this.key(a), this.key(b));
  }
}

/** The tree with every folder's children in Archi's order (a new tree; `nodes` is not changed). */
export function sortTree(nodes: TreeNode[], collation: Collation): TreeNode[] {
  const level = (list: TreeNode[]): TreeNode[] => {
    const rows = list.map((n) => ({
      n: n.children.length ? { ...n, children: level(n.children) } : n,
      folder: n.kind === "folder",
      key: collation.key(n.label),
    }));
    // Array.prototype.sort is stable: equal labels keep the model's order, as in Archi.
    rows.sort((a, b) => {
      if (a.folder !== b.folder) return a.folder ? -1 : 1;
      if (a.folder && (a.n.top || b.n.top)) return 0;
      return collation.compareKeys(a.key, b.key);
    });
    return rows.map((r) => r.n);
  };
  return level(nodes);
}
