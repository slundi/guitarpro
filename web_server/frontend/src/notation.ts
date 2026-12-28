/** Scores without a tab: ABC notation, which the server gives the viewer as
 * a GPX file marked in its instructions. */

/** As the server writes it (`NOTATION_ONLY_MARKER`). */
export const NOTATION_ONLY_MARKER = "guitar-io:notation-only";

/** Whether only the standard notation of this score is to be drawn. */
export function isNotationOnly(score: { instructions: string } | null | undefined): boolean {
  return score?.instructions === NOTATION_ONLY_MARKER;
}

/** Whether the file at `path` is one the server reads but never writes. */
export function isReadOnlyFile(path: string): boolean {
  // A file of several names each tune `book.abc#3`.
  return /\.abc(#@?\d+)?$/i.test(path);
}
