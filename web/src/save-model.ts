// Save and Save As… (story 63): what the user is asked and told. The file side is in model-file.ts.
// The model counts as saved only when the file was written; whatever else happens, it stays unsaved.

import { dialog, para } from "./exchange";
import { t } from "./i18n";
import type { MergeVersion } from "./merge-review";
import { canSaveInPlace, FileChanged, pickToSave, readFile, writeFile, type KeptFile } from "./model-file";
import type { ArchiModel } from "./pkg/archimate";

export interface SaveHost {
  model(): ArchiModel | null;
  fileName(): string;
  /** The file the open model belongs to. */
  file(): KeptFile | null;
  /** Save is a download here: a shared model, or the core has failed. */
  onlyDownload(): boolean;
  download(name: string, bytes: Uint8Array): void;
  /** This version of the open model was saved, into `file` or (`null`) as a download. */
  saved(version: number, file: KeptFile | null): void;
  /** The model as last saved or opened, which the file on disk comes from too; `null`: not in the history any more. */
  savedState(): MergeVersion | null;
  /** Merge `theirs` into the open model with a review; `merged` is called when that was done. */
  merge(base: MergeVersion, theirs: MergeVersion, merged: () => Promise<void>): void;
}

export function initSave(host: SaveHost): (as?: boolean) => Promise<void> {
  /** One save at a time: Ctrl+S also comes while a question is open. */
  let busy = false;
  async function once(run: () => Promise<void>) {
    if (busy) return;
    busy = true;
    try {
      await run();
    } finally {
      busy = false;
    }
  }

  async function save(as: boolean): Promise<void> {
    const model = host.model();
    if (!model) return;
    // A model with images is saved as Archi's ZIP archive, otherwise as XML.
    const [bytes, version] = [model.toBytes(), model.version()];
    const asDownload = () => {
      host.download(host.fileName(), bytes);
      host.saved(version, null);
    };
    if (host.onlyDownload() || !canSaveInPlace()) return asDownload();
    const file = host.file();
    if (file && !as) return write(file, bytes, version);
    const handle = await pickToSave(host.fileName(), file?.handle);
    if (handle === "unavailable") return asDownload();
    if (!handle) return;
    let target: KeptFile;
    try {
      // The browser has asked whether to replace what is there.
      target = { ...(await readFile(handle)).file, crlf: file?.crlf ?? false };
    } catch (e) {
      return failed(handle.name, e);
    }
    await write(target, bytes, version);
  }

  async function write(file: KeptFile, bytes: Uint8Array, version: number): Promise<void> {
    const model = host.model();
    let written: KeptFile;
    try {
      written = await writeFile(file, bytes);
    } catch (e) {
      return e instanceof FileChanged ? changed(e, bytes, version) : failed(file.handle.name, e);
    }
    // Another model may have been opened while the browser asked or wrote.
    if (host.model() === model) host.saved(version, written);
  }

  async function changed({ file, bytes: theirs }: FileChanged, bytes: Uint8Array, version: number): Promise<void> {
    const name = file.handle.name;
    const base = host.savedState();
    const answer = await dialog(
      t("“{file}” was changed outside Beam", { file: name }),
      [
        para(t("Somebody else or another program changed the file since Beam last read or wrote it, for example a “git pull”. Nothing was saved yet.")),
        ...(base ? [para(t("Merge and Save brings both versions together. Where both changed the same, you decide."))] : []),
      ],
      [
        { label: t("Cancel"), value: "" },
        { label: t("Overwrite…"), value: "overwrite" },
        { label: t("Save As…"), value: "as", primary: !base },
        ...(base ? [{ label: t("Merge and Save…"), value: "merge", primary: true }] : []),
      ],
      "file-changed",
    );
    if (answer === "as") return save(true);
    if (answer === "overwrite" && confirm(t("Overwrite “{file}”? What was changed in it outside Beam is lost.", { file: name })))
      return write(file, bytes, version);
    if (answer !== "merge" || !base) return;
    host.merge(base, { label: t("{file} (on disk)", { file: name }), bytes: theirs }, () =>
      once(async () => {
        // What was in the file is in the model now. If it changed again meanwhile, that is asked again.
        const model = host.model();
        if (model) await write(file, model.toBytes(), model.version());
      }),
    );
  }

  async function failed(name: string, e: unknown): Promise<void> {
    console.warn("Beam: the file was not written", e);
    const error = e as { name?: string; message?: string };
    const why =
      error.name === "NotAllowedError"
        ? t(
            "Beam may not write into this file. Save again and allow it when the browser asks. If it does not ask any more, choose Save As… and pick the file there.",
          )
        : error.name === "NotFoundError"
          ? t("The file is not there any more: it was moved, renamed or deleted. Choose with Save As… where the model goes.")
          : error.name === "QuotaExceededError"
            ? t("The disk is full. Free some space and save again, or choose another place with Save As….")
            : t("The browser could not write it ({error}). Save again, or choose another place with Save As….", { error: error.message || String(e) });
    const answer = await dialog(
      t("“{file}” was not saved", { file: name }),
      [para(why), para(t("Your changes are still open in Beam, and not saved."))],
      [
        { label: t("Cancel"), value: "" },
        { label: t("Save As…"), value: "as", primary: true },
      ],
      "file-failed",
    );
    if (answer === "as") return save(true);
  }

  return (as = false) => once(() => save(as));
}
