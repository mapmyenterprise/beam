// The in-place text editor (story 94): one box over the text it edits, as Archi's GEF direct edit
// (MultiLineTextDirectEditManager) and its tree editor (TreeTextCellEditor). One at a time.
//
//   - Single-line (names): the text wraps like the figure's label; Enter and Tab commit, line
//     breaks typed or pasted are dropped (Archi's setNormalised).
//   - Multi-line (note text): Enter starts a new line, Ctrl+Enter commits.
//   - Esc cancels; a click elsewhere commits.
//   - It opens with the whole text selected, so typing replaces it.

export interface InlineEditOptions {
  /** Where the editor goes, in page (client) coordinates; asked again when the page scrolls. `null` = gone. */
  box(): { left: number; top: number; width: number; height: number } | null;
  text: string;
  /** Accessible name of the box. */
  label: string;
  multiline?: boolean;
  align?: "left" | "center" | "right";
  /** CSS `font`. */
  font?: string;
  className?: string;
  /** The new text; called only when it changed. */
  commit(text: string): void;
  /** The edit ended with a key (Enter, Tab, Esc), after `commit`: give the focus back. */
  refocus?(): void;
}

let current: { close(commit: boolean): void } | null = null;

/** End the open editor, if any (`commit` false = cancel). */
export function endInlineEdit(commit = true) {
  current?.close(commit);
}

// A press moves the focus after its pointerdown handlers ran, which would close an editor opened
// there: openers wait for the release.
let pressed = false;
document.addEventListener("pointerdown", () => (pressed = true), true);
for (const end of ["pointerup", "pointercancel"]) window.addEventListener(end, () => (pressed = false), true);

/** Run `fn` when no pointer button is down and the current event is done. */
export function afterPress(fn: () => void) {
  if (!pressed) {
    setTimeout(fn);
    return;
  }
  const end = () => {
    window.removeEventListener("pointerup", end, true);
    window.removeEventListener("pointercancel", end, true);
    setTimeout(fn);
  };
  window.addEventListener("pointerup", end, true);
  window.addEventListener("pointercancel", end, true);
}

/** Without the characters XML can't hold (Archi's applyInvalidCharacterFilter). */
const clean = (s: string) => s.replace(/[^\t\n\r\u{20}-\u{D7FF}\u{E000}-\u{FFFD}\u{10000}-\u{10FFFF}]/gu, "");

/** Open an editor; one already open is committed first. */
export function editInPlace(o: InlineEditOptions) {
  endInlineEdit();
  const area = document.createElement("textarea");
  area.className = `inline-edit ${o.className ?? ""}`.trim();
  area.value = o.text;
  // The browser's own form of the text (line ends), to see whether it changed.
  const initial = area.value;
  area.rows = 1;
  area.spellcheck = false;
  area.setAttribute("aria-label", o.label);
  if (o.font) area.style.font = o.font;
  area.style.textAlign = o.align ?? "left";

  const place = () => {
    const box = o.box();
    if (!box) return;
    const s = area.style;
    s.left = `${box.left}px`;
    s.top = `${box.top}px`;
    s.width = `${Math.max(box.width, 40)}px`;
    s.height = "0";
    s.height = `${Math.max(area.scrollHeight + area.offsetHeight - area.clientHeight, o.multiline ? box.height : 0)}px`;
  };

  let closed = false;
  let deferred = false;
  const close = (commit: boolean, byKey = false) => {
    if (closed) return;
    closed = true;
    current = null;
    window.removeEventListener("scroll", place, true);
    window.removeEventListener("resize", place);
    document.removeEventListener("pointerdown", outside, true);
    const text = clean(area.value);
    area.remove();
    if (commit && text !== initial) o.commit(text);
    if (byKey) o.refocus?.();
  };
  // A press elsewhere commits before the press acts (Save, Undo, a new figure). In the model tree
  // the commit rebuilds the rows, which would swallow the click: there it waits for the click.
  const outside = (ev: PointerEvent) => {
    if (ev.target === area || deferred) return;
    if ((ev.target as Element).closest("#tree, #results")) {
      deferred = true;
      afterPress(() => close(true));
    } else close(true);
  };

  area.addEventListener("input", () => {
    if (!o.multiline && area.value.includes("\n") && !initial.includes("\n")) {
      const at = area.value.slice(0, area.selectionStart).replace(/\n/g, "").length;
      area.value = area.value.replace(/\n/g, "");
      area.setSelectionRange(at, at);
    }
    place();
  });
  area.addEventListener("keydown", (ev) => {
    // The workbench's keys (Delete, arrows, Ctrl+Z, …) don't act while editing.
    ev.stopPropagation();
    if (ev.isComposing) return;
    const enter = ev.key === "Enter" && (!o.multiline || ev.ctrlKey || ev.metaKey);
    if (ev.key === "Escape" || enter || (ev.key === "Tab" && !o.multiline)) {
      ev.preventDefault();
      close(ev.key !== "Escape", true);
    }
  });
  area.addEventListener("blur", () => {
    if (!deferred) close(true);
  });
  window.addEventListener("scroll", place, true);
  window.addEventListener("resize", place);
  document.addEventListener("pointerdown", outside, true);

  document.body.appendChild(area);
  current = { close };
  place();
  area.focus({ preventScroll: true });
  area.select();
}
