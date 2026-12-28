// File paths as the server gives them: POSIX (`/home/me/One.gp5`) or
// Windows (`C:\Music\One.gp5`, canonical `\\?\C:\Music\One.gp5`, UNC
// `\\server\share\One.gp5` and `\\?\UNC\server\share\One.gp5`).
//
// Requests always send a path back exactly as the server gave it; these
// helpers only split it and show it. A POSIX path (starting with `/`) is
// split on `/` only, since `\` is a valid character in its names; any other
// on both `\` and `/`.

/** `\\?\`, the "verbatim" prefix of a canonical Windows path. */
const VERBATIM = "\\\\?\\";
/** `\\?\UNC\`, the same for a network share. */
const VERBATIM_UNC = "\\\\?\\UNC\\";

/** The roots of Windows paths, longest form first. */
const WINDOWS_ROOT = new RegExp(
  [
    String.raw`^\\\\\?\\UNC\\[^\\/]+[\\/][^\\/]+[\\/]?`, // \\?\UNC\server\share\
    String.raw`^\\\\\?\\[A-Za-z]:(?:[\\/]|$)`, // \\?\C:\
    String.raw`^\\\\\?\\[^\\/]+[\\/]?`, // \\?\Volume{…}\
    String.raw`^\\\\[^\\/?]+[\\/][^\\/]+[\\/]?`, // \\server\share\
    String.raw`^[A-Za-z]:(?:[\\/]|$)`, // C:\
  ].join("|"),
);

function isPosix(path: string): boolean {
  return path.startsWith("/");
}

/** The separator `path` is written with: `\` for a Windows path, else `/`. */
export function separatorOf(path: string): "/" | "\\" {
  return !isPosix(path) && path.includes("\\") ? "\\" : "/";
}

/** A tune of a file holding several (`book.abc#3`): the file and number. */
const TUNE = /(\.abc)#(@?\d+)$/i;

/** `text` with a tune's number set apart: `book.abc #3`. */
function tuneApart(text: string): string {
  return text.replace(TUNE, "$1 #$2");
}

/** `path` as a person reads it: without the `\\?\` prefix of a canonical
 * Windows path (`\\?\UNC\server\share` becomes `\\server\share`). */
export function displayPath(path: string): string {
  if (path.startsWith(VERBATIM_UNC)) return "\\\\" + tuneApart(path.slice(VERBATIM_UNC.length));
  if (path.startsWith(VERBATIM)) return tuneApart(path.slice(VERBATIM.length));
  return tuneApart(path);
}

/** The root of `path` as written ("/", "C:\", "\\?\C:\", "\\server\share\"),
 * "" for a relative path. */
export function pathRoot(path: string): string {
  if (isPosix(path)) return "/";
  return WINDOWS_ROOT.exec(path)?.[0] ?? "";
}

/** The folders, then the file, after the root of `path`. */
export function pathParts(path: string): string[] {
  const rest = path.slice(pathRoot(path).length);
  return rest.split(isPosix(path) ? "/" : /[\\/]/).filter((part) => part.length > 0);
}

/** The last part of `path` ("One.gp5"); the root, shown, for a root. */
export function baseName(path: string): string {
  const parts = pathParts(path);
  const last = parts[parts.length - 1];
  return last === undefined ? displayPath(path) : tuneApart(last);
}

/** The folder holding `path`, written like it (`\\?\` kept, so it can be
 * sent back); the root for a file at the root, "/" for a bare name. */
export function parentDir(path: string): string {
  const root = pathRoot(path);
  const parts = pathParts(path);
  if (parts.length <= 1) return root || "/";
  return root + parts.slice(0, -1).join(separatorOf(path));
}

/** The folder holding `path`, as a person reads it. */
export function shownFolder(path: string): string {
  return displayPath(parentDir(path));
}

/** A root as a breadcrumb shows it: "/", "C:", "\\server\share". */
export function rootLabel(root: string): string {
  if (root === "/" || root === "") return "/";
  return displayPath(root).replace(/[\\/]+$/, "");
}
