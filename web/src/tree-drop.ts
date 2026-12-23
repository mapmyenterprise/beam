// Dropping model tree items on a view (story 98), as Archi's `ArchimateDNDEditPolicy` and
// `ArchimateDiagramTransferDropTargetListener` do it: elements, relationships (with their missing
// ends) and views (as view references), several at once. What is added, and where, is one core
// command (crates/archimate-core/src/edit/drop.rs), checked against real Archi.

import type { Command, Outcome } from "./commands";
import type { Inspection } from "./generated/Inspection";
import type { NestRelation } from "./generated/NestRelation";
import { label } from "./palette";

export interface TreeDropHost {
  /** The elements the items add to `parent` (dropped ones and missing ends of relationships). */
  elements(parent: string, items: string[]): string[];
  /** The relationship types the nesting dialog offers for elements put into a figure. */
  nesting(parent: string, elements: string[]): { element: string; kinds: string[] }[];
  /** Archi's "Nested Elements Relationship" dialog. */
  ask(parentName: string, rows: { child: string; name: string; kinds: string[] }[]): Promise<NestRelation[]>;
  inspect(id: string): Inspection;
  dispatch(command: Command): Outcome | undefined;
  select(ids: string[]): void;
}

const isMac = /Mac/.test(navigator.platform);

/** With the copy key held (Ctrl, Alt on a Mac), Archi adds no connections to what the view shows. */
export const wantsConnections = (ev: DragEvent) => !(isMac ? ev.altKey : ev.ctrlKey);

/**
 * Drop `items` at `at` (relative to `parent`). `nestInto`: the name of the element figure they go
 * into, if they do; then Archi asks for the relationships to it.
 */
export async function dropTreeItems(
  host: TreeDropHost,
  items: string[],
  parent: string,
  at: { x: number; y: number },
  connections: boolean,
  nestInto: string | null,
) {
  let relations: NestRelation[] = [];
  if (nestInto !== null) {
    const rows = host.nesting(parent, host.elements(parent, items)).map(({ element, kinds }) => {
      const e = host.inspect(element);
      return { child: element, name: e.name || label(e.kind), kinds };
    });
    relations = await host.ask(nestInto, rows);
  }
  const ids = host.dispatch({ type: "dropOnView", parent, items, x: at.x, y: at.y, connections, relations });
  if (Array.isArray(ids)) host.select(ids as string[]);
}
