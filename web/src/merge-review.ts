// Merge two versions of a model with a review (story 177): the user names the other version and the state
// both were made from; the dialog lists what both changed differently, the user says whose version counts,
// and Merge makes it one undo step. The core merges (crates/archimate-core/src/merge3.rs) in a worker
// (merge-worker.ts), the decisions are kept in merge-decisions.ts, the words are in merge-texts.ts. Looks and
// works like the import review (import-review.ts), with the list of the Compare tab (change-list.ts).
//
// Nothing changes before Merge. Everything from the files or the model gets into the page as text.

import { button, count, h, painted, readBytes, typeName } from "./change-texts";
import { ChangeList } from "./change-list";
import { dialog, field, para, showError } from "./exchange";
import type { FieldDifference } from "./generated/FieldDifference";
import type { MergeChoice } from "./generated/MergeChoice";
import type { MergeConflict } from "./generated/MergeConflict";
import type { MergeConflictKind } from "./generated/MergeConflictKind";
import type { MergePlan } from "./generated/MergePlan";
import type { MergeValue } from "./generated/MergeValue";
import { t } from "./i18n";
import { paged, problemOf, tally } from "./import-review";
import { MergeChoices } from "./merge-decisions";
import { KIND_ORDER, MERGE_KINDS, reasonOf, subjectText } from "./merge-texts";
import type { MergeAnswer, MergeRequest } from "./merge-worker";
import type { ArchiModel } from "./pkg/archimate";
import wasmUrl from "./pkg/archimate_bg.wasm?url";
import { titleOf, type Release, type Releases } from "./releases";

export interface MergeReviewHost {
  model(): ArchiModel | null;
  fileName(): string;
  shared(): boolean;
  /** Run `f` on the open model, which it does not change; throws without one. */
  read<T>(f: (model: ArchiModel) => T): T;
  /** Change the open model through the session. */
  change<T>(f: (model: ArchiModel) => T): T;
  explain(error: unknown): string;
  viewpointName(id: string): string;
  releases: Releases;
}

export interface MergeReviews {
  /** Ask for the versions, merge them and let the user decide. */
  open(): Promise<void>;
  /** Merge these two versions into the open model; `merged` runs when that was done. */
  openWith(base: MergeVersion, theirs: MergeVersion, merged: () => Promise<void>): void;
  /** The open model was changed, by whomever. */
  modelChanged(): void;
  /** Another model was opened: nothing of the review is left. */
  reset(): void;
}

export interface MergeVersion {
  label: string;
  bytes: Uint8Array;
}

/** Characters of a value drawn. */
const TEXT_PART = 5_000;
/** Conflicts of a kind drawn at once. */
const PART = 100;
/** Objects a note names. */
const NAMED = 5;
/** After a decision the merge waits for the next one. */
const MERGE_AFTER = 250;
/** So often the versions are merged again in one go because the open model changed meanwhile (others work on it). */
const ROUNDS = 3;

const TITLE = t("Merge Versions");

const modelIdOf = (m: ArchiModel) => (m.summary() as { id: string }).id;

export function initMergeReviews(host: MergeReviewHost): MergeReviews {
  let current: { close(): void; modelChanged(): void } | null = null;
  let asking = false;
  /** Counts the models opened, so that what was picked for one is not merged into the next. */
  let opened = 0;
  return {
    async open() {
      if (current || asking || !host.model()) return;
      const model = opened;
      asking = true;
      const picked = await askVersions(host).finally(() => (asking = false));
      if (picked && model === opened) current = openReview(host, picked.base, picked.theirs, () => (current = null));
    },
    openWith(base, theirs, merged) {
      if (current || asking) return void showError(TITLE, t("Another merge is open. Finish or close it first, then save again. Nothing has been saved yet."));
      if (host.model()) current = openReview(host, base, theirs, () => (current = null), merged);
    },
    modelChanged: () => current?.modelChanged(),
    reset() {
      opened++;
      current?.close();
    },
  };
}

