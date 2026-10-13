import init, { ArchiModel } from "./pkg/archimate";
import sampleXml from "../../tests/fixtures/basic.archimate?raw";
import { renderSvg, type RenderView } from "./render";

interface TreeNode {
  id: string;
  name: string;
  kind: string;
  children: TreeNode[];
}

interface Summary {
  name: string;
  version: string | null;
  elements: number;
  relationships: number;
  views: number;
}

const $ = <T extends HTMLElement>(id: string) => document.getElementById(id) as T;
const status = $("status");
const treeEl = $("tree");
const canvas = $("canvas");
const saveBtn = $<HTMLButtonElement>("save");

let model: ArchiModel | null = null;
let fileName = "model.archimate";
let invalid = new Set<string>();

interface Issue {
  relationship_id: string;
  relationship_kind: string;
  source_name: string;
  target_name: string;
  reason: string;
}

const REASON_TEXT: Record<string, string> = {
  "not-allowed": "not allowed between these types",
  "dangling-reference": "points to a missing concept",
  "unknown-type": "unknown type",
  "own-endpoint": "attached to its own endpoint",
  "junction-indirect": "invalid through the junction",
  "junction-mixed-types": "mixed relationship types on a junction",
};

const short = (kind: string) => kind.replace(/Relationship$/, "");

function buildProblems(issues: Issue[]) {
  if (issues.length === 0) return;
  const d = document.createElement("details");
  d.className = "problems";
  d.open = true;
  const s = document.createElement("summary");
  s.textContent = `Problems (${issues.length})`;
  d.appendChild(s);
  for (const i of issues) {
    const div = document.createElement("div");
    div.className = "problem";
    div.textContent = `${short(i.relationship_kind)}: ${i.source_name} → ${i.target_name}`;
    const why = document.createElement("small");
    why.textContent = REASON_TEXT[i.reason] ?? i.reason;
    div.appendChild(why);
    d.appendChild(div);
  }
  treeEl.appendChild(d);
}

function showView(id: string) {
  if (!model) return;
  const view = model.renderView(id) as RenderView;
  canvas.replaceChildren(
    renderSvg(view, (n) => (status.textContent = `${n.element_kind ?? n.kind}: ${n.name}`), invalid),
  );
  treeEl.querySelectorAll(".view").forEach((e) => e.classList.toggle("active", (e as HTMLElement).dataset.id === id));
}

function buildTree(nodes: TreeNode[], parent: HTMLElement, firstView: { id?: string }) {
  for (const n of nodes) {
    if (n.kind === "folder") {
      const d = document.createElement("details");
      d.open = nodes.length < 12;
      const s = document.createElement("summary");
      s.textContent = `${n.name} (${n.children.length})`;
      d.appendChild(s);
      buildTree(n.children, d, firstView);
      parent.appendChild(d);
    } else {
      const div = document.createElement("div");
      div.className = n.kind === "view" ? "item view" : invalid.has(n.id) ? "item invalid" : "item";
      div.textContent = n.name || `(${n.kind})`;
      div.title = n.kind;
      div.dataset.id = n.id;
      if (n.kind === "view") {
        firstView.id ??= n.id;
        div.addEventListener("click", () => showView(n.id));
      }
      parent.appendChild(div);
    }
  }
}

function load(xml: string, name: string) {
  try {
    model?.free();
    model = ArchiModel.fromXml(xml);
  } catch (e) {
    status.textContent = `Could not load ${name}: ${e}`;
    return;
  }
  fileName = name;
  const s = model.summary() as Summary;
  const issues = model.validate() as Issue[];
  invalid = new Set(issues.map((i) => i.relationship_id));
  status.textContent = `${s.name} — ${s.elements} elements, ${s.relationships} relationships, ${s.views} views (format ${s.version ?? "?"})` +
    (issues.length ? ` — ⚠ ${issues.length} invalid relationship${issues.length === 1 ? "" : "s"}` : "");
  treeEl.replaceChildren();
  buildProblems(issues);
  const firstView: { id?: string } = {};
  buildTree(model.tree() as TreeNode[], treeEl, firstView);
  if (firstView.id) showView(firstView.id);
  else canvas.replaceChildren();
  saveBtn.disabled = false;
}

async function main() {
  await init();
  $<HTMLInputElement>("file").addEventListener("change", async (ev) => {
    const file = (ev.target as HTMLInputElement).files?.[0];
    if (file) load(await file.text(), file.name);
  });
  $("sample").addEventListener("click", () => load(sampleXml, "basic.archimate"));
  saveBtn.addEventListener("click", () => {
    if (!model) return;
    const blob = new Blob([model.toXml()], { type: "application/xml" });
    const a = document.createElement("a");
    a.href = URL.createObjectURL(blob);
    a.download = fileName;
    a.click();
    URL.revokeObjectURL(a.href);
  });
  status.textContent = "Ready.";
}

main();
