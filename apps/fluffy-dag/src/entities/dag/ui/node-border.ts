import type { CSSProperties } from "react";
import type { NodeBorder } from "../model/document";

export function nodeBorder(border?: NodeBorder): CSSProperties | undefined {
  if (border) return { borderWidth: border.width, borderStyle: border.style };
}