/** Which two states the open model is merged with; `null`: not now, or a message was shown. */
async function askVersions(host: MergeReviewHost): Promise<{ base: MergeVersion; theirs: MergeVersion } | null> {
  const model = host.model()!;
  const releases = await host.releases.list(modelIdOf(model)).then(
    (found) => found.releases,
    () => [] as Release[],
  );
  const fileInput = (name: string) => {
    const input = h("input", { type: "file", accept: ".archimate", required: true });
    input.dataset.field = name;
    return input;
  };
  const other = fileInput("other");
  const baseFile = fileInput("base-file");
  const base = h("select", {}, new Option(t("a file"), "file"));
  base.dataset.field = "base";
  const [first, saved] = [model.firstVersion(), host.shared() ? undefined : model.savedVersion()];
  base.add(
    new Option(first === 0 && !host.shared() ? t("the model as it was opened") : t("the oldest state kept (version {n})", { n: first }), `version:${first}`),
  );
  if (saved !== undefined && saved !== first) base.add(new Option(t("the model as last saved (version {n})", { n: saved }), `version:${saved}`));
  for (const r of releases) base.add(new Option(t("release {name}", { name: titleOf(r) }), `release:${r.id}`));
  base.addEventListener("change", () => {
    const on = base.value === "file";
    baseFile.disabled = baseFile.hidden = !on;
  });

  const answer = await dialog(
    TITLE,
    [
      para(
        t(
          "Two people worked on copies of one model? Beam brings both versions together. What only one of them changed is taken; where both changed the same, you decide.",
        ),
      ),
      field(t("The open model"), h("strong", {}, host.fileName())),
      field(t("The other version"), other),
      field(t("Both were made from"), h("span", { className: "mrg-base" }, base, baseFile)),
      para(t("That is the state before the two began to work, for example the file both of them got. By it Beam sees who changed what."), "note"),
    ],
    [
      { label: t("Cancel"), value: "" },
      { label: t("Go On"), value: "ok", primary: true },
    ],
    "merge-versions",
  );
  if (answer !== "ok" || !host.model()) return null;
  const fromFile = async (input: HTMLInputElement): Promise<MergeVersion> => {
    const file = input.files![0];
    return { label: file.name, bytes: await readBytes(file) };
  };
  try {
    const theirs = await fromFile(other);
    // Copies often have the same name.
    if (theirs.label === host.fileName()) theirs.label = t("{file} (the other one)", { file: theirs.label });
    const [what, id] = [base.value.slice(0, base.value.indexOf(":")), base.value.slice(base.value.indexOf(":") + 1)];
    if (base.value === "file") return { theirs, base: await fromFile(baseFile) };
    const label = base.selectedOptions[0].text;
    if (what === "release") return { theirs, base: { label, bytes: await host.releases.file(id) } };
    await painted();
    const state = host.read((m) => m.modelAt(Number(id)));
    if (!state) throw new Error(t("The state after version {n} is not available any more: the history of this model does not reach back to it.", { n: id }));
    try {
      return { theirs, base: { label, bytes: state.toBytes() } };
    } finally {
      state.free();
    }
  } catch (e) {
    await showError(TITLE, host.explain(e));
    return null;
  }
}

/** The worker answered with an error; `file`: the one it cannot read. */
class MergeFailed extends Error {
  constructor(
    message: string,
    readonly file: "base" | "theirs" | null = null,
  ) {
    super(message);
  }
}

/** The page's side of the worker: one request after the other. */
class MergeWorker {
  readonly #worker = new Worker(new URL("./merge-worker.ts", import.meta.url), { type: "module" });
  #waiting: { resolve(text: string): void; reject(error: Error): void } | null = null;
  #last: Promise<unknown> = Promise.resolve();

  constructor() {
    this.#worker.onmessage = (event: MessageEvent<MergeAnswer>) => {
      const waiting = this.#waiting;
      this.#waiting = null;
      if ("text" in event.data) waiting?.resolve(event.data.text);
      else waiting?.reject(new MergeFailed(event.data.error, event.data.file));
    };
    // Also when its file cannot be loaded; then the event has no message.
    this.#worker.onerror = (event) => {
      event.preventDefault();
      this.#waiting?.reject(new MergeFailed(event.message || t("it did not start")));
      this.#waiting = null;
    };
  }

  ask(request: MergeRequest, give: Transferable[] = []): Promise<string> {
    const answer = this.#last.then(
      () =>
        new Promise<string>((resolve, reject) => {
          this.#waiting = { resolve, reject };
          this.#worker.postMessage(request, give);
        }),
    );
    this.#last = answer.catch(() => undefined);
    return answer;
  }

  end() {
    this.#worker.terminate();
  }
}

