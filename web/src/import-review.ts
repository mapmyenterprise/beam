// Import with a review (story 61.2): before a file changes the open model, a dialog shows what it would
// change, with what does not fit; the user says how objects are matched and what is taken; Apply makes
// it one undo step. The core plans and imports (crates/archimate-core/src/import_review.rs), the
// decisions are kept in import-decisions.ts, the list of changes is that of the Compare tab
// (change-list.ts).
//
// Nothing changes before Apply. The plan is a WASM object that holds the file: it is freed when it is
// planned again, when the dialog closes, and when another model is opened. Everything from the file or
// the model gets into the page as text.

import { button, CHANGE, count, h, OBJECT, OBJECTS, painted, typeName } from "./change-texts";
import { ChangeList, setBox } from "./change-list";
import { CHANGES, keyOf, SIGNS, type Row } from "./compare-rows";
import { dialog, showError } from "./exchange";
import type { ImportConflict } from "./generated/ImportConflict";
import type { ImportMatch } from "./generated/ImportMatch";
import type { ImportOutcome } from "./generated/ImportOutcome";
import type { ImportPlan } from "./generated/ImportPlan";
import type { ImportSelection } from "./generated/ImportSelection";
import type { Inspection } from "./generated/Inspection";
import type { MatchSuggestion } from "./generated/MatchSuggestion";
import type { ObjectChange } from "./generated/ObjectChange";
import type { ObjectChangeKind } from "./generated/ObjectChangeKind";
import type { ComparedKind } from "./generated/ComparedKind";
import type { ReviewOptions } from "./generated/ReviewOptions";
import { t } from "./i18n";
import { ImportDecisions, type Taken } from "./import-decisions";
import { CONFLICT_ORDER, CONFLICTS, conflictText, reasonText } from "./import-texts";
import type { ArchiModel, ImportReview } from "./pkg/archimate";

/** What was picked to be imported. */
export type ImportFile = { name: string } & (
  { kind: "model"; bytes: Uint8Array } | { kind: "oef"; xml: string } | { kind: "csv"; elements?: string; relations?: string; properties?: string }
);

export interface ImportReviewHost {
  model(): ArchiModel | null;
  fileName(): string;
  /** Run `f` on the open model, which it does not change; throws without one. */
  read<T>(f: (model: ArchiModel) => T): T;
  /** Change the open model through the session. */
  change<T>(f: (model: ArchiModel) => T): T;
  explain(error: unknown): string;
  /** An object of the open model, `null` if it is not there. */
  inspect(id: string): Inspection | null;
  viewpointName(id: string): string;
}

export interface ImportReviews {
  /** Plan the import of `file` and let the user decide. */
  open(file: ImportFile): Promise<void>;
  /** Another model was opened: nothing of the review is left. */
  reset(): void;
}

const TITLE = { csv: t("Import CSV"), model: t("Import Model"), oef: t("Import Open Exchange File") };

/** Entries of a list of sentences drawn at once. */
const PART = 100;
/** Archi's messages drawn at once. */
const MESSAGES = 500;
/** Objects a note names. */
const NAMED = 5;
/** After a decision the check waits for the next one. */
const CHECK_AFTER = 250;

type Tab = "changes" | "conflicts" | "suggestions" | "matches";
type Problem = { error: string; id?: string; message?: string };

/** An error of the review as the core sends it, `null` if it is another one. */
export function problemOf(e: unknown): Problem | null {
  try {
    const p = JSON.parse(e instanceof Error ? e.message : String(e)) as Problem | null;
    return typeof p?.error === "string" ? p : null;
  } catch {
    return null;
  }
}

/** A long list of entries, a part at a time. */
export function paged<T>(tag: "ul" | "div", items: readonly T[], make: (item: T) => HTMLElement, part = PART): HTMLElement {
  const list = h(tag, { className: "imp-entries" });
  let shown = 0;
  const more = button("", "more", () => {
    const next = items.slice(shown, shown + part).map(make);
    shown += next.length;
    list.append(...next);
    more.hidden = shown >= items.length;
    more.textContent = t("Show {n} More", { n: count(Math.min(part, items.length - shown)) });
    next[0]?.querySelector("button")?.focus();
  });
  const first = items.slice(0, part).map(make);
  shown = first.length;
  list.append(...first);
  more.hidden = shown >= items.length;
  more.textContent = t("Show {n} More", { n: count(Math.min(part, items.length - shown)) });
  return h("div", {}, list, more);
}

/** "3 added, 2 changed" */
export function tally(changes: ObjectChange[]): string {
  const words: Record<ObjectChangeKind, string> = { added: t("added"), removed: t("removed"), changed: t("changed"), moved: t("moved") };
  return CHANGES.map((c) => [c, changes.filter((x) => x.change === c).length] as const)
    .filter(([, n]) => n)
    .map(([c, n]) => `${count(n)} ${words[c]}`)
    .join(", ");
}

