// Where the editor's rows and lines are drawn. alphaTab gives one box per
// drawn staff and bar, from its top line to its bottom line; a line or a
// string is found from it.
//
// Pure functions: the boxes come in as plain numbers.

import type { Row, RowKind } from "./editCursor";

export interface Box {
  x: number;
  y: number;
  w: number;
  h: number;
}

/** A drawn staff: `lines` of them spread over the box's height. */
export interface RowBox {
  row: Row;
  box: Box;
  /** Lines of the staff (5) or strings of the tab. */
  lines: number;
}

/** Half spaces a standard staff is clicked past its lines (4 ledger lines). */
const LEDGER_REACH = 8;
/** Line spacing of a one-line staff, which has no height to measure. */
const FALLBACK_SPACING = 9;

/** Which of a staff's drawn boxes, top to bottom, is which: alphaTab draws
 * slash, standard, numbered and tab, in that order (`null`: not edited). */
export function rowOrder(shown: { slash: boolean; score: boolean; numbered: boolean; tab: boolean }): (RowKind | null)[] {
  const order: (RowKind | null)[] = [];
  if (shown.slash) order.push(null);
  if (shown.score) order.push("score");
  if (shown.numbered) order.push(null);
  if (shown.tab) order.push("tab");
  return order;
}

/** The distance between two lines or strings. */
export function spacingOf(row: RowBox): number {
  return row.lines > 1 && row.box.h > 0 ? row.box.h / (row.lines - 1) : FALLBACK_SPACING;
}

export function lineY(row: RowBox, line: number): number {
  const spacing = spacingOf(row);
  return row.row.kind === "tab"
    ? row.box.y + (row.lines - line) * spacing
    : row.box.y + row.box.h - (line * spacing) / 2;
}

export function lineAt(row: RowBox, y: number): number {
  const spacing = spacingOf(row);
  if (row.row.kind === "tab") {
    return Math.max(1, Math.min(row.lines, Math.round(row.lines - (y - row.box.y) / spacing)));
  }
  const step = Math.round((row.box.y + row.box.h - y) / (spacing / 2));
  return Math.max(-LEDGER_REACH, Math.min(2 * (row.lines - 1) + LEDGER_REACH, step));
}

/** The row a point belongs to: the nearest one. */
export function rowAt(rows: readonly RowBox[], y: number): RowBox | null {
  const away = (row: RowBox): number => Math.max(row.box.y - y, y - (row.box.y + row.box.h), 0);
  return rows.reduce<RowBox | null>((best, row) => (best === null || away(row) < away(best) ? row : best), null);
}

/** The cursor's rectangle on `line`, around `centerX`. */
export function cursorBox(row: RowBox, line: number, centerX: number): Box {
  const spacing = spacingOf(row);
  const width = spacing * 1.3;
  const height = row.row.kind === "tab" ? spacing : spacing * 1.1;
  return { x: centerX - width / 2, y: lineY(row, line) - height / 2, w: width, h: height };
}