type Tab = "conflicts" | "changes";

function openReview(host: MergeReviewHost, base: MergeVersion, theirs: MergeVersion, closed: () => void, whenMerged?: () => Promise<void>) {
  const worker = new MergeWorker();
  const modelId = modelIdOf(host.model()!);
  const choices = new MergeChoices();
  let plan: MergePlan | null = null;
  /** Counts the decisions; `merged`: the one the plan is for. */
  let revision = 0;
  let merged = -1;
  /** The open model is another one than the worker has. */
  let moved = true;
  let timer = 0;
  let running: Promise<boolean> | null = null;
  let applying = false;
  let open = true;
  let tab: Tab = "conflicts";
  /** The model was changed meanwhile: the conflicts that are different since. */
  let different: Set<string> | null = null;
  /** A decision for each drawn conflict: the inputs of its question. */
  let questions = new Map<string, () => void>();

  // ── the page ──

  const title = h("h3", { id: "mrg-title" }, t("Merge “{file}” into “{model}”", { file: theirs.label, model: host.fileName() }));
  const status = h("span", { className: "q-status" });
  status.setAttribute("role", "status");
  const error = h("div", { className: "q-error", hidden: true });
  error.setAttribute("role", "alert");
  const versions = h(
    "p",
    { className: "mrg-versions" },
    h("strong", {}, t("Here:")),
    ` ${host.fileName()} ${t("(open model)")} · `,
    h("strong", {}, t("There:")),
    ` ${theirs.label} · `,
    h("strong", {}, t("Before:")),
    ` ${base.label}`,
  );
  const notes = h("div", { className: "q-notes" });
  const tabBar = h("div", { className: "imp-tabs" });
  tabBar.setAttribute("role", "tablist");
  const list = new ChangeList({
    prefix: "mrg",
    before: t("Here"),
    after: t("After the Merge"),
    viewpointName: (id) => host.viewpointName(id),
  });
  const nothing = h("p", { className: "imp-nothing", hidden: true });
  const panels: Record<Tab, HTMLElement> = {
    conflicts: h("div", { className: "imp-panel imp-text" }),
    changes: h("div", { className: "imp-panel" }, list.bar, list.body, nothing),
  };
  for (const [name, el] of Object.entries(panels)) {
    el.id = `mrg-${name}`;
    el.setAttribute("role", "tabpanel");
    el.setAttribute("aria-labelledby", `mrg-tab-${name}`);
  }
  const sum = h("span", { className: "imp-sum" });
  const cancelBtn = button(t("Cancel"), "cancel", () => mayClose() && close());
  const applyBtn = button(t("Merge"), "apply", () => void apply());
  applyBtn.className = "primary";
  const dlg = h(
    "dialog",
    { className: "app-dialog import-review merge-review" },
    h("div", { className: "imp-head" }, title, status),
    error,
    h("div", { className: "imp-main" }, versions, notes, tabBar, ...Object.values(panels)),
    h("div", { className: "imp-foot" }, sum, h("span", { className: "q-actions" }, cancelBtn, applyBtn)),
  );
  dlg.setAttribute("aria-labelledby", title.id);
  dlg.addEventListener("cancel", (ev) => {
    ev.preventDefault();
    if (mayClose()) close();
  });
  // The browser can close a dialog without asking (Esc pressed twice).
  dlg.addEventListener("close", () => close());
  tabBar.addEventListener("keydown", (ev) => {
    if (ev.key !== "ArrowRight" && ev.key !== "ArrowLeft") return;
    ev.preventDefault();
    showTab(tab === "conflicts" ? "changes" : "conflicts");
    tabBar.querySelector<HTMLElement>(".active")?.focus();
  });

  document.body.append(dlg);
  draw();
  dlg.showModal();
  void start();

  // ── merging ──

  async function start() {
    say(t("Merging…"));
    try {
      const response = await fetch(wasmUrl);
      if (!response.ok) throw new Error(`${response.status} ${response.statusText}`);
      const wasm = await response.arrayBuffer();
      await worker.ask({ type: "open", wasm, base: base.bytes, theirs: theirs.bytes }, [wasm]);
    } catch (e) {
      return failed(e);
    }
    if (!(await merge()) || !open) return;
    if (!plan!.conflicts.length) showTab("changes");
    (plan!.conflicts.length ? panels.conflicts.querySelector<HTMLElement>("button, input") : applyBtn)?.focus();
  }

  /**
   * Merge with the decisions as they are now; `false`: it failed, or the dialog was closed. If the open model
   * changes all the time, it is merged as it was a moment ago, and `moved` stays set.
   */
  function merge(): Promise<boolean> {
    clearTimeout(timer);
    running ??= mergeOnce().finally(() => (running = null));
    return running;
  }

  async function mergeOnce(): Promise<boolean> {
    let round = 0;
    while (open && (merged !== revision || moved)) {
      if (moved && round++ === ROUNDS) break;
      const [at, before, changed] = [revision, plan, moved];
      say(t("Merging…"));
      await painted();
      if (!open) return false;
      try {
        // Asked for in one go with taking the model, so that every later change is noticed.
        moved = false;
        const ours = changed ? host.read((m) => m.toBytes()) : null;
        const text = await worker.ask({ type: "plan", ours, decisions: choices.toJson() }, ours ? [ours.buffer] : []);
        if (!open) return false;
        plan = JSON.parse(text) as MergePlan;
      } catch (e) {
        failed(e);
        return false;
      }
      merged = at;
      if (changed && before) {
        const other = choices.movedOn(before.conflicts, plan.conflicts);
        different = new Set([...(different ?? []), ...other]);
        // Decisions were forgotten: once more without them.
        if (other.length) merged = -1;
      }
    }
    if (!open) return false;
    say("");
    draw();
    // Decisions that were made or forgotten in the last round.
    if (merged !== revision && !applying) mergeSoon();
    return true;
  }

  function decide(change: () => void) {
    change();
    revision++;
    showProblem("");
    for (const update of questions.values()) update();
    drawFoot();
    mergeSoon();
  }

  function mergeSoon() {
    clearTimeout(timer);
    timer = window.setTimeout(() => void merge(), MERGE_AFTER);
  }

  function say(text: string) {
    status.textContent = text;
    status.classList.toggle("busy", !!text);
    if (text) dlg.setAttribute("aria-busy", "true");
    else dlg.removeAttribute("aria-busy");
  }

  function failed(e: unknown) {
    if (!open) return;
    close();
    const file = e instanceof MergeFailed ? e.file : null;
    const text = e instanceof Error ? e.message : String(e);
    const reason = /unreachable|memory|RangeError/.test(text) ? t("it is too large or damaged") : host.explain(e);
    void showError(
      TITLE,
      problemOf(e)?.error === "different-models"
        ? t("These are not versions of one model: a file belongs to another model. To bring its content in, use Import ▾, “{entry}”.", {
            entry: t("Model into this Model (merge)…"),
          })
        : file
          ? t("“{file}” cannot be read: {reason}", { file: (file === "base" ? base : theirs).label, reason })
          : t("The versions could not be merged: {reason}", { reason }),
    );
  }

  function showProblem(text: string) {
    error.hidden = !text;
    error.textContent = text;
  }

  // ── applying ──

  async function apply() {
    if (applying || applyBtn.disabled) return;
    applying = true;
    showProblem("");
    drawFoot();
    try {
      await applyNow();
    } finally {
      applying = false;
      if (open) {
        say("");
        drawFoot();
        if (merged !== revision) mergeSoon();
      }
    }
  }

  async function applyNow(round = 1): Promise<void> {
    different = null;
    if (!(await merge())) return;
    // What nobody could see before is not done at once.
    if (lookAgain()) return;
    if (moved) return tooBusy();
    const n = undecided().length;
    if (n && !confirm(t("Not decided: {n}. There Beam takes what it suggests. Merge?", { n: count(n) }))) return;
    say(t("Merging…"));
    let changes: string;
    try {
      changes = await worker.ask({ type: "changes" });
    } catch (e) {
      return failed(e);
    }
    if (!open) return;
    // Someone was faster: merge with the model as it is now, and go on if that asks nothing new.
    if (moved) {
      if (!(await merge())) return;
      if (lookAgain()) return;
      return round < ROUNDS ? applyNow(round + 1) : tooBusy();
    }
    const done = plan!;
    if (!done.comparison.changes.length) {
      close();
      return whenMerged?.();
    }
    let left: number;
    try {
      left = host.change((m) => m.applyChanges(changes, "Merge", modelId));
    } catch (e) {
      return showProblem(host.explain(e));
    }
    close();
    await whenMerged?.();
    void showDone(done, n, left);
  }

  function tooBusy() {
    showProblem(
      t(
        "The open model is being changed all the time, so the merge could not be finished. Nothing was merged, and your decisions are kept. Try again in a moment.",
      ),
    );
  }

  /** The model was changed since the user looked, and there is something else to decide. */
  function lookAgain(): boolean {
    if (!different?.size) return false;
    showTab("conflicts");
    notes.scrollIntoView({ block: "nearest" });
    return true;
  }

  function showDone(done: MergePlan, open: number, left: number) {
    const { changes } = done.comparison;
    return dialog(
      TITLE,
      [
        para(t("“{file}” was merged: {changes}.", { file: theirs.label, changes: tally(changes) })),
        ...(open ? [para(t("Not decided, so as Beam suggested: {n}.", { n: count(open) }))] : []),
        ...(left ? [para(t("Left out, because it was deleted meanwhile: {n}.", { n: count(left) }))] : []),
        para(t("Undo takes the whole merge back.")),
      ],
      [{ label: t("OK"), value: "ok", primary: true }],
      "status-dialog",
    );
  }

  // ── closing ──

  function mayClose(): boolean {
    return !choices.any || confirm(t("Close the merge? The model stays as it is, and what you decided here is forgotten."));
  }

  function close() {
    if (!open) return;
    open = false;
    clearTimeout(timer);
    worker.end();
    dlg.remove();
    closed();
  }

  // ── drawing ──

  /** Conflicts that somebody has to decide and nobody has. */
  function undecided(): MergeConflict[] {
    return (plan?.conflicts ?? []).filter((c) => !c.information && !choices.of(c));
  }

  function draw() {
    drawTabs();
    drawNotes();
    drawConflicts();
    list.show(plan?.comparison ?? null);
    nothing.hidden = !plan || plan.comparison.changes.length > 0;
    nothing.textContent = t("Nothing comes in: all that “{file}” changed is here already, or stays out as you decided.", { file: theirs.label });
    drawFoot();
  }

  function drawTabs() {
    const tabs: [Tab, string, number][] = [
      ["conflicts", t("To Decide"), plan?.conflicts.length ?? 0],
      ["changes", t("What Comes In"), plan?.comparison.changes.length ?? 0],
    ];
    const focused = tabBar.contains(document.activeElement);
    tabBar.replaceChildren(
      ...tabs.map(([name, text, n]) => {
        const b = button(`${text} `, `tab-${name}`, () => showTab(name));
        b.append(h("span", { className: "n" }, count(n)));
        b.id = `mrg-tab-${name}`;
        b.setAttribute("role", "tab");
        b.setAttribute("aria-controls", `mrg-${name}`);
        return b;
      }),
    );
    tabBar.hidden = !plan;
    markTab();
    if (focused) tabBar.querySelector<HTMLElement>(".active")?.focus();
  }

  function markTab() {
    for (const b of tabBar.querySelectorAll<HTMLButtonElement>("button")) {
      const on = b.id === `mrg-tab-${tab}`;
      b.classList.toggle("active", on);
      b.setAttribute("aria-selected", String(on));
      b.tabIndex = on ? 0 : -1;
    }
    for (const [name, el] of Object.entries(panels)) el.hidden = !plan || name !== tab;
  }

  function showTab(next: Tab) {
    tab = next;
    markTab();
    list.fill();
  }

  function drawNotes() {
    notes.replaceChildren();
    if (!different) return;
    const other = (plan?.conflicts ?? []).filter((c) => different!.has(c.id));
    const names = [...new Set(other.map((c) => subjectText(c).name))];
    const text = t("The open model was changed meanwhile, so the versions were merged again. Your other decisions are kept.");
    const more = other.length ? ` ${t("Look at these again: {names}", { names: names.slice(0, NAMED).join(", ") + (names.length > NAMED ? ", …" : "") })}` : "";
    notes.append(h("div", { className: "q-note outdated" }, text + more));
  }

  function drawFoot() {
    const n = undecided().length;
    sum.textContent = !plan
      ? ""
      : n
        ? t("Still to decide: {n}", { n: count(n) })
        : plan.conflicts.some((c) => !c.information)
          ? t("Everything is decided")
          : "";
    // Nothing to take from the other version (it was only written anew): what waits for the merge can still go on.
    applyBtn.disabled = applying || !plan || (!whenMerged && merged === revision && !moved && !plan.comparison.changes.length);
    for (const el of panels.conflicts.querySelectorAll<HTMLButtonElement | HTMLInputElement>("button, input")) el.disabled = applying;
  }

  /** Buttons that decide many at once. */
  function both(name: string, decideAll: (choice: MergeChoice) => void): HTMLElement {
    return h(
      "span",
      { className: "q-actions" },
      button(t("As It Is Here"), `${name}-ours`, () => decide(() => decideAll("ours"))),
      button(t("As in “{file}”", { file: theirs.label }), `${name}-theirs`, () => decide(() => decideAll("theirs"))),
    );
  }

  function drawConflicts() {
    const panel = panels.conflicts;
    const all = plan?.conflicts ?? [];
    // The dialog is drawn again after each decision: the keyboard and the list stay where they are.
    const active = document.activeElement as HTMLElement | null;
    const question = panel.contains(active) ? active!.closest<HTMLElement>("[data-conflict]")?.dataset.conflict : undefined;
    const pressed = panel.contains(active) ? { action: active!.dataset.action, kind: active!.closest<HTMLElement>("[data-kind]")?.dataset.kind } : null;
    const value = (active as HTMLInputElement | null)?.value;
    const lengths = new Map([...panel.querySelectorAll<HTMLElement>("[data-kind]")].map((s) => [s.dataset.kind, s.querySelectorAll("[data-conflict]").length]));
    questions = new Map();
    const perObject = new Map<string, number>();
    for (const c of all) if (!c.information) perObject.set(c.objectId, (perObject.get(c.objectId) ?? 0) + 1);
    /** How many questions there are about its object, told with the first one. */
    const ofObject = (c: MergeConflict) => {
      const n = (!c.information && perObject.get(c.objectId)) || 0;
      if (n) perObject.delete(c.objectId);
      return n;
    };

    const byKind = new Map<MergeConflictKind, MergeConflict[]>();
    for (const c of all) {
      const of = byKind.get(c.kind);
      if (of) of.push(c);
      else byKind.set(c.kind, [c]);
    }
    const parts: HTMLElement[] = [];
    if (!all.length) parts.push(h("p", { className: "imp-nothing" }, t("Nothing to decide: the two versions changed different things.")));
    else if (all.some((c) => !c.information))
      parts.push(
        h(
          "p",
          { className: "mrg-lead" },
          t("Here the two versions contradict each other. Which one counts? Without an answer it is the one marked as suggested."),
        ),
      );
    if (all.filter((c) => !c.information).length > 1)
      parts.push(
        h(
          "p",
          { className: "mrg-all" },
          h("strong", {}, t("Everywhere:")),
          " ",
          both("all", (choice) => choices.all(choice)),
        ),
      );
    for (const kind of KIND_ORDER) {
      const of = byKind.get(kind);
      if (!of) continue;
      const bulk =
        of.length < 2 || kind === "leftOut" || kind === "nesting"
          ? []
          : kind === "duplicate"
            ? [button(t("Make All of Them One"), "kind-one", () => decide(() => choices.kind(kind, "ours", all)))]
            : [both("kind", (choice) => choices.kind(kind, choice, all))];
      const section = h(
        "section",
        {},
        h("h4", {}, `${MERGE_KINDS[kind]} (${count(of.length)}) `, ...bulk),
        paged("ul", of, (c) => conflictItem(c, ofObject(c)), Math.max(PART, lengths.get(kind) ?? 0)),
      );
      section.dataset.kind = kind;
      parts.push(section);
    }
    const top = dlg.querySelector(".imp-main")!.scrollTop;
    panel.replaceChildren(...parts);
    dlg.querySelector(".imp-main")!.scrollTop = top;
    if (!pressed) return;
    const within = question
      ? [...panel.querySelectorAll<HTMLElement>("[data-conflict]")].find((li) => li.dataset.conflict === question)
      : pressed.kind
        ? panel.querySelector<HTMLElement>(`[data-kind="${pressed.kind}"]`)
        : panel;
    const again = pressed.action
      ? within?.querySelector<HTMLElement>(`[data-action="${pressed.action}"]`)
      : within?.querySelector<HTMLElement>(`input[value="${value}"]`);
    (again ?? within?.querySelector<HTMLElement>("input, button") ?? tabBar.querySelector<HTMLElement>(".active"))?.focus();
  }

  /** One question: what it is about, what was there before, and whose version counts. */
  function conflictItem(c: MergeConflict, ofObject: number): HTMLElement {
    const { name, rest } = subjectText(c);
    const reason = reasonOf(c);
    const head = h("legend", {}, h("strong", {}, name), rest);
    const mark = h("span", { className: "cmp-badge" }, t("different now"));
    if (different?.has(c.id)) head.append(" ", mark);
    const item = h("li", {});
    item.dataset.conflict = c.id;
    const box = h("fieldset", { className: "mrg-question" }, head);
    item.append(box);
    if (reason) box.append(h("p", { className: "muted" }, reason));
    const inputs: HTMLInputElement[] = [];

    if (c.kind === "leftOut") {
      const seen = h("input", { type: "checkbox", value: "seen" });
      seen.addEventListener("change", () => decide(() => choices.one(c, "ours")));
      box.append(h("label", {}, seen, ` ${t("Seen")}`));
      questions.set(c.id, () => (seen.checked = !!choices.of(c)));
    } else {
      const options: [MergeChoice, string, HTMLElement | null][] =
        c.kind === "duplicate"
          ? [
              ["both", t("Both stay"), null],
              ["ours", t("They are one"), null],
            ]
          : [
              ...(c.kind === "nesting" ? ([["both", t("Leave it nested"), null]] as [MergeChoice, string, null][]) : []),
              ["ours", t("Here:"), valueOf(c, c.ours)],
              ["theirs", `${theirs.label}:`, valueOf(c, c.theirs)],
            ];
      if (!["duplicate", "nesting"].includes(c.kind) && c.base.text !== null)
        box.append(h("div", { className: "mrg-choice" }, h("span", { className: "muted" }, t("Before:")), valueOf(c, c.base)));
      const group = `mrg-${questions.size}`;
      for (const [choice, label, value] of options) {
        const input = h("input", { type: "radio", name: group, value: choice });
        input.addEventListener("change", () => decide(() => choices.one(c, choice)));
        inputs.push(input);
        const text = h("span", {}, input, ` ${label}`);
        if (choice === c.default && !c.information) text.append(" ", h("span", { className: "cmp-badge" }, t("suggested")));
        box.append(h("label", { className: "mrg-choice" }, text, ...(value ? [value] : [])));
      }
      questions.set(c.id, () => {
        // For what is only told, what happens without an answer is shown as chosen.
        const chosen = choices.of(c) ?? (c.information ? c.default : null);
        for (const input of inputs) input.checked = input.value === chosen || (c.kind === "duplicate" && input.value === "ours" && chosen === "theirs");
      });
    }
    if (ofObject > 1)
      box.append(
        h(
          "p",
          { className: "mrg-object" },
          t("All {n} questions about {name}:", { n: count(ofObject), name }),
          " ",
          both("object", (choice) => choices.object(c.objectId, choice, plan!.conflicts)),
        ),
      );
    questions.get(c.id)!();
    return item;
  }

  function valueOf(c: MergeConflict, v: MergeValue): HTMLElement {
    if (v.text === null) return h("span", { className: "mrg-value none" }, c.field ? t("(none)") : t("deleted"));
    const f: FieldDifference = {
      field: c.field ?? "other",
      key: c.key,
      aspect: "meaning",
      before: v.text,
      after: null,
      beforeId: v.id,
      afterId: null,
    };
    // A relationship with its ends begins with its type.
    const text = (c.field ? list.valueText(f, "before") : v.text.replace(/^(\w+Relationship):/, (_, kind: string) => `${typeName(kind)}:`)) || t("(empty)");
    const kept = v !== c.base && !c.field && (c.kind === "deleteUpdate" || c.kind === "deleteUse");
    return h("span", { className: "mrg-value" }, kept ? t("stays: {what}", { what: text }) : text.length > TEXT_PART ? `${text.slice(0, TEXT_PART)}…` : text);
  }

  return { close, modelChanged: () => void (moved = true) };
}
