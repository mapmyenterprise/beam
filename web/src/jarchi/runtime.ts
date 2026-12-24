// jArchi scripting API on top of Beam's core: `$()`, collections, proxies, `model`, `console`,
// `load()`, `exit()`. Semantics follow jArchi 1.12 (knowledge/jarchi-in-beam.md, citations into
// sources/jarchi); tests/jarchi-oracle/*.ajs run identically in real Archi and here.
// No DOM: the runtime runs in a Web Worker (worker.ts).

import type { GraphCell } from "../generated/GraphCell";
import type { GraphQueryError } from "../generated/GraphQueryError";
import type { GraphQueryOptions } from "../generated/GraphQueryOptions";
import type { GraphQueryResult } from "../generated/GraphQueryResult";
import { defaultFill } from "../notation";

/** One object as the core's `snapshot()` returns it (crates/archimate-core/src/script.rs). */
interface Obj {
  id: string;
  class: string;
  parent: string | null;
  name: string | null;
  documentation: string | null;
  properties: { key: string | null; value: string | null }[];
  attrs: [string, string][];
  folder_type: string | null;
  source: string | null;
  target: string | null;
  concept: string | null;
  bounds: { x: number; y: number; width: number; height: number } | null;
  view: string | null;
  purpose: string | null;
}

/** The part of the WASM `ArchiModel` the runtime uses. */
export interface ScriptModel {
  snapshot(): unknown;
  createConcept(kind: string, name: string, folder?: string): string;
  createRelationship(kind: string, name: string, source: string, target: string, folder?: string): string;
  createView(name: string, folder?: string): string;
  createFolder(parent: string, name: string): string;
  moveToFolder(id: string, folder: string): void;
  addElementToView(parent: string, element: string, x: number, y: number, w: number, h: number): string;
  addRelationshipToView(relationship: string, source: string, target: string): string;
  deleteView(id: string): void;
  deleteFolder(id: string): void;
  deleteDiagramComponent(id: string): void;
  deleteFromModel(ids: string[]): void;
  setProperties(id: string, properties: { key: string | null; value: string | null }[]): void;
  setAttribute(id: string, key: string, value?: string): void;
  rename(id: string, name: string): void;
  setDocumentation(id: string, text: string): void;
  setPurpose(text: string): void;
  setRelationshipEnd(relationship: string, concept: string, sourceEnd: boolean): void;
  setBounds(changes: { id: string; x: number; y: number; width: number; height: number }[]): void;
  setViewpoint(view: string, viewpoint: string): void;
  setFeature(id: string, name: string, value?: string): void;
  labelExpression(id: string): string | undefined;
  labelValue(id: string): string;
  graphQuery(query: string, options: GraphQueryOptions): string;
  toXml(): string;
}

export interface RunOptions {
  /** Selected objects (diagram components or concepts) for `selection`. */
  selection?: string[];
  /** Script's own path, e.g. `/scripts/report.ajs`; `__DIR__` is its folder. */
  file?: string;
  /** Files reachable by `load()` (absolute virtual paths → content). */
  files?: Record<string, string>;
  /** Called for each console line. */
  onConsole?: (kind: "log" | "error", text: string) => void;
}

export interface RunResult {
  /** True if the script ended normally or by `exit()`. */
  ok: boolean;
  /** Uncaught error, as jArchi prints it. */
  error?: string;
  /** `model.save(path)` calls, in order, with the model as it was at that moment. */
  saves: { path: string; xml: string }[];
  /** `model.save()` was called (the model should be saved). */
  saved: boolean;
  /**
   * Files written with `$.fs.writeFile(path, text[, encoding])`, in the order first written; a
   * second write to the same path replaces the content, as a file is overwritten (backlog 121).
   */
  files: { path: string; bytes: Uint8Array }[];
}

// ───────────────────────── names ─────────────────────────

/** `ModelUtil.getKebabCase`: `BusinessActor` → `business-actor`. */
export const kebab = (s: string) => s.replace(/([a-z])([A-Z]+)/g, "$1-$2").toLowerCase();
/** `ModelUtil.getCamelCase`: `business-actor` → `BusinessActor`. */
export const camel = (s: string) =>
  s
    .split("-")
    .map((p) => (p ? p[0].toUpperCase() + p.slice(1) : p))
    .join("");

const DIAGRAM_MODELS = new Set(["ArchimateDiagramModel", "SketchModel", "CanvasModel"]);
const isRelationshipClass = (c: string) => c.endsWith("Relationship");
const COMPONENT = new Set([
  "DiagramModelArchimateObject",
  "DiagramModelArchimateConnection",
  "DiagramModelNote",
  "DiagramModelGroup",
  "DiagramModelReference",
  "DiagramModelConnection",
]);

const ACCESS = ["write", "read", "access", "readwrite"];

/** jArchi's error for a script: `Error` with the given message (what scripts see as `e.message`). */
class ScriptError extends Error {}

/** Thrown by `exit()`/`quit()`: jArchi throws the string "__EXIT__". */
const EXIT = "__EXIT__";

// ───────────────────────── runtime ─────────────────────────

