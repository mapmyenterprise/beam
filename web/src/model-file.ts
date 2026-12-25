// Save into the opened file (story 63), where the browser has the File System Access API (Chrome, Edge).
// Elsewhere Save is a download. This is the file side: picking, comparing with what is on disk, writing. What
// the user is asked is in save-model.ts; which file the open model belongs to is kept with its working copy
// (autosave.ts).
//
// Nothing is written over what Beam has not read: the file on disk must have the contents Beam read from it or
// last wrote into it. `createWritable` writes a copy, which takes the file's place only when it is closed.

/** The file a model was opened from or saved into. IndexedDB can keep it, with its handle. */
export interface KeptFile {
  handle: FileSystemFileHandle;
  /** SHA-256 of its contents when Beam last read or wrote it. */
  hash: string;
  /** Its lines end with CRLF, as Archi on Windows writes them: kept, so that Git shows only what was changed. */
  crlf: boolean;
}

/** The parts of the API TypeScript does not know. */
interface PickerOptions {
  id: string;
  startIn?: FileSystemFileHandle;
  suggestedName?: string;
  types: { description: string; accept: Record<string, string[]> }[];
}
interface PickerWindow {
  showOpenFilePicker(options: PickerOptions): Promise<FileSystemFileHandle[]>;
  showSaveFilePicker(options: PickerOptions): Promise<FileSystemFileHandle>;
}
interface AskingHandle {
  requestPermission?(descriptor: { mode: "readwrite" }): Promise<PermissionState>;
}

const pickers = () => window as unknown as PickerWindow;
/** The browser opens the pickers where the last model was. */
const PICKER_ID = "beam-model";
const MODEL_TYPE = { "application/octet-stream": [".archimate"] };

/** This browser can write into files (only on https and localhost). */
export const canSaveInPlace = () => "showOpenFilePicker" in window && "showSaveFilePicker" in window;

/** What a picker gave: `null` when the user cancelled, `"unavailable"` when it may not be shown here (in a frame, by a policy). */
type Picked = FileSystemFileHandle | null | "unavailable";

async function picked(ask: () => Promise<FileSystemFileHandle | undefined>): Promise<Picked> {
  try {
    return (await ask()) ?? null;
  } catch (e) {
    if ((e as DOMException).name === "AbortError") return null;
    console.warn("Beam: no file picker", e);
    return "unavailable";
  }
}

export const pickToOpen = () =>
  picked(async () => {
    const types = [{ description: "ArchiMate", accept: { ...MODEL_TYPE, "application/xml": [".xml"] } }];
    return (await pickers().showOpenFilePicker({ id: PICKER_ID, types }))[0];
  });

/** `near`: the picker opens in the folder of this file. */
export const pickToSave = (suggestedName: string, near?: FileSystemFileHandle) =>
  picked(() =>
    pickers().showSaveFilePicker({
      id: PICKER_ID,
      suggestedName,
      types: [{ description: "ArchiMate", accept: MODEL_TYPE }],
      ...(near ? { startIn: near } : {}),
    }),
  );

async function hashOf(bytes: Uint8Array): Promise<string> {
  const digest = new Uint8Array(await crypto.subtle.digest("SHA-256", bytes));
  return Array.from(digest, (b) => b.toString(16).padStart(2, "0")).join("");
}

const [CR, LF, LESS_THAN] = [13, 10, 60];

const hasCrlf = (bytes: Uint8Array) => bytes[0] === LESS_THAN && bytes[bytes.indexOf(LF) - 1] === CR;

/** XML with CRLF at every line end (whoever reads XML gets LF again); an archive stays as it is. */
function withCrlf(bytes: Uint8Array): Uint8Array {
  if (bytes[0] !== LESS_THAN) return bytes;
  const out = new Uint8Array(bytes.length + bytes.reduce((n, b) => (b === LF ? n + 1 : n), 0));
  let length = 0;
  for (let i = 0; i < bytes.length; i++) {
    if (bytes[i] === LF && bytes[i - 1] !== CR) out[length++] = CR;
    out[length++] = bytes[i];
  }
  return out.subarray(0, length);
}

/** The file as it is on disk now. */
export async function readFile(handle: FileSystemFileHandle): Promise<{ bytes: Uint8Array; file: KeptFile }> {
  const bytes = new Uint8Array(await (await handle.getFile()).arrayBuffer());
  return { bytes, file: { handle, hash: await hashOf(bytes), crlf: hasCrlf(bytes) } };
}

/** The file is not as Beam last read or wrote it: what is in it now. */
export class FileChanged extends Error {
  readonly bytes: Uint8Array;
  readonly file: KeptFile;
  constructor(now: { bytes: Uint8Array; file: KeptFile }) {
    super("the file was changed on disk");
    this.bytes = now.bytes;
    this.file = now.file;
  }
}

/**
 * Write a model into `file`; resolves when it is on disk, to what is known about the file then. Throws
 * `FileChanged` or the browser's error, and the file is as it was.
 */
export async function writeFile(file: KeptFile, model: Uint8Array): Promise<KeptFile> {
  const { handle } = file;
  // First, because the browser asks only shortly after a click or key press. After a reload it asks again.
  const permission = await (handle as AskingHandle).requestPermission?.({ mode: "readwrite" });
  if (permission && permission !== "granted") throw new DOMException("no permission to write", "NotAllowedError");
  const bytes = file.crlf ? withCrlf(model) : model;
  const hash = await hashOf(bytes);
  const check = async () => {
    const now = await readFile(handle);
    // The new contents are there already: a crash came between writing and noting it.
    if (now.file.hash !== file.hash && now.file.hash !== hash) throw new FileChanged(now);
  };
  await check();
  const out = await handle.createWritable();
  try {
    await out.write(bytes);
    // Writing can take a moment: once more, right before the copy takes the file's place.
    await check();
    await out.close();
  } catch (e) {
    await out.abort().catch(() => undefined);
    throw e;
  }
  return { ...file, hash };
}
