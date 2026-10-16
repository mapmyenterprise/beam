// Commands as data (backlog 46): one user action, sent to the core with `model.execute(command)`.
// Mirrors `Command` in crates/archimate-core/src/edit/command.rs (JSON: the type and the fields in
// camelCase); crates/archimate-core/tests/commands.rs checks that every command type is listed here.
// Story 51 replaces this hand-written copy with types generated from the Rust ones.

export interface BoundsChange {
  id: string;
  x: number;
  y: number;
  width: number;
  height: number;
}

export interface Property {
  key: string | null;
  value: string | null;
}

/** Created concept (if any) and diagram object or connection. */
export interface Created {
  concept: string | null;
  diagram: string;
}

/** What a command produced: nothing (`null`), an id, ids, or created pairs. */
export type Outcome = null | string | string[] | Created | Created[];

type Ids = { ids: string[] };

export type Command =
  // ── figures and connections on a view ──
  | { type: "createElement"; parent: string; kind: string; name: string; x: number; y: number; size?: [number, number] | null; relation?: string | null }
  | { type: "addToView"; parent: string; element: string; x: number; y: number; relation?: string | null }
  | { type: "nest"; parent: string; moves: { id: string; x: number; y: number }[]; relations: { child: string; kind: string }[] }
  | { type: "createConnection"; view: string; source: string; target: string; kind: string }
  | { type: "setBounds"; changes: BoundsChange[] }
  | { type: "createBendpoint"; connection: string; index: number; x: number; y: number }
  | { type: "moveBendpoint"; connection: string; index: number; x: number; y: number }
  | { type: "deleteBendpoint"; connection: string; index: number }
  | { type: "clearBendpoints"; connection: string }
  | ({ type: "setAppearance"; key: "fillColor" | "lineColor" | "fontColor" | "textAlignment" | "textPosition" | "type"; value?: string | null } & Ids)
  | { type: "deleteFromView"; view: string; ids: string[] }
  | { type: "paste"; view: string; clip: unknown; dx: number; dy: number }
  | ({ type: "align"; align: "left" | "center" | "right" | "top" | "middle" | "bottom" } & Ids)
  | ({ type: "matchSize"; what: "width" | "height" | "size" } & Ids)
  | ({ type: "distribute"; horizontal: boolean } & Ids)
  | ({ type: "defaultSize" } & Ids)
  | ({ type: "reorder"; order: "bring-to-front" | "bring-forward" | "send-backward" | "send-to-back" } & Ids)
  | { type: "reconnect"; connection: string; object: string; sourceEnd: boolean }
  | { type: "addElementToView"; parent: string; element: string; bounds: { x: number; y: number; width: number; height: number } }
  | { type: "addRelationshipToView"; relationship: string; source: string; target: string }
  | { type: "deleteDiagramComponent"; id: string }
  | { type: "createGroup"; parent: string; x: number; y: number; width: number; height: number }
  | { type: "createNote"; parent: string; x: number; y: number; width: number; height: number; text: string }
  | { type: "setNoteText"; id: string; text: string }
  | { type: "createPlainConnection"; source: string; target: string }
  // ── the model: concepts, folders, views ──
  | { type: "createConcept"; kind: string; name: string; folder?: string | null }
  | { type: "createRelationship"; kind: string; name: string; source: string; target: string; folder?: string | null }
  | { type: "setRelationshipEnd"; relationship: string; concept: string; sourceEnd: boolean }
  | { type: "createView"; name: string; folder?: string | null }
  | { type: "generateView"; query: unknown; name: string; viewpoint: string }
  | { type: "createFolder"; parent: string; name: string }
  | { type: "moveToFolder"; id: string; folder: string }
  | { type: "deleteFromModel"; ids: string[] }
  | { type: "deleteView"; id: string }
  | { type: "deleteFolder"; id: string }
  // ── fields of any object ──
  | { type: "rename"; id: string; name: string }
  | { type: "setDocumentation"; id: string; text: string }
  | { type: "setPurpose"; text: string }
  | { type: "setViewpoint"; view: string; viewpoint: string }
  | { type: "addProperty"; id: string; index?: number | null; key: string; value: string }
  | { type: "removeProperties"; id: string; indices: number[]; expected?: Property[] }
  | { type: "setPropertyKey"; id: string; index: number; key: string; expected?: Property }
  | { type: "setPropertyValue"; id: string; index: number; value: string; expected?: Property }
  | { type: "moveProperty"; id: string; from: number; to: number; expected?: Property }
  | { type: "setProperties"; id: string; properties: Property[] }
  | { type: "setAttribute"; id: string; key: string; value?: string | null }
  | ({ type: "setFeature"; name: string; value?: string | null } & Ids);