export function createRuntime(m: ScriptModel, opts: RunOptions = {}) {
  let objs: Obj[] | null = null;
  let byId = new Map<string, Obj>();
  let children = new Map<string, Obj[]>();
  const proxies = new Map<string, ObjectProxy>();
  const result: RunResult = { ok: true, saves: [], saved: false, files: [] };

  /** Re-read the model after a change (lazily, on the next read). */
  const dirty = () => {
    objs = null;
  };
  const all = (): Obj[] => {
    if (!objs) {
      objs = m.snapshot() as Obj[];
      byId = new Map(objs.map((o) => [o.id, o]));
      children = new Map();
      for (const o of objs) {
        if (o.parent === null) continue;
        const list = children.get(o.parent) ?? [];
        list.push(o);
        children.set(o.parent, list);
      }
    }
    return objs;
  };
  const get = (id: string): Obj | undefined => (all(), byId.get(id));
  const kids = (id: string): Obj[] => (all(), children.get(id) ?? []);
  const modelObj = () => all()[0];

  /** Run a core write and translate its JSON error into jArchi's message. */
  function write<T>(fn: () => T, messages: Record<string, string> = {}): T {
    try {
      return fn();
    } catch (e) {
      const raw = e instanceof Error ? e.message : String(e);
      let key = raw;
      try {
        key = JSON.parse(raw).error ?? raw;
      } catch {
        // not JSON
      }
      throw new ScriptError(messages[key] ?? raw);
    } finally {
      dirty();
    }
  }

  // ── what an object "is" for selectors and proxies ──

  /** The concept a diagram component shows, else the object itself. */
  const referenced = (o: Obj): Obj => (o.concept ? (get(o.concept) ?? o) : o);
  const isConcept = (o: Obj) =>
    !COMPONENT.has(o.class) && o.class !== "Folder" && o.class !== "ArchimateModel" && !DIAGRAM_MODELS.has(o.class) && o.parent !== null;
  const typeName = (o: Obj) => kebab(referenced(o).class);
  const nameOf = (o: Obj): string => {
    const r = referenced(o);
    return (o.class === "DiagramModelArchimateObject" || o.class === "DiagramModelArchimateConnection" ? r.name : o.name) ?? "";
  };

  /** `SelectorFilterFactory.getFilter`: one selector against one object. */
  function matches(o: Obj, sel: string): boolean {
    const r = referenced(o);
    switch (sel) {
      case "*":
        return isConcept(o) || DIAGRAM_MODELS.has(o.class) || o.class === "Folder";
      case "concept":
        return isConcept(r);
      case "element":
        return isConcept(r) && !isRelationshipClass(r.class);
      case "relationship":
      case "relation":
        return isConcept(r) && isRelationshipClass(r.class);
      case "view":
        return DIAGRAM_MODELS.has(o.class);
    }
    if (sel.startsWith("#")) return o.id === sel.slice(1);
    if (sel.startsWith(".")) return nameOf(o) === sel.slice(1);
    const dot = sel.indexOf(".");
    if (dot > 0) return typeName(o) === sel.slice(0, dot) && nameOf(o) === sel.slice(dot + 1);
    return typeName(o) === sel;
  }

  const KNOWN = /^(\*|concept|element|relationship|relation|view|#.+|\..+|[a-z][a-z-]*(\..*)?)$/;

  /** Pre-order descendants (`eAllContents`). */
  function descendants(o: Obj, out: Obj[] = []): Obj[] {
    for (const c of kids(o.id)) {
      out.push(c);
      descendants(c, out);
    }
    return out;
  }

  // ── proxies ──

  const proxy = (id: string | null | undefined): ObjectProxy | null => {
    if (!id || !get(id)) return null;
    let p = proxies.get(id);
    if (!p) {
      p = new ObjectProxy(id);
      proxies.set(id, p);
    }
    return p;
  };

  /** A collection of proxies (jArchi's `EObjectProxyCollection`, an ArrayList). */
  class Coll extends Array<ObjectProxy> {
    static get [Symbol.species]() {
      return Array;
    }
    static of2(items: (ObjectProxy | null)[], dedup = true): Coll {
      const c = new Coll();
      const seen = new Set<string>();
      for (const p of items) {
        if (!p) continue;
        if (dedup && seen.has(p.id)) continue;
        seen.add(p.id);
        Array.prototype.push.call(c, p);
      }
      return c;
    }
    size() {
      return this.length;
    }
    isEmpty() {
      return this.length === 0;
    }
    get(i: number) {
      return this[i] ?? null;
    }
    first() {
      return this[0] ?? null;
    }
    each(fn: (p: ObjectProxy) => unknown) {
      for (const p of [...this]) fn(p);
    }
    contains(p: ObjectProxy) {
      return this.includes(p);
    }
    /** `filter(selector)` or `filter(predicate)`. */
    filter(sel: unknown): any {
      if (typeof sel === "function") {
        const out: ObjectProxy[] = [];
        for (const p of this) {
          const keep = (sel as (p: ObjectProxy) => unknown)(p);
          if (typeof keep !== "boolean") throw new ScriptError("class java.lang.String cannot be cast to class java.lang.Boolean");
          if (keep) out.push(p);
        }
        return Coll.of2(out);
      }
      if (typeof sel !== "string" || !sel || !KNOWN.test(sel)) return new Coll();
      const hits = this.filter((p: ObjectProxy) => matches(p.obj, sel) === true) as Coll;
      return sel.startsWith("#") ? Coll.of2(hits.slice(0, 1)) : hits;
    }
    // @ts-expect-error jArchi's find(selector) replaces Array.prototype.find(predicate).
    find(sel?: string): Coll {
      const out: ObjectProxy[] = [];
      for (const p of this) out.push(...p.descendants());
      const c = Coll.of2(out);
      return sel === undefined ? c : c.filter(sel);
    }
    is(sel: string) {
      return !this.filter(sel).isEmpty();
    }
    has(sel: string) {
      return Coll.of2(this.filter((p: ObjectProxy) => Coll.of2(p.descendants()).is(sel)));
    }
    not(sel: unknown): Coll {
      if (sel instanceof Coll) {
        const drop = new Set(sel.map((p) => p.id));
        const keep = this.filter((p: ObjectProxy) => !drop.has(p.id)) as ObjectProxy[];
        this.length = 0;
        for (const p of keep) Array.prototype.push.call(this, p);
        return this;
      }
      const hit = new Set((this.filter(sel) as Coll).map((p) => p.id));
      if (typeof sel !== "string" || !KNOWN.test(sel)) return new Coll();
      return Coll.of2(this.filter((p: ObjectProxy) => !hit.has(p.id)));
    }
    /** `add(selector | collection | proxy)`. */
    add(x: unknown): any {
      if (x instanceof ObjectProxy) {
        Array.prototype.push.call(this, x);
        return true;
      }
      if (x instanceof Coll) {
        for (const p of Coll.of2([...x])) Array.prototype.push.call(this, p);
        return this;
      }
      if (typeof x === "string") {
        if (this.length === 0) return this;
        for (const p of api.$(x)) Array.prototype.push.call(this, p);
        return this;
      }
      return this;
    }
    children(sel?: string) {
      const c = Coll.of2(this.flatMap((p) => p.childList()));
      return sel === undefined ? c : c.filter(sel);
    }
    parent(sel?: string) {
      const c = Coll.of2(
        this.map((p) => p.parentProxy()),
        false,
      );
      return sel === undefined ? c : c.filter(sel);
    }
    parents(sel?: string) {
      const out: ObjectProxy[] = [];
      for (const p of this) {
        let q = p.parentProxy();
        while (q && q.obj.class !== "ArchimateModel") {
          out.push(q);
          q = q.parentProxy();
        }
      }
      const c = Coll.of2(out, false);
      return sel === undefined ? c : c.filter(sel);
    }
    rels(sel?: string) {
      const c = Coll.of2(
        this.flatMap((p) => [...p.relations("out"), ...p.relations("in")]),
        false,
      );
      return sel === undefined ? c : c.filter(sel);
    }
    inRels(sel?: string) {
      const c = Coll.of2(
        this.flatMap((p) => p.relations("in")),
        false,
      );
      return sel === undefined ? c : c.filter(sel);
    }
    outRels(sel?: string) {
      const c = Coll.of2(
        this.flatMap((p) => p.relations("out")),
        false,
      );
      return sel === undefined ? c : c.filter(sel);
    }
    sourceEnds(sel?: string) {
      const c = Coll.of2(this.map((p) => p.source));
      return sel === undefined ? c : c.filter(sel);
    }
    targetEnds(sel?: string) {
      const c = Coll.of2(this.map((p) => p.target));
      return sel === undefined ? c : c.filter(sel);
    }
    ends(sel?: string) {
      const c = Coll.of2(this.flatMap((p) => [p.source, p.target]));
      return sel === undefined ? c : c.filter(sel);
    }
    objectRefs(sel?: string) {
      const c = Coll.of2(
        this.flatMap((p) => p.refs()),
        false,
      );
      return sel === undefined ? c : c.filter(sel);
    }
    viewRefs(sel?: string) {
      const c = Coll.of2(
        this.flatMap((p) => [...Coll.of2(p.refs().map((r) => proxy(r.obj.view)))]),
        false,
      );
      return sel === undefined ? c : c.filter(sel);
    }
    attr(name: string, value?: unknown): any {
      if (arguments.length < 2) return this.first()?.attr(name) ?? null;
      for (const p of this) p.attr(name, value);
      return this;
    }
    prop(...args: unknown[]): any {
      if (args.length === 0 || args.length === 1 || (args.length === 2 && args[1] === true)) {
        const f = this.first();
        return f ? (f.prop as (...a: unknown[]) => unknown)(...args) : null;
      }
      for (const p of this) (p.prop as (...a: unknown[]) => unknown)(...args);
      return this;
    }
    removeProp(key: string, value?: string) {
      for (const p of this) p.removeProp(key, value);
      return this;
    }
    delete() {
      for (const p of [...this]) p.delete();
      return this;
    }
    clone() {
      return Coll.of2([...this], false);
    }
    toString() {
      return `[${this.map((p) => String(p)).join(", ")}]`;
    }
  }

  /** A jArchi object proxy; properties read the current model, writes go through the core. */
  class ObjectProxy {
    constructor(readonly id: string) {}
    get obj(): Obj {
      const o = get(this.id);
      if (!o) throw new ScriptError(`Object ${this.id} was deleted`);
      return o;
    }
    get type(): string {
      return typeName(this.obj);
    }
    get name(): string {
      return nameOf(this.obj);
    }
    set name(v: unknown) {
      if (typeof v !== "string" && v !== null) return; // jArchi ignores a wrong type
      const o = this.obj;
      if (o.class === "Folder" && o.folder_type) return; // top-level folder names are fixed
      write(() => m.rename(referenced(o).id, v ?? ""));
    }
    get documentation(): string {
      const o = referenced(this.obj);
      return (o.class === "ArchimateModel" ? o.purpose : o.documentation) ?? "";
    }
    set documentation(v: unknown) {
      const o = referenced(this.obj);
      if (o.class === "ArchimateModel") write(() => m.setPurpose(String(v ?? "")));
      else write(() => m.setDocumentation(o.id, String(v ?? "")));
    }
    get concept(): ObjectProxy | null {
      const o = this.obj;
      return o.concept ? proxy(o.concept) : isConcept(o) ? this : null;
    }
    get model(): ObjectProxy {
      return proxy(modelObj().id)!;
    }
    get view(): ObjectProxy | null {
      return proxy(this.obj.view);
    }
    get source(): ObjectProxy | null {
      return proxy(this.obj.source);
    }
    set source(v: ObjectProxy | null) {
      this.setEnd(v, true);
    }
    get target(): ObjectProxy | null {
      return proxy(this.obj.target);
    }
    set target(v: ObjectProxy | null) {
      this.setEnd(v, false);
    }
    /** `ArchimateRelationshipProxy.setSource/setTarget`: model change, views follow (core). */
    private setEnd(v: ObjectProxy | null, source: boolean) {
      const o = this.obj;
      if (!isRelationshipClass(o.class) || !v?.concept) return;
      const end = v.concept;
      const other = proxy(source ? o.target : o.source);
      const pair = source ? `${end} and ${other}` : `${other} and ${end}`;
      write(() => m.setRelationshipEnd(o.id, end.id, source), {
        "not-allowed": `Attempt to set ${source ? "source" : "target"} of ${o.class} to ${end} will create invalid relationship between ${pair}`,
      });
    }
    toString() {
      return `${this.type}: ${this.name}`;
    }

    // ── model members ──
    get purpose(): string {
      return modelObj().purpose ?? "";
    }
    set purpose(v: unknown) {
      write(() => m.setPurpose(String(v ?? "")));
    }
    find(sel?: string): Coll {
      return api.$(sel ?? "*").filter(sel === undefined ? "*" : sel);
    }
    createElement(type: string, name: string | null, folder?: ObjectProxy | null) {
      const kind = camel(String(type));
      const id = write(() => m.createConcept(kind, name ?? "", folder?.id), { "unknown-type": `Could not create element of type: ${type}` });
      return proxy(id);
    }
    createRelationship(type: string, name: string | null, source: ObjectProxy, target: ObjectProxy, folder?: ObjectProxy | null) {
      const kind = camel(String(type));
      const id = write(() => m.createRelationship(kind, name ?? "", source.concept!.id, target.concept!.id, folder?.id), {
        "unknown-type": `Could not create relationship of type: ${type}`,
        "not-allowed": `Invalid relationship of type ${type}`,
      });
      return proxy(id);
    }
    createArchimateView(name: string | null, folder?: ObjectProxy | null) {
      return proxy(write(() => m.createView(name ?? "", folder?.id)));
    }
    save(path?: string) {
      if (path !== undefined) result.saves.push({ path: String(path), xml: m.toXml() });
      result.saved = true;
    }

    // ── folders ──
    createFolder(name: string | null) {
      return proxy(write(() => m.createFolder(this.id, name ?? "")));
    }
    /** `folder.add(x)` moves; `view.add(...)` / `object.add(...)` places on a view. */
    add(x: ObjectProxy, ...rest: unknown[]): ObjectProxy | null {
      const o = this.obj;
      if (o.class === "Folder") {
        write(() => m.moveToFolder(x.id, this.id), { "invalid-parent": "Incorrect folder type" });
        return null;
      }
      const c = x.obj;
      if (isRelationshipClass(c.class)) {
        const [src, tgt] = rest as ObjectProxy[];
        return proxy(
          write(() => m.addRelationshipToView(c.id, src.id, tgt.id), {
            "ends-mismatch": "Invalid connection, source and target must match relationship source and target",
          }),
        );
      }
      const [x0, y0, w = -1, h = -1, autoNest = false] = rest as [number, number, number?, number?, boolean?];
      if ((w !== -1 && w <= 0) || (h !== -1 && h <= 0)) throw new ScriptError("Width or height cannot be zero or less");
      let parent = this.id;
      let bx = Math.trunc(x0);
      let by = Math.trunc(y0);
      if (autoNest) {
        const nest = nestTarget(this.obj, bx, by, w, h, c.class);
        if (nest) ({ parent, x: bx, y: by } = nest);
      }
      return proxy(
        write(() => m.addElementToView(parent, c.id, bx, by, Math.trunc(w), Math.trunc(h)), { "invalid-parent": "Cannot add to non-container object" }),
      );
    }

    // ── structure ──
    descendants(): ObjectProxy[] {
      const o = this.obj;
      if (o.class === "DiagramModelArchimateConnection" || o.class === "DiagramModelConnection") return [];
      let list = descendants(o);
      if (COMPONENT.has(o.class)) list = list.filter((d) => d.class === "DiagramModelArchimateObject");
      return list.map((d) => proxy(d.id)!);
    }
    childList(): ObjectProxy[] {
      const o = this.obj;
      if (o.class === "ArchimateModel" || o.class === "Folder") return kids(o.id).map((k) => proxy(k.id)!);
      if (DIAGRAM_MODELS.has(o.class)) {
        // Immediate objects, plus every connection of the whole view.
        const objects = kids(o.id).filter((k) => !k.class.includes("Connection"));
        const conns = descendants(o).filter((d) => d.class.includes("Connection"));
        return [...objects, ...conns].map((k) => proxy(k.id)!);
      }
      if (COMPONENT.has(o.class) && !o.class.includes("Connection"))
        return kids(o.id)
          .filter((k) => !k.class.includes("Connection"))
          .map((k) => proxy(k.id)!);
      return [];
    }
    parentProxy(): ObjectProxy | null {
      return proxy(this.obj.parent);
    }
    relations(dir: "in" | "out"): ObjectProxy[] {
      const o = this.obj;
      const key = dir === "out" ? "source" : "target";
      if (COMPONENT.has(o.class))
        return all()
          .filter((x) => x.class.includes("Connection") && x[key] === o.id)
          .map((x) => proxy(x.id)!);
      return all()
        .filter((x) => isConcept(x) && isRelationshipClass(x.class) && x[key] === o.id)
        .map((x) => proxy(x.id)!);
    }
    refs(): ObjectProxy[] {
      const id = this.obj.id;
      return all()
        .filter((x) => x.concept === id)
        .map((x) => proxy(x.id)!);
    }

    // ── properties ──
    prop(key?: unknown, value?: unknown, dup?: unknown): any {
      const target = this.propTarget();
      const props = target.properties;
      if (key === undefined) return javaList([...new Set(props.map((p) => p.key ?? ""))]);
      if (key === null) return value === undefined ? null : this;
      const k = String(key);
      if (value === undefined || value === true || value === false) {
        const values = props.filter((p) => (p.key ?? "") === k).map((p) => p.value ?? "");
        return value === true ? javaList(values) : (values[0] ?? null);
      }
      if (value === null) return this;
      if (typeof value !== "string") throw new ScriptError("Unsupported property value type");
      const list = props.map((p) => ({ ...p }));
      if (dup === true || !list.some((p) => (p.key ?? "") === k)) list.push({ key: k, value });
      else for (const p of list) if ((p.key ?? "") === k) p.value = value;
      write(() => m.setProperties(target.id, list));
      return this;
    }
    removeProp(key: string, value?: string) {
      const target = this.propTarget();
      const list = target.properties.filter((p) => !((p.key ?? "") === key && (value === undefined || (p.value ?? "") === value)));
      write(() => m.setProperties(target.id, list));
      return this;
    }
    /** Diagram components carry the concept's properties. */
    propTarget(): Obj {
      const o = this.obj;
      return o.class === "DiagramModelArchimateObject" || o.class === "DiagramModelArchimateConnection" ? referenced(o) : o;
    }
    attr(name: string, value?: unknown): any {
      const key =
        {
          "access-type": "accessType",
          "influence-strength": "influenceStrength",
          "association-directed": "associationDirected",
          "junction-type": "junctionType",
        }[name] ?? name;
      if (arguments.length < 2) return (this as any)[key] ?? null;
      (this as any)[key] = value;
      return this;
    }

    // ── ArchiMate views: viewpoint (jArchi ArchimateDiagramModelProxy) ──
    /** `{id, name}` as a Java map; an unknown stored id reads as None (ViewpointManager falls back). */
    get viewpoint(): any {
      if (this.obj.class !== "ArchimateDiagramModel") return undefined;
      const id = this.stored("viewpoint") ?? "";
      const vp = VIEWPOINTS.find((v) => v.id === id) ?? VIEWPOINTS[0];
      return javaMap({ id: vp.id, name: vp.name });
    }
    /** By id; an unknown id silently becomes None (`setViewpoint` stores `getViewpoint(id).getID()`). */
    set viewpoint(v: unknown) {
      if (this.obj.class !== "ArchimateDiagramModel") return;
      const id = VIEWPOINTS.some((p) => p.id === String(v)) ? String(v) : "";
      write(() => m.setViewpoint(this.id, id));
    }
    /** jArchi `isAllowedConceptForViewpoint("business-actor")`: false for an unknown type name. */
    isAllowedConceptForViewpoint(name: string): boolean {
      const kind = camel(String(name));
      if (!ELEMENT_TYPES.has(kind) && !RELATIONSHIP_TYPES.has(kind)) return false;
      return allowedInViewpoint(this.stored("viewpoint") ?? "", kind);
    }

    // ── label expressions (jArchi EObjectProxy, Archi TextRenderer.isSupportedObject) ──
    private labelSupported(): boolean {
      const o = this.obj;
      if (o.class === "DiagramModelArchimateObject") return referenced(o).class !== "Junction";
      return ["DiagramModelArchimateConnection", "DiagramModelNote", "DiagramModelGroup", "DiagramModelReference", "DiagramModelConnection", "Folder"].includes(
        o.class,
      );
    }
    get labelExpression(): string | null {
      return this.labelSupported() ? (m.labelExpression(this.id) ?? null) : null;
    }
    set labelExpression(v: unknown) {
      if (!this.labelSupported()) throw new ScriptError(`Label expressions are not supported for ${this}`);
      write(() => m.setFeature(this.id, "labelExpression", v == null ? "" : String(v)));
    }
    get labelValue(): string {
      return this.labelSupported() ? m.labelValue(this.id) : "";
    }
    // ── relationship and junction attributes ──
    private stored(key: string): string | undefined {
      return this.obj.attrs.find(([k]) => k === key)?.[1];
    }
    private store(key: string, value: string | undefined) {
      write(() => m.setAttribute(this.id, key, value));
    }
    get accessType(): string | undefined {
      if (this.obj.class !== "AccessRelationship") return undefined;
      return ACCESS[Number(this.stored("accessType") ?? 0)] ?? "write";
    }
    set accessType(v: unknown) {
      const i = ACCESS.indexOf(String(v).toLowerCase());
      if (this.obj.class === "AccessRelationship" && i >= 0) this.store("accessType", i === 0 ? undefined : String(i));
    }
    get influenceStrength(): string | undefined {
      return this.obj.class === "InfluenceRelationship" ? (this.stored("strength") ?? "") : undefined;
    }
    set influenceStrength(v: unknown) {
      if (this.obj.class === "InfluenceRelationship") this.store("strength", v ? String(v) : undefined);
    }
    get associationDirected(): boolean | undefined {
      return this.obj.class === "AssociationRelationship" ? this.stored("directed") === "true" : undefined;
    }
    set associationDirected(v: unknown) {
      if (this.obj.class === "AssociationRelationship") this.store("directed", v === true ? "true" : undefined);
    }
    get junctionType(): string | undefined {
      return this.obj.class === "Junction" ? (this.stored("type") === "or" ? "or" : "and") : undefined;
    }
    set junctionType(v: unknown) {
      if (this.obj.class === "Junction") this.store("type", v === "or" ? "or" : undefined);
    }

    // ── diagram object appearance and geometry ──
    get bounds(): any {
      const b = this.obj.bounds;
      return b ? javaMap({ x: b.x, y: b.y, width: b.width, height: b.height }) : undefined;
    }
    set bounds(v: any) {
      const b = this.obj.bounds;
      if (!b || !v) return;
      const n = (x: unknown, d: number) => (typeof x === "number" ? Math.trunc(x) : d);
      write(() => m.setBounds([{ id: this.id, x: n(v.x, b.x), y: n(v.y, b.y), width: n(v.width, b.width), height: n(v.height, b.height) }]));
    }
    get fillColor(): string | undefined {
      const o = this.obj;
      if (!o.bounds) return undefined;
      return (
        this.stored("fillColor") ??
        defaultFill(o.concept ? referenced(o).class : null, o.class === "DiagramModelGroup" ? "Group" : o.class === "DiagramModelNote" ? "Note" : o.class)
      );
    }
    set fillColor(v: unknown) {
      this.setColor("fillColor", v);
    }
    get fontColor(): string | undefined {
      return COMPONENT.has(this.obj.class) ? (this.stored("fontColor") ?? "#000000") : undefined;
    }
    set fontColor(v: unknown) {
      this.setColor("fontColor", v);
    }
    get lineColor(): string | undefined {
      return COMPONENT.has(this.obj.class) ? (this.stored("lineColor") ?? "#000000") : undefined;
    }
    set lineColor(v: unknown) {
      this.setColor("lineColor", v);
    }
    private setColor(key: string, v: unknown) {
      if (v === null || v === undefined || v === "") return this.store(key, undefined);
      if (typeof v !== "string" || !/^#[0-9a-fA-F]{6}$/.test(v)) throw new ScriptError(`Color value of ${v} is incorrect`);
      this.store(key, v.toLowerCase());
    }
    get textAlignment(): number | undefined {
      const o = this.obj;
      if (!o.bounds) return undefined;
      const left = o.class === "DiagramModelGroup" || o.class === "DiagramModelNote" || referenced(o).class === "Grouping";
      return Number(this.stored("textAlignment") ?? (left ? 1 : 2));
    }
    set textAlignment(v: unknown) {
      if (![1, 2, 4].includes(v as number)) throw new ScriptError("Text alignment value is incorrect");
      this.store("textAlignment", String(v));
    }
    get textPosition(): number | undefined {
      return this.obj.bounds ? Number(this.stored("textPosition") ?? 0) : undefined;
    }
    set textPosition(v: unknown) {
      const n = Math.min(2, Math.max(0, Number(v)));
      this.store("textPosition", n === 0 ? undefined : String(n));
    }
    get figureType(): number | undefined {
      return this.obj.class === "DiagramModelArchimateObject" ? Number(this.stored("type") ?? 0) : undefined;
    }
    set figureType(v: unknown) {
      if (this.obj.class === "DiagramModelArchimateObject") this.store("type", Number(v) === 1 ? "1" : undefined);
    }

    // ── deletion (Archi's cascades live in the core) ──
    delete() {
      const o = this.obj;
      if (o.class === "ArchimateModel") throw new ScriptError(`delete() is not implemented for ${this}`);
      if (o.class === "Folder") {
        if (!o.folder_type) write(() => m.deleteFolder(o.id));
        return;
      }
      if (DIAGRAM_MODELS.has(o.class)) return void write(() => m.deleteView(o.id));
      if (COMPONENT.has(o.class)) return void write(() => m.deleteDiagramComponent(o.id));
      write(() => m.deleteFromModel([o.id]));
    }
  }

  /** `ModelUtil.getNestedParentAndBounds`: the deepest container (last in document order) whose
   * absolute bounds contain the new bounds; returns it and the bounds relative to it. */
  function nestTarget(view: Obj, x: number, y: number, w: number, h: number, kind: string) {
    const abs = new Map<string, { x: number; y: number; w: number; h: number }>();
    const size = (o: Obj) => ({ w: o.bounds!.width < 0 ? 120 : o.bounds!.width, h: o.bounds!.height < 0 ? 55 : o.bounds!.height });
    const width = w < 0 ? (kind === "Junction" ? 15 : 120) : w;
    const height = h < 0 ? (kind === "Junction" ? 15 : 55) : h;
    let best: { parent: string; x: number; y: number } | null = null;
    for (const o of descendants(view)) {
      if (!o.bounds) continue;
      const p = abs.get(o.parent ?? "") ?? { x: 0, y: 0, w: 0, h: 0 };
      const a = { x: p.x + o.bounds.x, y: p.y + o.bounds.y, ...size(o) };
      abs.set(o.id, a);
      const container = o.class === "DiagramModelGroup" || (o.class === "DiagramModelArchimateObject" && referenced(o).class !== "Junction");
      if (container && x >= a.x && y >= a.y && x + width <= a.x + a.w && y + height <= a.y + a.h) best = { parent: o.id, x: x - a.x, y: y - a.y };
    }
    return best;
  }

  // ── globals ──

  const consoleOut = (kind: "log" | "error", text: string) => opts.onConsole?.(kind, text);
  const show = (v: unknown): string => (v === null ? "null" : v === undefined ? "undefined" : String(v));

  const jArchi = Object.assign(
    (sel?: unknown): Coll => {
      if (sel instanceof ObjectProxy) return Coll.of2([sel]);
      if (sel instanceof Coll) return sel;
      if (sel === selection) return selection;
      if (typeof sel !== "string" || sel === "") return new Coll();
      const c = Coll.of2(
        all()
          .slice(1)
          .map((o) => proxy(o.id)),
      );
      const hits = c.filter(sel);
      return sel.startsWith("#") || sel === "*" ? hits : hits.filter("*");
    },
    {
      model: {
        isAllowedRelationship(rel: string, src: string, tgt: string): boolean {
          const known = (t: string) =>
            /^[a-z]+(-[a-z]+)*$/.test(t) && (ELEMENT_TYPES.has(camel(t)) || (camel(t).endsWith("Relationship") && RELATIONSHIP_TYPES.has(camel(t))));
          if (!known(rel) || !known(src) || !known(tgt)) throw new ScriptError("Invalid type name.");
          return allowed(camel(src), camel(tgt), camel(rel));
        },
      },
      fs: {
        // jArchi's `FS.writeFile`: UTF-8 by default, `"BASE64"` decodes binary; the browser
        // cannot write to disk, so the run's files are offered as a download (backlog 121).
        writeFile(path: string, text: string, encoding?: string) {
          const target = String(path);
          const content = String(text);
          const enc = encoding === undefined ? "UTF-8" : String(encoding);
          const bytes = encodeFile(content, enc, (note) => consoleOut("log", note));
          const at = result.files.findIndex((f) => f.path === target);
          if (at >= 0) result.files[at].bytes = bytes;
          else result.files.push({ path: target, bytes });
          // A text file the script writes can be `load()`ed afterwards, as from disk.
          if (enc !== "BASE64" && opts.files) opts.files[normalize(target)] = content;
        },
      },
    },
  );

  // ── Beam's own, not in jArchi ──

  /**
   * More than in the Query tab: a script does not stop the page, and "Stop" ends it. It never gets a
   * part of the rows without being told: the values kept run out first, which is an error.
   */
  const QUERY_LIMITS: GraphQueryOptions = { max_rows: 2_000_000, max_steps: 200_000_000 };

  const cellValue = (c: GraphCell): unknown => {
    switch (c.kind) {
      case "null":
        return null;
      case "bool":
      case "number":
      case "text":
        return c.value;
      case "list":
        return c.items.map(cellValue);
      case "concept":
      case "view":
        return proxy(c.id);
      case "in-view":
        return { concept: proxy(c.concept), view: proxy(c.view) };
      case "path":
        return { nodes: c.nodes.map(cellValue), relationships: c.relationships.map(cellValue) };
    }
  };

  const beam = Object.freeze({
    /** A graph query (docs/query-language.md) on the model as it is now: one object per row, by column name. */
    query(text: string): Record<string, unknown>[] {
      const query = String(text);
      let found: GraphQueryResult;
      try {
        found = JSON.parse(m.graphQuery(query, QUERY_LIMITS));
      } catch (e) {
        const error: GraphQueryError = JSON.parse((e as Error).message);
        const before = query.slice(0, error.offset).split("\n");
        const hint = error.suggestion ? ` Did you mean ${error.suggestion}?` : "";
        throw new ScriptError(`Query, line ${before.length}, column ${before[before.length - 1].length + 1}: ${error.message}${hint}`);
      }
      return found.rows.map((row) => Object.fromEntries(row.map((c, i) => [found.columns[i], cellValue(c)])));
    },
  });

  const selection = Coll.of2((opts.selection ?? []).map((id) => proxy(id)));
  const file = opts.file ?? "/scripts/script.ajs";
  const dir = file.slice(0, file.lastIndexOf("/") + 1);

  const api = {
    $: jArchi,
    jArchi,
    beam,
    model: proxy(modelObj().id)!,
    selection,
    console: {
      log: (...a: unknown[]) => consoleOut("log", a.map(show).join(" ")),
      print: (a: unknown) => consoleOut("log", show(a)),
      println: (a: unknown) => consoleOut("log", show(a)),
      error: (a: unknown) => consoleOut("error", show(a)),
      clear: () => {},
      show: () => {},
      hide: () => {},
      setText: () => {},
      setTextColor: () => {},
      setDefaultTextColor: () => {},
    },
    exit: () => {
      throw EXIT;
    },
    quit: () => {
      throw EXIT;
    },
    load: (path: string) => {
      const text = opts.files?.[normalize(path)];
      if (text === undefined) throw new ScriptError(`Cannot load script: ${path}`);
      // Global scope, as Nashorn/Graal `load()`.
      (0, eval)(text);
    },
    __DIR__: dir,
    __FILE__: file,
    __SCRIPTS_DIR__: dir,
    TEXT_ALIGNMENT: Object.freeze({ LEFT: 1, CENTER: 2, RIGHT: 4 }),
    TEXT_POSITION: Object.freeze({ TOP: 0, CENTER: 1, BOTTOM: 2 }),
    CONNECTION_TEXT_POSITION: Object.freeze({ SOURCE: 0, MIDDLE: 1, TARGET: 2 }),
    CONNECTION_STYLE: Object.freeze({
      LINE_SOLID: 0,
      ARROW_FILL_TARGET: 1,
      LINE_DASHED: 2,
      LINE_DOTTED: 4,
      ARROW_NONE: 0,
      ARROW_FILL_SOURCE: 8,
      ARROW_HOLLOW_TARGET: 16,
      ARROW_HOLLOW_SOURCE: 32,
      ARROW_LINE_TARGET: 64,
      ARROW_LINE_SOURCE: 128,
    }),
    LINE_STYLE: Object.freeze({ SOLID: 0, DASHED: 1, DOTTED: 2, NONE: 3 }),
    BORDER: Object.freeze({ TABBED: 0, DOGEAR: 0, RECTANGLE: 1, NONE: 2 }),
    GRADIENT: Object.freeze({ NONE: -1, TOP: 0, LEFT: 1, RIGHT: 2, BOTTOM: 3 }),
    SHOW_ICON: Object.freeze({ IF_NO_IMAGE: 0, ALWAYS: 1, NEVER: 2 }),
    IMAGE_SOURCE: Object.freeze({ SPECIALIZATION: 0, CUSTOM: 1 }),
    IMAGE_POSITION: Object.freeze({
      TOP_LEFT: 0,
      TOP_CENTRE: 1,
      TOP_CENTER: 1,
      TOP_RIGHT: 2,
      MIDDLE_LEFT: 3,
      MIDDLE_CENTRE: 4,
      MIDDLE_CENTER: 4,
      MIDDLE_RIGHT: 5,
      BOTTOM_LEFT: 6,
      BOTTOM_CENTRE: 7,
      BOTTOM_CENTER: 7,
      BOTTOM_RIGHT: 8,
      FILL: 9,
    }),
    CONNECTION_ROUTER: Object.freeze({ BENDPOINT: 0, MANHATTAN: 1 }),
    Java: {
      type: (name: string) => {
        throw new ScriptError(`Java.type("${name}") is not available in Beam (scripts run in the browser)`);
      },
    },
  };

  function normalize(path: string): string {
    const parts: string[] = [];
    for (const p of path.replace(/\\/g, "/").split("/")) {
      if (p === "..") parts.pop();
      else if (p !== "." && p !== "") parts.push(p);
    }
    return "/" + parts.join("/");
  }

  return { api, result };
}

/**
 * The bytes `FS.writeFile` writes for `text` in `encoding`: `BASE64` decodes (Java's basic decoder),
 * UTF-8 and the one-byte encodings ISO-8859-1 and US-ASCII encode (a character they lack becomes
 * `?`, as in Java). Other encodings are written as UTF-8, with a note on the console.
 */
export function encodeFile(text: string, encoding: string, note: (text: string) => void = () => {}): Uint8Array {
  if (encoding === "BASE64") {
    let raw: string;
    try {
      raw = atob(text);
    } catch {
      throw new ScriptError("Illegal base64 character");
    }
    return Uint8Array.from(raw, (c) => c.charCodeAt(0));
  }
  const upper = encoding.toUpperCase().replace(/_/g, "-");
  const oneByte = ["ISO-8859-1", "ISO8859-1", "LATIN1", "US-ASCII", "ASCII"].includes(upper);
  if (oneByte) {
    const max = upper.includes("ASCII") ? 0x7f : 0xff;
    return Uint8Array.from(text, (c) => (c.charCodeAt(0) <= max ? c.charCodeAt(0) : 0x3f));
  }
  if (upper !== "UTF-8" && upper !== "UTF8") note(`Beam writes "${encoding}" as UTF-8`);
  return new TextEncoder().encode(text);
}

/** A Java `Map` as GraalJS shows it: properties readable and writable, but `JSON.stringify` gives `{}`. */
function javaMap<T extends object>(values: T): T {
  const o = {} as T;
  for (const [k, v] of Object.entries(values)) Object.defineProperty(o, k, { value: v, writable: true, enumerable: false, configurable: true });
  return o;
}

/** A Java `List`: array access, but `String(list)` is `[a, b]`. */
function javaList<T>(items: T[]): T[] {
  const list = [...items];
  Object.defineProperty(list, "toString", { value: () => `[${list.map(String).join(", ")}]`, enumerable: false });
  return list;
}

let ELEMENT_TYPES = new Set<string>();
let RELATIONSHIP_TYPES = new Set<string>();
let allowed: (src: string, tgt: string, rel: string) => boolean = () => false;
let VIEWPOINTS: { id: string; name: string }[] = [{ id: "", name: "None" }];
let allowedInViewpoint: (viewpoint: string, kind: string) => boolean = () => true;

/** Archi's viewpoints ("None" first) and its `isAllowedConcept` (the worker passes them once). */
export function setViewpointInfo(list: { id: string; name: string }[], isAllowed: (viewpoint: string, kind: string) => boolean) {
  VIEWPOINTS = list;
  allowedInViewpoint = isAllowed;
}

/** Type tables from the core (the worker passes them once). */
export function setTypeInfo(elements: string[], relationships: string[], isAllowed: (src: string, tgt: string, rel: string) => boolean) {
  ELEMENT_TYPES = new Set(elements);
  RELATIONSHIP_TYPES = new Set(relationships);
  allowed = isAllowed;
}

/**
 * Run a script against `model`. Globals are installed on `globalThis` (scripts and `load()`ed
 * files run at global scope, as in jArchi), so run one script per worker.
 */
export function runScript(model: ScriptModel, code: string, opts: RunOptions = {}): RunResult {
  const { api, result } = createRuntime(model, opts);
  Object.assign(globalThis, api);
  try {
    (0, eval)(code);
  } catch (e) {
    if (e === EXIT) return result;
    result.ok = false;
    result.error = e instanceof Error ? `${e.name === "ScriptError" || e instanceof ScriptError ? "Error" : e.name}: ${e.message}` : String(e);
    opts.onConsole?.("error", result.error);
  }
  return result;
}
