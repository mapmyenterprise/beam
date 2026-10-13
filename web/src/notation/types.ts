// Contract for element figures, mirroring Archi's figure classes
// (sources/archi/com.archimatetool.editor/src/com/archimatetool/editor/diagram/figures/elements/*Figure.java).
// Every function returns SVG markup (a string of elements) in view coordinates.

/** Figure bounds in view coordinates (absolute). */
export interface Box {
  x: number;
  y: number;
  width: number;
  height: number;
}

export interface Colors {
  /** Fill colour (attribute or Archi's per-layer default). */
  fill: string;
  /** Outline colour (Archi derives it: fill × 0.7). */
  line: string;
  /** `ColorFactory.getDarkerColor(fill)`: fill × 0.9, for secondary faces (nubs, box sides, tabs). */
  darker: string;
  /** Icon colour (Archi default black). */
  icon: string;
}

export interface Figure {
  /** Figure type 0 body: the (rounded) rectangle / octagon, without the corner icon. */
  body0: (b: Box, c: Colors) => string;
  /** Figure type 0 corner icon: Archi's `IIconDelegate.drawIcon` at `getIconOrigin()`. */
  icon?: (b: Box, c: Colors) => string;
  /** Figure type 1: the full ArchiMate notation shape. Omitted = draw type 0 instead. */
  body1?: (b: Box, c: Colors) => string;
  /**
   * Type 1 text area, if the shape narrows it (Archi `calculateTextControlBounds` overrides,
   * e.g. Node's 3-D box: top + EDGE_SIZE). Omitted = the whole box.
   */
  text1?: (b: Box) => Box;
  /** Archi `getIconOffset()` for type 0 (text inset next to the icon). Default 20. */
  iconOffset?: number;
}
