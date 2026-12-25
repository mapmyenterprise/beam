// Archi's "Choose an Image" (`ED/propertysections/ImageManagerDialog`): the model's images, or a
// file. Used by the Specializations Manager and the inspector's image settings.

import type { NewImage } from "./generated/NewImage";
import { t } from "./i18n";
import { imageType } from "./image-type";

const FROM_FILE = "\u0000file";

function button(text: string, close: () => void) {
  const b = document.createElement("button");
  b.type = "button";
  b.textContent = text;
  b.addEventListener("click", close);
  return b;
}

/** A file chosen from disk, as bytes. */
function pickImageFile(): Promise<File | null> {
  return new Promise((resolve) => {
    const input = document.createElement("input");
    input.type = "file";
    input.accept = ".png,.jpg,.jpeg,.gif,.bmp,.svg,.ico,.tif,.tiff";
    input.addEventListener("change", () => resolve(input.files?.[0] ?? null));
    input.addEventListener("cancel", () => resolve(null));
    input.click();
  });
}

/** The chosen image: one of `paths`, or a new one with its bytes. `null` = cancelled. */
export async function chooseImage(paths: string[], urlOf: (path: string) => string | undefined): Promise<{ path: string; image: NewImage | null } | null> {
  const pick = await new Promise<string>((done) => {
    const box = document.createElement("dialog");
    box.className = "app-dialog spec-image-dialog";
    const title = document.createElement("h3");
    title.textContent = t("Choose an Image");
    const list = document.createElement("div");
    list.className = "spec-images";
    for (const path of paths) {
      const b = button("", () => box.close(path));
      b.title = path;
      const img = document.createElement("img");
      img.src = urlOf(path) ?? "";
      img.alt = path;
      b.append(img);
      list.append(b);
    }
    const buttons = document.createElement("div");
    buttons.className = "buttons";
    buttons.append(
      button(t("Open from File…"), () => box.close(FROM_FILE)),
      button(t("Cancel"), () => box.close("")),
    );
    box.append(title, list, buttons);
    box.addEventListener("close", () => {
      box.remove();
      done(box.returnValue);
    });
    document.body.append(box);
    box.showModal();
  });
  if (pick !== FROM_FILE) return pick ? { path: pick, image: null } : null;
  const file = await pickImageFile();
  if (!file) return null;
  const ext = (file.name.match(/\.[^.]+$/)?.[0] ?? ".png").toLowerCase();
  const path = `images/${crypto.randomUUID().replace(/-/g, "")}${ext}`;
  const bytes = new Uint8Array(await file.arrayBuffer());
  if (!imageType(bytes)) {
    alert(t("{name} is not an image.", { name: file.name }));
    return null;
  }
  return { path, image: { path, bytes: [...bytes] } };
}
