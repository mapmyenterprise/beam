// Specializations (backlog 14): Archi's Specializations Manager (`ED/tools/ProfilesManagerDialog`)
// and the inspector's Specialization row (`ED/propertysections/SpecializationSection`). The dialog
// edits a copy; OK applies everything as one undo step ("Change Specializations"), Cancel nothing.
// Rules as in Archi: a name must not be blank or repeat for the same type (ignoring case), a
// specialization in use keeps its type, only elements (not Junctions) can have an image, deleting
// one takes it off the concepts that use it.

import type { NewImage } from "./generated/NewImage";
import type { Specialization } from "./generated/Specialization";
import type { SpecializationInfo } from "./generated/SpecializationInfo";
import { t } from "./i18n";
import { relationshipIcon } from "./legend";
import { elementIcon, fitIcons, label } from "./palette";

export interface SpecializationsHost {
  list(): SpecializationInfo[];
  /** Element types (Junction included) and relationship types. */
  conceptTypes(): string[];
  /** Archive paths of the model's images, and a URL to show one. */
  imagePaths(): string[];
  imageUrl(path: string): string | undefined;
  /** The new list; `false` if the core refused it. */
  apply(list: Specialization[], images: NewImage[]): boolean;
}

interface Row {
  id: string | null;
  name: string;
  concept_type: string;
  image_path: string | null;
  usage: number;
}

function el<K extends keyof HTMLElementTagNameMap>(tag: K, props: Partial<HTMLElementTagNameMap[K]> = {}, ...children: (Node | string)[]) {
  const e = document.createElement(tag);
  Object.assign(e, props);
  e.append(...children);
  return e;
}

const collator = new Intl.Collator();
const isElementType = (types: string[], kind: string) => !kind.endsWith("Relationship") && types.includes(kind);
/** `ProfilesManagerDialog.canHaveImage`: elements other than a Junction. */
const canHaveImage = (types: string[], kind: string) => isElementType(types, kind) && kind !== "Junction";

/** A file chosen from disk, as bytes. */
function pickImageFile(): Promise<File | null> {
  return new Promise((resolve) => {
    const input = el("input", { type: "file", accept: ".png,.jpg,.jpeg,.gif,.bmp,.svg,.ico,.tif,.tiff" });
    input.addEventListener("change", () => resolve(input.files?.[0] ?? null));
    input.addEventListener("cancel", () => resolve(null));
    input.click();
  });
}

/**
 * Archi's Specializations Manager. `defaultType` is the type a new specialization starts with
 * (the selected concept's, when opened from the inspector; else Business Actor, as in Archi).
 */
