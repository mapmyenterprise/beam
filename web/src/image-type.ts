// What an image of a model is (story 75). A file can hold anything under `images/`: the bytes decide,
// never the name. What is no image is not shown.

const RASTER: [type: string, at: number, magic: string][] = [
  ["image/png", 0, "\x89PNG\r\n\x1a\n"],
  ["image/jpeg", 0, "\xff\xd8\xff"],
  ["image/gif", 0, "GIF8"],
  ["image/bmp", 0, "BM"],
  ["image/x-icon", 0, "\0\0\x01\0"],
  ["image/webp", 8, "WEBP"],
  ["image/tiff", 0, "II*\0"],
  ["image/tiff", 0, "MM\0*"],
];

/** The media type of `bytes`, `undefined` if they are no image Archi knows. */
export function imageType(bytes: Uint8Array): string | undefined {
  const text = (from: number, to: number) => String.fromCharCode(...bytes.subarray(from, to));
  const raster = RASTER.find(([, at, magic]) => text(at, at + magic.length) === magic)?.[0];
  if (raster) return raster;
  return isSvg(new TextDecoder().decode(bytes.subarray(0, 4096))) ? "image/svg+xml" : undefined;
}

/** Is the first element <svg>, after a declaration, comments and a DOCTYPE? */
function isSvg(start: string): boolean {
  for (let rest = start.trimStart(); ; rest = rest.trimStart()) {
    if (/^<svg[\s/>]/.test(rest)) return true;
    const doctype = /^<!DOCTYPE\s/i.test(rest);
    const inside = rest.indexOf("[");
    let end = rest.startsWith("<?") ? "?>" : rest.startsWith("<!--") ? "-->" : doctype ? ">" : "";
    // A DOCTYPE may bring definitions in brackets.
    if (doctype && inside >= 0 && inside < rest.indexOf(">")) end = "]>";
    const at = end ? rest.indexOf(end) : -1;
    if (at < 0) return false;
    rest = rest.slice(at + end.length);
  }
}

/** `bytes` as a data URL, for files that must stand alone. */
export function imageDataUrl(bytes: Uint8Array): string | undefined {
  const type = imageType(bytes);
  if (!type) return undefined;
  let bin = "";
  for (let i = 0; i < bytes.length; i += 0x8000) bin += String.fromCharCode(...bytes.subarray(i, i + 0x8000));
  return `data:${type};base64,${btoa(bin)}`;
}

/**
 * A URL that shows `bytes` in the page; the caller revokes it. An SVG can hold scripts. As an image
 * they never run, but opened in a tab of its own it is a page: as a data URL it has no origin then,
 * where a blob would be one of Beam's own pages.
 */
export function imageUrl(bytes: Uint8Array): string | undefined {
  const type = imageType(bytes);
  return type === "image/svg+xml" ? imageDataUrl(bytes) : type && URL.createObjectURL(new Blob([new Uint8Array(bytes)], { type }));
}
