// Releases tab (story 56): the releases of the open model, kept in this browser. New, open to look at,
// compare with now (the Compare tab, 59), export, restore as one undo step, status and notes, delete.
// What a release is and which parts never change: releases.ts.
//
// The list belongs to the model that is open: what was asked for one is not shown for the next. In a
// shared model the releases kept here can be looked at, but no new one is made: only this browser would
// have it, and the others would not know (56b).

import { button, count, h, painted } from "./change-texts";
import { dialog, field, para } from "./exchange";
import { lang, t } from "./i18n";
import { ArchiModel } from "./pkg/archimate";
import { showRelease } from "./release-viewer";
import {
  exportName,
  isTaken,
  MAX_NAME,
  MAX_NOTES,
  MAX_VERSION,
  nextVersion,
  ReleaseError,
  STATUSES,
  statusOf,
  titleOf,
  type NewRelease,
  type Release,
  type Releases,
  type ReleaseStatus,
} from "./releases";

export interface ReleasesHost {
  releases: Releases;
  model(): ArchiModel | null;
  fileName(): string;
  /** The open model follows one on a server. */
  shared(): boolean;
  /** Look at the open model without changing it; throws when the core failed. */
  read<T>(f: (model: ArchiModel) => T): T;
  change<T>(f: (model: ArchiModel) => T): T;
  explain(error: unknown): string;
  compare(title: string, bytes: Uint8Array): Promise<void>;
  download(name: string, content: BlobPart, type: string): void;
  showTab(): void;
}

export interface ReleasesPanel {
  /** Ask for a name and keep the model as it is now. */
  create(): Promise<void>;
  /** Another model was opened. */
  reset(): void;
  /** The tab was shown: other tabs of the browser may have changed the list. */
  shown(): void;
}

const STATUS: Record<ReleaseStatus, string> = { draft: t("Draft"), approved: t("Approved"), retired: t("Retired") };

const seed = () => crypto.getRandomValues(new BigUint64Array(1))[0];
const day = (ms: number) => new Date(ms).toLocaleDateString(lang, { dateStyle: "medium" });
const moment = (ms: number) => new Date(ms).toLocaleString(lang, { dateStyle: "medium", timeStyle: "short" });
const megabytes = (n: number) =>
  n < 100_000 ? `${count(Math.max(1, Math.round(n / 1000)))} kB` : `${(n / 1e6).toLocaleString(lang, { maximumFractionDigits: 1 })} MB`;
/** "Approved · 2 Nov 2026" */
const statusText = (r: Release) => `${STATUS[statusOf(r)]} · ${day(r.statuses[r.statuses.length - 1].at)}`;