export function openSpecializationsManager(host: SpecializationsHost, modelName: string, defaultType = "BusinessActor"): Promise<boolean> {
  const types = [...host.conceptTypes()].sort((a, b) => label(a).toLowerCase().localeCompare(label(b).toLowerCase()));
  const rows: Row[] = host
    .list()
    .map((s) => ({ id: s.id, name: s.name, concept_type: s.concept_type, image_path: s.image_path, usage: s.usage }))
    .sort((a, b) => collator.compare(a.name, b.name));
  const images: NewImage[] = [];
  const localUrls = new Map<string, string>();
  const urlOf = (path: string) => localUrls.get(path) ?? host.imageUrl(path);
  /** Selected rows (Archi's table is SWT.MULTI); Ctrl+click toggles, Shift+click selects a range. */
  let selected = new Set<Row>(rows.slice(0, 1));
  let anchor: Row | null = rows[0] ?? null;

  /** Name + type unique (name ignoring case), not blank (`ProfilesManagerDialog.isValidName…`). */
  const valid = (row: Row, name: string, type: string) =>
    name.trim() !== "" && !rows.some((r) => r !== row && r.concept_type === type && r.name.toLowerCase() === name.toLowerCase());

  return new Promise((resolve) => {
    const dlg = el("dialog", { className: "app-dialog specializations" });
    const body = el("tbody");
    const preview = el("div", { className: "spec-preview" });
    const del = el("button", { type: "button" }, t("Delete"));
    const choose = el("button", { type: "button" }, t("Choose Image…"));
    const remove = el("button", { type: "button" }, t("Remove Image"));

    const render = () => {
      body.replaceChildren(
        ...rows.map((row) => {
          const name = el("input", { type: "text", value: row.name });
          name.dataset.field = "name";
          name.setAttribute("aria-label", t("Name"));
          name.addEventListener("change", () => {
            if (valid(row, name.value, row.concept_type)) row.name = name.value;
            else name.value = row.name; // Archi ignores an invalid name silently.
            tr.dataset.name = row.name;
          });
          const type = el("select");
          type.dataset.field = "type";
          type.setAttribute("aria-label", t("Restricted To"));
          for (const k of types) type.add(new Option(label(k), k, false, k === row.concept_type));
          // A specialization in use keeps its type (`ProfilesManagerDialog.canEdit`).
          type.disabled = row.usage > 0;
          type.addEventListener("change", () => {
            if (!valid(row, row.name, type.value)) {
              type.value = row.concept_type;
              return;
            }
            row.concept_type = type.value;
            if (!canHaveImage(types, row.concept_type)) row.image_path = null;
            render();
          });
          const tr = el(
            "tr",
            {},
            el(
              "td",
              { className: "spec-icon" },
              row.concept_type.endsWith("Relationship") ? relationshipIcon(row.concept_type) : elementIcon(row.concept_type),
            ),
            el("td", {}, name),
            el("td", {}, type),
            el("td", { className: "spec-usage" }, row.usage ? String(row.usage) : ""),
          );
          tr.dataset.name = row.name;
          tr.addEventListener("focusin", () => !selected.has(row) && select(row));
          // With Ctrl or Shift a click only selects rows: no focus and no text selection.
          tr.addEventListener("mousedown", (ev) => {
            if (ev.ctrlKey || ev.metaKey || ev.shiftKey) ev.preventDefault();
          });
          tr.addEventListener("click", (ev) => select(row, ev));
          return tr;
        }),
      );
      fitIcons(body);
      sync();
    };
    /** Show the selection: the marked rows, the buttons and the preview of the first one's image. */
    const sync = () => {
      [...body.rows].forEach((tr, i) => tr.classList.toggle("selected", selected.has(rows[i])));
      const chosen = rows.filter((r) => selected.has(r));
      const url = chosen[0]?.image_path ? urlOf(chosen[0].image_path) : undefined;
      preview.replaceChildren(...(url ? [el("img", { src: url, alt: "" })] : []));
      del.disabled = !chosen.length;
      choose.disabled = !chosen.length || !chosen.every((r) => canHaveImage(types, r.concept_type));
      remove.disabled = !chosen.some((r) => r.image_path);
    };
    const select = (row: Row, mods?: MouseEvent) => {
      if (mods?.shiftKey && anchor) {
        const [i, j] = [rows.indexOf(anchor), rows.indexOf(row)].sort((a, b) => a - b);
        selected = new Set(rows.slice(i, j + 1));
      } else {
        if (mods?.ctrlKey || mods?.metaKey) {
          if (!selected.delete(row)) selected.add(row);
        } else selected = new Set([row]);
        anchor = row;
      }
      sync();
    };

    const add = el("button", { type: "button" }, t("New"));
    add.addEventListener("click", () => {
      // "Specialization 1", "Specialization 2", …: the first free name for the type.
      let n = 1;
      const base = t("Specialization");
      const type = types.includes(defaultType) ? defaultType : "BusinessActor";
      while (!valid({} as Row, `${base} ${n}`, type)) n++;
      const row: Row = { id: null, name: `${base} ${n}`, concept_type: type, image_path: null, usage: 0 };
      rows.push(row);
      selected = new Set([row]);
      anchor = row;
      render();
      const input = body.querySelector<HTMLInputElement>("tr.selected input");
      input?.focus();
      input?.select();
    });
    del.addEventListener("click", () => {
      if (!selected.size || !confirm(t("Are you sure you want to delete these entries?"))) return;
      rows.splice(0, rows.length, ...rows.filter((r) => !selected.has(r)));
      selected = new Set();
      anchor = null;
      render();
    });
    choose.addEventListener("click", () => void chooseImage());
    remove.addEventListener("click", () => {
      for (const r of selected) r.image_path = null;
      sync();
    });

    /** Archi's "My Images": the model's images, or a file. */
    const chooseImage = async () => {
      const targets = [...selected];
      const list = el("div", { className: "spec-images" });
      const pick = await new Promise<string | null>((done) => {
        const box = el("dialog", { className: "app-dialog spec-image-dialog" });
        for (const path of [...host.imagePaths(), ...localUrls.keys()]) {
          const b = el("button", { type: "button", title: path }, el("img", { src: urlOf(path) ?? "", alt: path }));
          b.addEventListener("click", () => box.close(path));
          list.append(b);
        }
        const file = el("button", { type: "button" }, t("Open from File…"));
        file.addEventListener("click", () => box.close("\u0000file"));
        const cancel = el("button", { type: "button" }, t("Cancel"));
        cancel.addEventListener("click", () => box.close(""));
        box.append(el("h3", {}, t("Choose an Image")), list, el("div", { className: "buttons" }, file, cancel));
        box.addEventListener("close", () => {
          box.remove();
          done(box.returnValue || null);
        });
        document.body.append(box);
        box.showModal();
      });
      let path = pick;
      if (pick === "\u0000file") {
        const f = await pickImageFile();
        if (!f) return;
        const bytes = new Uint8Array(await f.arrayBuffer());
        const ext = (f.name.match(/\.[^.]+$/)?.[0] ?? ".png").toLowerCase();
        path = `images/${crypto.randomUUID().replace(/-/g, "")}${ext}`;
        images.push({ path, bytes: [...bytes] });
        localUrls.set(path, URL.createObjectURL(new Blob([bytes])));
      }
      if (path) for (const r of targets) r.image_path = path;
      sync();
    };

    const table = el(
      "table",
      { className: "spec-table" },
      el("thead", {}, el("tr", {}, el("th", {}), el("th", {}, t("Name")), el("th", {}, t("Restricted To")), el("th", {}, t("Instances")))),
      body,
    );
    const ok = el("button", { type: "button", className: "primary" }, t("OK"));
    const cancel = el("button", { type: "button" }, t("Cancel"));
    let applied = false;
    ok.addEventListener("click", () => {
      const list: Specialization[] = rows.map((r) => ({ id: r.id, name: r.name, concept_type: r.concept_type, image_path: r.image_path }));
      applied = host.apply(
        list,
        images.filter((i) => rows.some((r) => r.image_path === i.path)),
      );
      // Refused (the hint line says why): the edits stay.
      if (applied) dlg.close();
    });
    cancel.addEventListener("click", () => dlg.close());
    dlg.addEventListener("close", () => {
      dlg.remove();
      for (const u of localUrls.values()) URL.revokeObjectURL(u);
      resolve(applied);
    });
    dlg.append(
      el("h3", {}, t("Specializations Manager")),
      el("p", { className: "muted" }, t("Create and Edit Specializations in '{name}'.", { name: modelName })),
      el(
        "div",
        { className: "spec-body" },
        el("div", { className: "spec-scroll" }, table),
        el("div", { className: "spec-side" }, add, del, choose, remove, preview),
      ),
      el("div", { className: "buttons" }, ok, cancel),
    );
    document.body.append(dlg);
    render();
    dlg.showModal();
  });
}

/**
 * The inspector's Specialization row (Archi's Main tab): "(none)" and the specializations of the
 * concept's type, sorted by name; " … " opens the manager with that type for new ones.
 */
export function specializationRow(
  conceptType: string,
  current: string | null,
  list: SpecializationInfo[],
  set: (id: string | null) => void,
  manage: () => void,
): HTMLElement {
  const sel = el("select");
  sel.dataset.field = "specialization";
  sel.add(new Option(t("(none)"), "", false, !current));
  for (const s of list.filter((s) => s.concept_type === conceptType).sort((a, b) => collator.compare(a.name, b.name))) {
    sel.add(new Option(s.name, s.id, false, s.id === current));
  }
  sel.addEventListener("change", () => set(sel.value || null));
  const more = el("button", { type: "button", className: "icon-btn", title: t("Open Specializations Manager…") }, " … ");
  more.addEventListener("click", manage);
  return el("label", {}, t("Specialization"), el("span", { className: "spec-row" }, sel, more));
}