function checkbox(label: string, name: string, checked: boolean, change: (on: boolean) => void, title = "") {
  const box = h("input", { type: "checkbox", checked });
  box.dataset.field = name;
  box.addEventListener("change", () => change(box.checked));
  return h("label", { title }, box, ` ${label}`);
}

export function initImportReviews(host: ImportReviewHost): ImportReviews {
  let current: { close(): void } | null = null;
  return {
    async open(file) {
      if (current || !host.model()) return;
      await new Promise<void>((resolve) => {
        const review = openReview(host, file, () => {
          current = null;
          resolve();
        });
        current = review;
      });
    },
    reset: () => current?.close(),
  };
}

function openReview(host: ImportReviewHost, file: ImportFile, closed: () => void): { close(): void } {
  let review: ImportReview | null = null;
  let plan: ImportPlan | null = null;
  let options: ReviewOptions = {
    source: file.name,
    update: false,
    updateAll: false,
    byName: false,
    similarNames: false,
    keyProperty: null,
    confirmed: [],
    apart: [],
    baseVersion: null,
  };
  const decisions = new ImportDecisions();
  /** Counts the decisions, so that what was worked out for one state is not used for the next. */
  let revision = 0;
  /** What does not come in because of the decisions, and for which of their states that was found out. */
  let checked: { revision: number; leftOut: ImportConflict[]; ms: number } = { revision: 0, leftOut: [], ms: 0 };
  let timer = 0;
  let running = false;
  /** The check that runs on its own after a decision: Apply waits for it instead of being off meanwhile. */
  let checking: Promise<boolean> | null = null;
  let open = true;
  let tab: Tab = "changes";
  let matchOf = new Map<string, ImportMatch>();
  /** The names of matched objects by their ids in the file. */
  let inFile = new Map<string, string | null>();
  /** The names of the objects the user said are new. */
  const apartNames = new Map<string, string>();
  /** The model changed meanwhile: what the plan shows differently since then. */
  let different: ObjectChange[] | null = null;
  let differentIds = new Set<string>();

  // ── the page ──

  const title = h("h3", { id: "imp-title" }, t("Import “{file}” into “{model}”", { file: file.name, model: host.fileName() }));
  const status = h("span", { className: "q-status" });
  status.setAttribute("role", "status");
  const error = h("div", { className: "q-error", hidden: true });
  error.setAttribute("role", "alert");
  const optionBar = h("fieldset", { className: "imp-options" });
  const notes = h("div", { className: "q-notes" });
  const tabBar = h("div", { className: "imp-tabs" });
  tabBar.setAttribute("role", "tablist");
  const kinds = h("div", { className: "imp-kinds", role: "group", ariaLabel: t("Take or leave out by kind") });
  const nothing = h("p", { className: "imp-nothing" });
  const list = new ChangeList({
    prefix: "imp",
    after: t("After the Import"),
    viewpointName: (id) => host.viewpointName(id),
    extras,
    badge,
    lead: t("Show:"),
    choose: { row: rowState, toggleRow, field: (c, f) => decisions.field(c, f), toggleField, hint },
  });
  const panels: Record<Tab, HTMLElement> = {
    changes: h("div", { className: "imp-panel" }, kinds, list.bar, list.body, nothing),
    conflicts: h("div", { className: "imp-panel imp-text" }),
    suggestions: h("div", { className: "imp-panel imp-text" }),
    matches: h("div", { className: "imp-panel imp-text" }),
  };
  for (const [name, el] of Object.entries(panels)) {
    el.id = `imp-${name}`;
    el.setAttribute("role", "tabpanel");
    el.setAttribute("aria-labelledby", `imp-tab-${name}`);
  }
  const leftOut = h("details", { className: "imp-left-out", open: true, hidden: true });
  const archiBtn = button(
    t("Import as Archi Does"),
    "as-archi",
    () => void asArchi(),
    t("Import the file at once exactly as Archi does: objects are matched by id only, and relationships that ArchiMate does not allow come in, too"),
  );
  const sum = h("span", { className: "imp-sum" });
  const cancelBtn = button(t("Cancel"), "cancel", () => mayClose() && close());
  const applyBtn = button(t("Apply"), "apply", () => void apply());
  applyBtn.className = "primary";
  const dlg = h(
    "dialog",
    { className: "app-dialog import-review" },
    h("div", { className: "imp-head" }, title, status),
    error,
    h("div", { className: "imp-main" }, optionBar, notes, tabBar, ...Object.values(panels), leftOut),
    h("div", { className: "imp-foot" }, archiBtn, sum, h("span", { className: "q-actions" }, cancelBtn, applyBtn)),
  );
  dlg.setAttribute("aria-labelledby", title.id);
  dlg.addEventListener("cancel", (ev) => {
    ev.preventDefault();
    if (!running && mayClose()) close();
  });
  // The browser can close a dialog without asking (Esc pressed twice).
  dlg.addEventListener("close", () => close());

  document.body.append(dlg);
  drawAll();
  dlg.showModal();
  void start();

  // ── planning ──

  async function start() {
    const made = await busy(t("Planning…"), () => {
      const seed = crypto.getRandomValues(new BigUint64Array(1))[0];
      return host.read((m) => {
        if (file.kind === "model") return m.planImportModel(file.bytes, options);
        if (file.kind === "oef") return m.planImportOef(file.xml, seed, options);
        return m.planImportCsv(file.elements, file.relations, file.properties, options);
      });
    });
    if (!made) return;
    if (!open) return drop(made);
    take(made);
    (applyBtn.disabled ? cancelBtn : applyBtn).focus();
  }

  /** Go on with a new plan; the one before gives its memory back. */
  function take(next: ImportReview) {
    drop(review);
    review = next;
    plan = JSON.parse(next.plan()) as ImportPlan;
    matchOf = new Map(plan.matches.map((m) => [m.existing, m]));
    inFile = new Map(plan.matches.map((m) => [m.imported, m.name]));
    decisions.setPlan(plan);
    different = null;
    differentIds = new Set();
    revision++;
    // Without decisions everything comes in as the plan shows it.
    checked = { revision: decisions.any ? -1 : revision, leftOut: [], ms: checked.ms };
    if (!tabs().some((x) => x.tab === tab)) tab = "changes";
    drawAll();
    check();
  }

  /** Plan again with other options, or on the model as it is now. The decisions go on. */
  async function planAgain(change: Partial<ReviewOptions>): Promise<boolean> {
    // The check that runs on its own blocks nothing on the page: what is clicked meanwhile comes after it.
    await checking;
    return planNow(change);
  }

  async function planNow(change: Partial<ReviewOptions> = {}): Promise<boolean> {
    if (running || !review) return false;
    const from = review;
    let next = { ...options, ...change };
    let gone = false;
    const made = await busy(t("Planning…"), () => {
      for (;;) {
        try {
          return host.read((m) => m.planImportAgain(from, next));
        } catch (e) {
          // A confirmed match with an object that someone deleted meanwhile.
          const p = problemOf(e);
          const confirmed = next.confirmed.filter((x) => x.existing !== p?.id && x.imported !== p?.id);
          if (p?.error !== "unknown-match" || confirmed.length === next.confirmed.length) throw e;
          next = { ...next, confirmed };
          gone = true;
        }
      }
    });
    if (!open) {
      drop(made);
      return false;
    }
    if (!made) {
      drawOptions();
      return false;
    }
    options = next;
    take(made);
    if (gone) showProblem(t("An object you had confirmed as the same is not in the model any more."));
    return true;
  }

  /** `work` after “Planning…” was painted; its errors are shown. */
  async function busy<T>(text: string, work: () => T, quiet = false): Promise<T | null> {
    running = true;
    showProblem("");
    dlg.setAttribute("aria-busy", "true");
    status.classList.add("busy");
    status.textContent = text;
    if (!quiet) drawFoot();
    const focused = document.activeElement as HTMLElement | null;
    try {
      await painted();
      return open ? work() : null;
    } catch (e) {
      failed(e);
      return null;
    } finally {
      running = false;
      dlg.removeAttribute("aria-busy");
      status.classList.remove("busy");
      status.textContent = "";
      if (open) {
        drawFoot();
        // A disabled button loses the focus; the keyboard must not start again at the top.
        if (!quiet && focused && dlg.contains(focused) && document.activeElement !== focused) focused.focus();
      }
    }
  }

  function failed(e: unknown) {
    const p = problemOf(e);
    const crashed = e instanceof WebAssembly.RuntimeError || e instanceof RangeError;
    const text = crashed ? t("it is too large or damaged") : p?.error === "import" ? (p.message ?? "") : host.explain(e);
    // Without a plan there is nothing to decide, and after a failure inside the core nothing goes on.
    if (!plan || crashed || p?.error === "other-model") {
      close();
      void showError(TITLE[file.kind], text);
    } else showProblem(p?.error === "too-large" ? `${text} ${t("Leave out a part of it, and import that part later.")}` : text);
  }

  function showProblem(text: string) {
    error.hidden = !text;
    error.textContent = text;
  }

  // ── checking and applying ──

  /** Find out what else stays out because of the decisions, soon. */
  function check() {
    clearTimeout(timer);
    dlg.dataset.checked = String(checked.revision === revision || !decisions.any);
    if (checked.revision === revision) return;
    if (!decisions.any) {
      checked = { ...checked, revision, leftOut: [] };
      return drawLeftOut();
    }
    timer = window.setTimeout(() => void (running ? check() : checkNow(true)), Math.max(CHECK_AFTER, checked.ms));
  }

  /** `false`: it was not found out. */
  function checkNow(quiet: boolean): Promise<boolean> {
    clearTimeout(timer);
    const from = review;
    if (!from || running) return Promise.resolve(false);
    checking = findLeftOut(from, quiet).finally(() => (checking = null));
    return checking;
  }

  async function findLeftOut(from: ImportReview, quiet: boolean): Promise<boolean> {
    const at = revision;
    let outdated = false;
    const outcome = await busy(
      t("Checking…"),
      () => {
        const start = performance.now();
        try {
          const text = host.read((m) => m.checkImport(from, decisions.selection()));
          checked.ms = performance.now() - start;
          return JSON.parse(text) as ImportOutcome;
        } catch (e) {
          outdated = problemOf(e)?.error === "outdated";
          if (outdated) return null;
          throw e;
        }
      },
      quiet,
    );
    if (outdated && open) {
      await movedOn();
      return false;
    }
    if (!outcome || !open) return false;
    checked = { ...checked, revision: at, leftOut: outcome.leftOut };
    dlg.dataset.checked = String(at === revision);
    drawLeftOut();
    return true;
  }

  async function apply() {
    await checking;
    const from = review;
    if (!from || running || !open || applyBtn.disabled) return;
    if (checked.revision !== revision) {
      const before = checked.leftOut.length;
      if (!(await checkNow(false))) return;
      // What nobody could see before is not done at once.
      if (checked.leftOut.length > before) {
        leftOut.scrollIntoView({ block: "nearest" });
        status.textContent = t("More stays out because of your decisions. Press Apply again to import the rest.");
        return;
      }
    }
    await importWith(from, decisions.selection(), decisions.taken());
  }

  async function asArchi() {
    await checking;
    const from = review;
    if (!from || running) return;
    if (decided() && !confirm(t("Import the file as Archi does? What you decided here does not count then."))) return;
    await importWith(from, { asArchi: true, reject: [], rules: [], accept: [], fields: [], drawings: [] }, null);
  }

  /** `taken`: the changes that come in; `null`: as Archi does it. */
  async function importWith(from: ImportReview, selection: ImportSelection, taken: ObjectChange[] | null) {
    let outdated = false;
    let steps = 0;
    const outcome = await busy(t("Importing…"), () => {
      try {
        return host.change((m) => {
          const before = m.version();
          const text = m.applyImport(from, selection);
          steps = m.version() - before;
          return JSON.parse(text) as ImportOutcome;
        });
      } catch (e) {
        outdated = problemOf(e)?.error === "outdated";
        if (outdated) return null;
        throw e;
      }
    });
    if (outdated && open) return movedOn();
    // Archi ends an import at the first thing it does not take.
    if (!outcome && open && !taken && !error.hidden) showProblem(t("Archi refuses this file: {message}", { message: error.textContent ?? "" }));
    if (!outcome || !open) return;
    const conflicts = plan!.conflicts.length;
    close();
    void showDone(steps ? taken : [], outcome, conflicts);
  }

  /** Someone changed the model since the plan: plan again, and say what is different now. */
  async function movedOn() {
    const before = decisions.signatures();
    // Not `planAgain`: the check that found it out is still going on.
    if (!(await planNow())) return;
    const asked = new Set(decisions.asked.map((a) => a.id));
    different = decisions.differentFrom(before).filter((c) => !asked.has(c.id));
    differentIds = new Set(different.map((c) => c.id));
    list.show(plan!.comparison);
    drawNotes();
  }

  function showDone(taken: ObjectChange[] | null, outcome: ImportOutcome, conflicts: number) {
    const out = new Set(outcome.leftOut.filter((c) => c.outcome === "leftOut").map((c) => c.id));
    const came = taken?.filter((c) => !out.has(c.id)) ?? null;
    const lines = [
      came === null
        ? t("“{file}” was imported as Archi does.", { file: file.name })
        : came.length
          ? t("“{file}” was imported: {changes}.", { file: file.name, changes: tally(came) })
          : t("Nothing was imported from “{file}”: the model is as before.", { file: file.name }),
    ];
    if (came?.length || came === null) lines.push(t("Undo takes the whole import back."));
    if (came && conflicts) lines.push(t("Conflicts, handled as the review said: {n}.", { n: count(conflicts) }));
    const messages = paged("ul", outcome.status, (m) => h("li", { className: m.startsWith("[Warn]") ? "warn" : "" }, m), MESSAGES);
    messages.firstElementChild!.className = "status-list";
    const details = h("details", {}, h("summary", {}, t("Archi's messages ({n})", { n: count(outcome.status.length) })), messages);
    return dialog(
      TITLE[file.kind],
      [...lines.map((text) => h("p", {}, text)), ...(outcome.status.length ? [details] : [])],
      [{ label: t("OK"), value: "ok", primary: true }],
      "status-dialog",
    );
  }

  // ── closing ──

  const decided = () => decisions.any || options.confirmed.length + options.apart.length > 0;

  function mayClose(): boolean {
    return !decided() || confirm(t("Close the import? The model stays as it is, and what you decided here is forgotten."));
  }

  function close() {
    if (!open) return;
    open = false;
    clearTimeout(timer);
    dlg.remove();
    drop(review);
    review = plan = null;
    closed();
  }

  // ── drawing ──

  function drawAll() {
    drawOptions();
    drawNotes();
    drawTabs();
    drawKinds();
    list.show(plan?.comparison ?? null);
    drawConflicts();
    drawSuggestions();
    drawMatches();
    drawLeftOut();
    drawFoot();
  }

  function drawOptions() {
    const { activeElement } = document;
    const focused = optionBar.contains(activeElement) ? (activeElement as HTMLElement).dataset.field : undefined;
    const set = (change: Partial<ReviewOptions>) => void planAgain(change);
    const keys = plan ? ((host.model()?.propertyKeys() ?? []) as string[]).filter(Boolean) : [];
    const key = h("select", {}, new Option(t("(no property)"), ""), ...keys.map((k) => new Option(k, k)));
    key.dataset.field = "keyProperty";
    key.value = options.keyProperty ?? "";
    key.addEventListener("change", () => set({ keyProperty: key.value || null }));
    const update =
      file.kind === "csv"
        ? []
        : [
            checkbox(t("Update existing objects and folders"), "update", options.update, (update) => set({ update, updateAll: update && options.updateAll })),
            checkbox(t("Update model information and top-level folders"), "updateAll", options.updateAll, (updateAll) => set({ updateAll })),
          ];
    if (update[1] && !options.update) update[1].querySelector("input")!.disabled = true;
    optionBar.replaceChildren(
      h("legend", {}, t("Objects are matched by id, and also …")),
      checkbox(
        t("by type and name"),
        "byName",
        options.byName,
        (byName) => set({ byName }),
        t("Elements by type and name, views and folders by name, relationships by what they connect"),
      ),
      h("label", { title: t("For example the id an object has in another tool") }, `${t("by the property")} `, key),
      checkbox(
        t("suggest similar names"),
        "similarNames",
        options.similarNames,
        (similarNames) => {
          tab = similarNames ? "suggestions" : "changes";
          set({ similarNames });
        },
        t("You decide for each one whether it is the same"),
      ),
      ...(update.length ? [h("span", { className: "imp-update" }, ...update)] : []),
    );
    if (focused) optionBar.querySelector<HTMLElement>(`[data-field="${focused}"]`)?.focus();
  }

  function drawNotes() {
    notes.replaceChildren();
    if (!plan) return;
    const link = (c: ObjectChange) => {
      const b = button(shortName(c), "show-change", () => showChange(c));
      b.className = "imp-link";
      return b;
    };
    if (different) {
      const text = different.length
        ? t("The model was changed meanwhile, so the import was planned again. Your decisions are kept. Different now:")
        : t("The model was changed meanwhile, so the import was planned again. Your decisions are kept.");
      const note = h("div", { className: "q-note outdated" }, text, " ", ...different.slice(0, NAMED).flatMap((c) => [link(c), " "]));
      if (different.length > NAMED) note.append(t("… and {n} more", { n: count(different.length - NAMED) }));
      notes.append(note);
    }
    const { asked } = decisions;
    if (asked.length) {
      const note = h(
        "div",
        { className: "q-note asked" },
        h(
          "p",
          {},
          t("Decide again: what you decided here was about another change."),
          " ",
          ...(asked.length > 1
            ? [button(t("Take All"), "answer-all", () => answer(asked, true)), " ", button(t("Leave All Out"), "refuse-all", () => answer(asked, false))]
            : []),
        ),
        paged("div", asked, (a) =>
          h(
            "div",
            { className: "imp-asked" },
            link(a.change),
            " ",
            button(t("Take"), "answer", () => answer([a], true)),
            " ",
            button(t("Leave Out"), "refuse", () => answer([a], false)),
          ),
        ),
      );
      notes.append(note);
    }
    if (file.kind !== "csv" && !options.update && plan.matchedById) {
      const text = t("Already here with the same id: {n}. They stay as they are unless “{option}” is ticked.", {
        n: count(plan.matchedById),
        option: t("Update existing objects and folders"),
      });
      notes.append(h("div", { className: "imp-hint muted" }, text));
    }
  }

  function answer(asked: { id: string }[], take: boolean) {
    for (const a of asked) decisions.answer(a.id, take);
    changedDecisions();
    drawNotes();
    (notes.querySelector<HTMLElement>("button") ?? applyBtn).focus();
  }

  const shortName = (c: ObjectChange) => (c.after ?? c.before)?.name || typeName((c.after ?? c.before)?.kind ?? "") || OBJECT[c.object];

  function showChange(c: ObjectChange) {
    showTab("changes");
    list.select(keyOf(c), true);
  }

  // ── the tabs ──

  function tabs(): { tab: Tab; text: string; n: number }[] {
    if (!plan) return [];
    return [
      { tab: "changes" as const, text: t("Changes"), n: plan.comparison.changes.length },
      { tab: "conflicts" as const, text: `⚠ ${t("Conflicts")}`, n: plan.conflicts.length },
      { tab: "suggestions" as const, text: `? ${t("Similar Names")}`, n: plan.suggestions.length },
      { tab: "matches" as const, text: t("Matched"), n: plan.matches.length },
    ].filter((x) => x.tab === "changes" || x.n || (x.tab === "matches" && options.apart.length) || (x.tab === "suggestions" && options.similarNames));
  }

  function drawTabs() {
    tabBar.replaceChildren(
      ...tabs().map((x) => {
        const b = button(`${x.text} `, `tab-${x.tab}`, () => showTab(x.tab));
        b.append(h("span", { className: "n" }, count(x.n)));
        b.id = `imp-tab-${x.tab}`;
        b.setAttribute("role", "tab");
        b.setAttribute("aria-controls", `imp-${x.tab}`);
        return b;
      }),
    );
    // One tab needs no bar.
    tabBar.hidden = tabBar.childElementCount < 2;
    markTab();
  }

  function markTab() {
    for (const b of tabBar.querySelectorAll<HTMLButtonElement>("button")) {
      const on = b.id === `imp-tab-${tab}`;
      b.classList.toggle("active", on);
      b.setAttribute("aria-selected", String(on));
      b.tabIndex = on ? 0 : -1;
    }
    for (const [name, el] of Object.entries(panels)) el.hidden = name !== tab;
  }

  function showTab(next: Tab) {
    tab = next;
    markTab();
    list.fill();
  }

  tabBar.addEventListener("keydown", (ev) => {
    const all = [...tabBar.querySelectorAll<HTMLButtonElement>("button")];
    const step = { ArrowRight: 1, ArrowLeft: -1 }[ev.key];
    if (!step) return;
    ev.preventDefault();
    const next = all[(all.indexOf(document.activeElement as HTMLButtonElement) + step + all.length) % all.length];
    next?.click();
    next?.focus();
  });

  /** Which kinds of change are taken: one box for each, with what a box stands for in words. */
  function drawKinds() {
    const { activeElement } = document;
    const focused = kinds.contains(activeElement) ? (activeElement as HTMLElement).dataset.kind : undefined;
    const at = (kind: string) => {
      const [object, change] = kind.split("|");
      return (kind === "drawing" ? 99 : Object.keys(OBJECTS).indexOf(object)) * 10 + CHANGES.indexOf(change as ObjectChangeKind);
    };
    const states = plan ? decisions.kinds().sort((a, b) => at(a.kind) - at(b.kind)) : [];
    const groups = new Map<string, HTMLElement>();
    for (const { kind, count: n, state } of states) {
      const [object, change] = kind.split("|") as [ComparedKind | "drawing", ObjectChangeKind | undefined];
      let group = groups.get(object);
      if (!group) {
        group = h("span", { className: "cmp-kind" }, change ? h("span", {}, OBJECTS[object as ComparedKind]) : "");
        group.dataset.object = object;
        groups.set(object, group);
      }
      const box = h("input", { type: "checkbox" });
      setBox(box, state);
      box.dataset.kind = kind;
      box.addEventListener("change", () => {
        decisions.setKind(kind, state !== "on");
        changedDecisions();
      });
      const words = change
        ? [h("span", { className: `cmp-count ${change}` }, SIGNS[change]), ` ${count(n)} ${CHANGE[change]}`]
        : [`${t("Drawings of views")} ${count(n)}`];
      const tip = change ? "" : t("Figures and connections on views that are already here");
      group.append(h("label", { title: tip }, box, " ", ...words));
    }
    kinds.hidden = !states.length;
    kinds.replaceChildren(h("span", { className: "imp-lead" }, t("Take:")), ...groups.values());
    if (focused) kinds.querySelector<HTMLElement>(`[data-kind="${focused}"]`)?.focus();
    nothing.hidden = !plan || states.length > 0;
    nothing.textContent = plan?.conflicts.length
      ? t("Nothing in the file can be imported as it is; see the conflicts.")
      : t("Nothing to import: all that is in the file is here already.");
  }

  function drawConflicts() {
    const found = new Map<string, ImportConflict[]>();
    for (const c of plan?.conflicts ?? []) {
      const list = found.get(c.kind);
      if (list) list.push(c);
      else found.set(c.kind, [c]);
    }
    panels.conflicts.replaceChildren(
      ...CONFLICT_ORDER.flatMap((kind) => {
        const of = found.get(kind);
        if (!of) return [];
        const section = h("section", {}, h("h4", {}, `${CONFLICTS[kind]} (${count(of.length)})`), paged("ul", of, conflictItem));
        section.dataset.conflict = kind;
        return [section];
      }),
    );
  }

  function conflictItem(c: ImportConflict): HTMLElement {
    const { problem, outcome } = conflictText(c, nameOf);
    return h("li", {}, problem, " ", h("strong", {}, outcome));
  }

  /** The name of an object in the file or here, whichever the id is of. */
  function nameOf(id: string): string | null {
    return inFile.get(id) ?? host.inspect(id)?.name ?? null;
  }

  function drawSuggestions() {
    const all = plan?.suggestions ?? [];
    const item = (s: MatchSuggestion) => {
      const same = s.similar.map((x) =>
        button(t("Same as “{name}” ({n} % alike)", { name: x.name, n: x.percent }), "confirm", () => {
          void planAgain({ confirmed: [...options.confirmed, { imported: s.imported, existing: x.id }] }).then(focusPanel);
        }),
      );
      const isNew = button(t("It Is New"), "apart", () => void keepApart(s.imported, s.name));
      return h("li", {}, h("strong", {}, s.name), ` (${typeName(s.objectType)}) `, h("span", { className: "q-actions" }, ...same, isNew));
    };
    panels.suggestions.replaceChildren(
      h(
        "p",
        { className: "muted" },
        all.length
          ? t("These elements in the file are called nearly as one that is here. Without an answer they come in as new ones.")
          : t("No similar names are left to decide."),
      ),
      paged("ul", all, item),
    );
  }

  async function keepApart(imported: string, name: string) {
    apartNames.set(imported, name);
    const confirmed = options.confirmed.filter((p) => p.imported !== imported);
    await planAgain({ confirmed, apart: [...options.apart, imported] });
    focusPanel();
  }

  /** The button that was pressed is gone: go on at the next one. */
  function focusPanel() {
    if (open) (panels[tab].querySelector<HTMLElement>("li button") ?? tabBar.querySelector<HTMLElement>(".active") ?? applyBtn).focus();
  }

  function notTheSame(m: ImportMatch): HTMLElement {
    return button(
      t("Not the Same"),
      "not-same",
      () => void keepApart(m.imported, m.name ?? ""),
      t("Import it as a new object; the one that is here stays as it is"),
    );
  }

  function drawMatches() {
    if (!plan) return;
    const named = (name: string | null | undefined) => name || t("(unnamed)");
    const item = (m: ImportMatch) => {
      const here = host.inspect(m.existing);
      // Most relationships have no name: what they connect tells them apart.
      const what = here?.source
        ? [h("strong", {}, `${typeName(here.kind)}${m.name ? ` “${m.name}”` : ""}: ${named(here.source.name)} → ${named(here.target?.name)}`)]
        : [
            h("strong", {}, named(m.name)),
            ` (${m.object === "element" && here ? typeName(here.kind) : OBJECT[m.object]}) = `,
            h("strong", {}, named(here?.name)),
          ];
      return h("li", {}, ...what, h("span", { className: "muted" }, ` · ${reasonText(m, options.keyProperty)} `), notTheSame(m));
    };
    const apart = options.apart.filter((id) => !options.confirmed.some((p) => p.imported === id));
    panels.matches.replaceChildren(
      h("p", { className: "muted" }, t("In the file = in this model. With the same id: {n}, not listed.", { n: count(plan.matchedById) })),
      paged("ul", plan.matches, item),
      ...(apart.length
        ? [
            h("h4", {}, t("New, as you said")),
            paged("ul", apart, (id) =>
              h(
                "li",
                {},
                h("strong", {}, named(apartNames.get(id) ?? "")),
                " ",
                button(t("Ask Again"), "ask-again", () => void planAgain({ apart: options.apart.filter((x) => x !== id) }).then(focusPanel)),
              ),
            ),
          ]
        : []),
    );
  }

  function drawLeftOut() {
    const all = checked.leftOut;
    leftOut.hidden = !all.length;
    leftOut.replaceChildren(h("summary", {}, t("Also stays out because of your decisions ({n})", { n: count(all.length) })), paged("ul", all, conflictItem));
  }

  function drawFoot() {
    const { taken, total } = plan ? decisions.counts() : { taken: 0, total: 0 };
    const asked = decisions.asked.length;
    sum.textContent =
      !plan || !total
        ? ""
        : asked
          ? t("Decide again first: {n}", { n: count(asked) })
          : t("{n} of {total} changes are taken", { n: count(taken), total: count(total) });
    applyBtn.disabled = running || !taken || asked > 0;
    archiBtn.disabled = running || !plan;
    cancelBtn.disabled = running;
    for (const el of [optionBar, ...[panels.suggestions, panels.matches].flatMap((p) => [...p.querySelectorAll("button")])]) el.disabled = running;
  }

  // ── the decisions in the list ──

  function changedDecisions() {
    revision++;
    status.textContent = "";
    const asking = notes.querySelector(".asked") !== null;
    if (asking || decisions.asked.length) drawNotes();
    list.updateChoices();
    drawKinds();
    drawFoot();
    check();
  }

  /** How many of the changes shown before each one are taken, and how many are not. */
  let sums: { shown: ObjectChange[]; revision: number; on: Uint32Array; off: Uint32Array } | null = null;

  function rowState(row: Row): Taken {
    if (row.type === "object") return decisions.state(row.change);
    const { shown } = list;
    if (sums?.shown !== shown || sums.revision !== revision) {
      sums = { shown, revision, on: new Uint32Array(shown.length + 1), off: new Uint32Array(shown.length + 1) };
      for (let i = 0; i < shown.length; i++) {
        const state = decisions.state(shown[i]);
        sums.on[i + 1] = sums.on[i] + Number(state === "on");
        sums.off[i + 1] = sums.off[i] + Number(state === "off");
      }
    }
    const n = row.to - row.from;
    if (sums.on[row.to] - sums.on[row.from] === n) return "on";
    return sums.off[row.to] - sums.off[row.from] === n ? "off" : "some";
  }

  function toggleRow(row: Row) {
    const changes = row.type === "object" ? [row.change] : list.shown.slice(row.from, row.to);
    decisions.set(changes, rowState(row) !== "on");
    changedDecisions();
  }

  function toggleField(c: ObjectChange, f: ObjectChange["fields"][number]) {
    decisions.setField(c, f, decisions.field(c, f) !== "on");
    changedDecisions();
  }

  function hint(row: Row): string {
    if (row.type === "folder") return t("Take what is shown in this folder");
    if (row.type === "view") return t("Take this view with its figures and connections");
    const { object } = row.change;
    return object === "figure" || object === "connection" ? t("Figures and connections of a view are taken or left out together") : t("Take this change");
  }

  function badge(c: ObjectChange): string | null {
    if (differentIds.has(c.id)) return t("different now");
    const m = matchOf.get(c.id);
    return m && c.object !== "folder" ? reasonText(m, options.keyProperty) : null;
  }

  /** A checkbox among the fields of the selected row, for a part of what the row stands for. */
  function partBox(text: string, name: string, changes: ObjectChange[]): HTMLElement {
    const state = decisions.stateOf(changes);
    const label = checkbox(text, name, false, () => {
      decisions.set(changes, state !== "on");
      changedDecisions();
      list.body.querySelector<HTMLElement>(`[data-field="${name}"]`)?.focus();
    });
    setBox(label.querySelector("input")!, state);
    return h("p", { className: "imp-part" }, label);
  }

  function extras(row: Row) {
    const actions: HTMLElement[] = [];
    const lines: HTMLElement[] = [];
    const c = row.change;
    const m = c && matchOf.get(c.id);
    if (m) {
      lines.push(
        h(
          "p",
          { className: "imp-why" },
          t("In the file: “{name}” · {reason}", { name: m.name ?? "", reason: reasonText(m, options.keyProperty) }),
          " ",
          notTheSame(m),
        ),
      );
    }
    const drawn = c?.object === "figure" || c?.object === "connection" ? (c.after ?? c.before)!.view : row.type === "view" ? row.view.id : null;
    const drawing = drawn ? decisions.drawingOf(drawn) : [];
    if (drawing.length) lines.push(partBox(t("Take the drawing of the view: {n} figures and connections", { n: count(drawing.length) }), "drawing", drawing));
    if (row.type === "folder" && c && row.count) lines.push(partBox(t("Take the change of the folder itself"), "folder-itself", [c]));
    return { actions, lines };
  }

  return { close };
}

/** Give a plan's memory back. */
function drop(review: ImportReview | null) {
  try {
    review?.free();
  } catch {
    // After a failure inside the core nothing can be given back.
  }
}