export function initReleasesPanel(root: HTMLElement, host: ReleasesHost): ReleasesPanel {
  let releases: Release[] = [];
  let newer = 0;
  let selected: string | null = null;
  /** Counts the models opened, so that an answer for one is not shown for the next. */
  let opened = 0;
  let running = false;
  /** The error shown is about reading the list: it goes when that works again. */
  let unread = false;
  /** What was typed for a release that could not be kept: offered again. */
  let draft: NewRelease | null = null;

  // ── the page ──

  const newBtn = button(t("New Release…"), "new-release", () => void create(), t("Keep the model as it is now under a name and version"));
  const status = h("span", { className: "q-status" });
  status.setAttribute("role", "status");
  const error = h("div", { className: "q-error", hidden: true });
  error.setAttribute("role", "alert");
  const where = h("p", { className: "rel-where" });
  const list = h("div", { className: "cmp-list rel-releases", role: "group", ariaLabel: t("Releases") });
  const detail = h("div", { className: "cmp-detail", tabIndex: 0 });
  const body = h("div", { className: "cmp-body" }, list, detail);
  root.replaceChildren(h("div", { className: "cmp-head" }, newBtn, status), error, where, body);
  // The keys belong to the tab: Delete must not reach the figures selected on the view.
  root.addEventListener("keydown", (ev) => {
    if (!ev.ctrlKey && !ev.metaKey && !/^F\d/.test(ev.key)) ev.stopPropagation();
  });
  document.addEventListener("visibilitychange", () => {
    if (document.visibilityState === "visible") shown();
  });

  const current = () => releases.find((r) => r.id === selected) ?? null;

  function showError(text: string) {
    error.hidden = !text;
    error.textContent = text;
  }

  /** What went wrong with the storage, and what to do. */
  function explain(e: unknown): string {
    if (!(e instanceof ReleaseError)) return host.explain(e);
    switch (e.problem) {
      case "quota":
        return t("The browser's storage is full. Deleting releases or clearing the list under Recent ▾ frees space.");
      case "exists":
        return t("There is a release with this name and version already.");
      case "gone":
        return t("This release is not there any more: it was deleted in another tab, or the browser's data was cleared.");
      default:
        return t("The browser's storage for releases cannot be used: {error}", { error: e.message });
    }
  }

  // ── reading the list ──

  const modelId = () => (host.model()?.summary() as { id: string } | undefined)?.id ?? null;

  async function load() {
    const [of, id] = [opened, modelId()];
    if (id === null) {
      [releases, newer] = [[], 0];
      return draw();
    }
    try {
      const found = await host.releases.list(id);
      if (of !== opened) return;
      if (unread) showError("");
      unread = false;
      // Nothing new: the row with the focus stays in the page.
      if (JSON.stringify(found) === JSON.stringify({ releases, newer })) return;
      ({ releases, newer } = found);
      if (!current()) selected = releases[0]?.id ?? null;
    } catch (e) {
      if (of !== opened) return;
      [releases, newer] = [[], 0];
      showError(explain(e));
      unread = true;
    }
    draw();
  }

  function shown() {
    if (!root.hidden) void load();
  }

  // ── drawing ──

  function draw() {
    const shared = host.shared();
    newBtn.hidden = shared;
    newBtn.disabled = !host.model();
    where.replaceChildren(
      shared
        ? t(
            "This model is shared on a server. Releases that everyone on it can see do not exist yet. What is listed here are your own releases of this model, kept in this browser only; nobody else sees them.",
          )
        : t(
            "Releases are kept in this browser only. They are not in the .archimate file, and deleting the browser's data deletes them. Export a release to have it as a file, for a backup, another computer or other people.",
          ),
      ...(newer ? [h("span", { className: "rel-newer" }, ` ${t("{n} more were made with a newer version of Beam and are not listed.", { n: newer })}`)] : []),
    );
    body.hidden = !releases.length;
    list.replaceChildren(...releases.map(row));
    drawDetail();
  }

  function row(r: Release): HTMLElement {
    const b = h(
      "button",
      { type: "button", className: "rel-row" },
      h("span", { className: "rel-name" }, r.name),
      h("span", { className: "rel-version" }, r.version),
      h("span", { className: `rel-status ${statusOf(r)}` }, statusText(r)),
    );
    b.dataset.id = r.id;
    b.setAttribute("aria-pressed", String(r.id === selected));
    b.addEventListener("click", () => {
      selected = r.id;
      showError("");
      for (const x of list.children) x.setAttribute("aria-pressed", String(x === b));
      drawDetail();
    });
    return b;
  }

  function drawDetail() {
    const r = current();
    if (!r) return detail.replaceChildren();
    const act = (text: string, action: string, run: (r: Release) => Promise<void>, title: string) => button(text, action, () => void busy(() => run(r)), title);
    const actions = [
      act(t("Open to Look At"), "open", open, t("Its views and objects, without changing anything")),
      act(t("Compare with Now"), "compare", compare, t("What changed since this release, in the Compare tab")),
      act(t("Export…"), "export", exportFile, t("The release as an .archimate file, which Archi opens as well")),
      ...(host.shared() ? [] : [act(t("Restore"), "restore", restore, t("Take the model back to this release, as one step that Undo takes back"))]),
      act(t("Status and Notes…"), "edit", edit, t("All that can change about a release")),
      act(t("Delete…"), "delete", remove, t("Delete this release from the browser")),
    ];
    const facts: [string, string][] = [
      [t("Status"), r.statuses.map((s) => `${STATUS[s.status]} (${moment(s.at)})`).join(" → ")],
      [t("Created"), moment(r.created)],
      [
        t("Model"),
        `${r.modelName || t("(unnamed model)")} · ${r.fileName} · ${t("{elements} elements, {relationships} relationships, {views} views", {
          elements: count(r.elements),
          relationships: count(r.relationships),
          views: count(r.views),
        })} · ${megabytes(r.size)}`,
      ],
      ...(r.notes ? ([[t("Notes"), r.notes]] as [string, string][]) : []),
    ];
    detail.replaceChildren(
      h("div", { className: "cmp-title" }, h("strong", {}, r.name), h("span", {}, r.version)),
      h("div", { className: "q-actions" }, ...actions),
      h("dl", { className: "rel-facts" }, ...facts.flatMap(([what, text]) => [h("dt", {}, what), h("dd", {}, text)])),
    );
  }

  // ── what can be done with a release ──

  /** One thing at a time; what goes wrong is said in the tab. */
  async function busy(work: () => Promise<void>) {
    if (running) return;
    running = true;
    showError("");
    status.textContent = "";
    root.setAttribute("aria-busy", "true");
    try {
      await work();
    } catch (e) {
      const damaged = e instanceof WebAssembly.RuntimeError || e instanceof RangeError;
      showError(damaged ? t("The release is too large or damaged.") : explain(e));
      if (e instanceof ReleaseError && e.problem === "gone") await load();
    } finally {
      running = false;
      root.removeAttribute("aria-busy");
    }
  }

  /** Say that something long begins, and let the page paint it. */
  async function working(text: string) {
    status.textContent = text;
    await painted();
  }

  async function create() {
    if (!host.model()) return;
    host.showTab();
    if (host.shared()) return;
    await busy(async () => {
      const of = opened;
      await load();
      const answer = await askForRelease();
      if (!answer || of !== opened) return;
      draft = answer;
      await working(t("Keeping the release…"));
      const source = host.read((model) => {
        const s = model.summary() as { id: string; name: string; elements: number; relationships: number; views: number };
        return {
          model: s.id,
          modelName: s.name,
          fileName: host.fileName(),
          elements: s.elements,
          relationships: s.relationships,
          views: s.views,
          file: model.toBytes(),
        };
      });
      let made: Release;
      try {
        made = await host.releases.create(answer, source);
      } catch (e) {
        status.textContent = "";
        return notKept(e, answer, source.file);
      }
      draft = null;
      // Ask the browser not to evict what is kept here, as after a save.
      void navigator.storage?.persist?.().catch(() => undefined);
      if (of !== opened) return;
      selected = made.id;
      await load();
      status.textContent = t("Release “{name}” is kept in this browser.", { name: titleOf(made) });
    });
  }

  /** Nothing is lost: the model is untouched, what was typed is offered again, and the state can be saved as a file. */
  async function notKept(e: unknown, what: NewRelease, file: Uint8Array) {
    const save = await dialog(
      t("The release was not kept"),
      [para(explain(e), "error"), para(t("The model and the other releases are as they were. You can save this state as a file instead."))],
      [
        { label: t("Close"), value: "" },
        { label: t("Save as a File"), value: "save", primary: true },
      ],
      "release-failed",
    );
    if (save) host.download(exportName({ ...what, fileName: host.fileName() }), file, "application/octet-stream");
  }

  const statusChoice = (now: ReleaseStatus) => {
    const s = h("select", { name: "status" });
    s.append(...STATUSES.map((v) => new Option(STATUS[v], v, false, v === now)));
    return s;
  };
  const notesField = (text: string) => h("textarea", { name: "notes", rows: 4, maxLength: MAX_NOTES, value: text });

  async function askForRelease(): Promise<NewRelease | null> {
    const last = releases[0];
    const name = h("input", { name: "name", required: true, maxLength: MAX_NAME, value: draft?.name ?? last?.name ?? "" });
    const version = h("input", { name: "version", maxLength: MAX_VERSION, value: draft?.version ?? (last ? nextVersion(last.version) : "1.0") });
    const state = statusChoice(draft?.status ?? "draft");
    const notes = notesField(draft?.notes ?? "");
    const check = () => {
      const problem = !name.value.trim()
        ? t("A release needs a name.")
        : isTaken(releases, name.value, version.value)
          ? t("There is a release with this name and version already.")
          : "";
      name.setCustomValidity(problem);
    };
    for (const i of [name, version]) i.addEventListener("input", check);
    check();
    const answer = dialog(
      t("New Release"),
      [
        para(t("Keeps the model as it is now. Name, version and content of a release never change; status and notes can.")),
        field(t("Name"), name),
        field(t("Version"), version),
        field(t("Status"), state),
        field(t("Notes"), notes),
      ],
      [
        { label: t("Cancel"), value: "" },
        { label: t("Create"), value: "ok", primary: true },
      ],
      "release-dialog",
    );
    name.focus();
    name.select();
    if ((await answer) !== "ok") return null;
    return { name: name.value, version: version.value, status: state.value as ReleaseStatus, notes: notes.value };
  }

  async function edit(r: Release) {
    const [state, notes] = [statusChoice(statusOf(r)), notesField(r.notes)];
    const answer = await dialog(
      t("Status and Notes of “{name}”", { name: titleOf(r) }),
      [field(t("Status"), state), field(t("Notes"), notes), para(t("Every status stays listed with its date."))],
      [
        { label: t("Cancel"), value: "" },
        { label: t("Apply"), value: "ok", primary: true },
      ],
      "release-dialog",
    );
    if (answer !== "ok") return;
    await host.releases.change(r.id, { status: state.value as ReleaseStatus, notes: notes.value });
    await load();
  }

  async function open(r: Release) {
    await working(t("Opening…"));
    const model = ArchiModel.fromBytes(await host.releases.file(r.id), seed());
    status.textContent = "";
    try {
      await showRelease(model, titleOf(r), `${statusText(r)} · ${t("Read-only: the open model stays as it is.")}`);
    } finally {
      model.free();
    }
  }

  async function compare(r: Release) {
    const of = opened;
    const file = await host.releases.file(r.id);
    if (of === opened) await host.compare(titleOf(r), file);
  }

  async function exportFile(r: Release) {
    host.download(exportName(r), await host.releases.file(r.id), "application/octet-stream");
  }

  async function restore(r: Release) {
    const of = opened;
    const file = await host.releases.file(r.id);
    await working(t("Restoring…"));
    if (of !== opened || host.shared()) return;
    status.textContent = "";
    const changed = host.change((model) => model.restoreState(file, `Restore Release: ${titleOf(r)}`));
    status.textContent = changed
      ? t("The model is back at “{name}”. Undo takes this back.", { name: titleOf(r) })
      : t("The model is as in “{name}” already.", { name: titleOf(r) });
  }

  async function remove(r: Release) {
    const answer = await dialog(
      t("Delete the release “{name}”?", { name: titleOf(r) }),
      [para(t("It is deleted from this browser and cannot be brought back. The open model does not change. Export it first if you may still need it."))],
      [
        { label: t("Cancel"), value: "", primary: true },
        { label: t("Delete"), value: "delete" },
      ],
      "release-delete",
    );
    if (answer !== "delete") return;
    await host.releases.remove(r.id);
    await load();
    status.textContent = t("Release “{name}” was deleted.", { name: titleOf(r) });
  }

  draw();

  return {
    create,
    reset() {
      opened++;
      [releases, newer, selected, draft] = [[], 0, null, null];
      showError("");
      status.textContent = "";
      draw();
      shown();
    },
    shown,
  };
}
