// Registry of element figures and Archi's default colours.

import { business } from "./business";
import { other } from "./other";
import { rect } from "./shapes";
import { technology } from "./technology";
import type { Figure } from "./types";

export type { Box, Colors, Figure } from "./types";
export { darker, derivedLine } from "./shapes";

export const FIGURES: Record<string, Figure> = { ...business, ...technology, ...other };

/** Fallback: plain rectangle, no icon. */
export const DEFAULT_FIGURE: Figure = { body0: rect };

export function figureFor(kind: string): Figure {
  return FIGURES[kind] ?? DEFAULT_FIGURE;
}

// `AbstractArchimateElementUIProvider` and friends (knowledge/archi-internals/rendering.md §3.1).
const LAYER: [string, string[]][] = [
  ["#f5deaa", ["Resource", "Capability", "ValueStream", "CourseOfAction"]],
  [
    "#ffffb5",
    [
      "BusinessActor",
      "BusinessRole",
      "BusinessCollaboration",
      "BusinessInterface",
      "BusinessProcess",
      "BusinessFunction",
      "BusinessInteraction",
      "BusinessEvent",
      "BusinessService",
      "BusinessObject",
      "Contract",
      "Representation",
      "Product",
    ],
  ],
  [
    "#b5ffff",
    [
      "ApplicationComponent",
      "ApplicationCollaboration",
      "ApplicationInterface",
      "ApplicationFunction",
      "ApplicationInteraction",
      "ApplicationProcess",
      "ApplicationEvent",
      "ApplicationService",
      "DataObject",
    ],
  ],
  [
    "#c9e7b7",
    [
      "Node",
      "Device",
      "SystemSoftware",
      "TechnologyCollaboration",
      "TechnologyInterface",
      "Path",
      "CommunicationNetwork",
      "TechnologyFunction",
      "TechnologyProcess",
      "TechnologyInteraction",
      "TechnologyEvent",
      "TechnologyService",
      "Artifact",
      "Equipment",
      "Facility",
      "DistributionNetwork",
      "Material",
    ],
  ],
  ["#ccccff", ["Stakeholder", "Driver", "Assessment", "Goal", "Outcome", "Principle", "Requirement", "Constraint", "Meaning", "Value"]],
  ["#ffe0e0", ["WorkPackage", "Deliverable", "ImplementationEvent", "Plateau", "Gap"]],
  ["#edcfe2", ["Location"]],
  ["#ffffff", ["Grouping"]],
  ["#000000", ["Junction"]],
];

const FILL = new Map(LAYER.flatMap(([color, kinds]) => kinds.map((k) => [k, color] as const)));

export function defaultFill(kind: string | null, objectKind: string): string {
  if (objectKind === "Group") return "#d2d7d7";
  if (objectKind === "DiagramModelReference") return "#dcebeb";
  return (kind && FILL.get(kind)) ?? "#ffffff";
}
