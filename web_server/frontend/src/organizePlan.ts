// The organizer's plan (Roadmap-web 16.2): `POST /api/organize/plan`'s answer,
// grouped for the modal (will move, clashes, guessed names, can't place),
// the files the user left ticked, and the folder tree they'd make.
//
// Pure functions only — no DOM — so they can be unit tested with vitest.
// `organizeDialog.ts` renders them.

export type PlanStatus = "move" | "clash" | "cannot_place";
export type NameSource = "musicbrainz" | "file" | "file_name" | "folder";

export interface PlanNames {
  artist: string | null;
  album: string | null;
  title: string | null;
  year: number | null;
}

export interface CompanionMove {
  path: string;
  new_path: string;
}

export interface PlanItem {
  path: string;
  new_path?: string;
  status: PlanStatus;
  names: PlanNames;
  sources: { artist?: NameSource; title?: NameSource };
  orphan: boolean;
  outside_scope?: boolean;
  long_path?: boolean;
  companions?: CompanionMove[];
  stamp: string;
}

export interface PlanCounts {
  moves: number;
  clashes: number;
  in_place: number;
  cannot_place: number;
  guessed: number;
  orphans: number;
  companions: number;
  left_behind: number;
  long_paths: number;
}

export interface OrganizePlan {
  root: string;
  scope: string;
  layout: string;
  orphan_folder: string;
  move_companions: boolean;
  items: PlanItem[];
  left_behind: string[];
  counts: PlanCounts;
  library_counted: boolean;
}

/** The organizer's settings, as `POST /api/settings` takes them. */
export interface OrganizeSettings {
  layout_pattern: string;
  orphan_folder: string;
  move_companions: boolean;
}

export const DEFAULT_LAYOUT = "{letter}/{artist}/{title}";
export const LAYOUT_TOKENS = ["letter", "artist", "album", "title", "year", "format"] as const;

/** The groups of the list, in the order shown. */
export type GroupKind = "move" | "clash" | "guessed" | "cannot_place";
export const GROUP_ORDER: readonly GroupKind[] = ["move", "clash", "guessed", "cannot_place"];

/** A guessed name is a name read from the file or folder name. */
export function isGuess(source: NameSource | undefined): boolean {
  return source === "file_name" || source === "folder";
}

export function isGuessed(item: PlanItem): boolean {
  return isGuess(item.sources.artist) || isGuess(item.sources.title);
}

/** The group an item is listed in: can't place first, then guessed names
 * (to check before moving), then clashes. */
export function groupOf(item: PlanItem): GroupKind {
  if (item.status === "cannot_place") return "cannot_place";
  if (isGuessed(item)) return "guessed";
  if (item.status === "clash") return "clash";
  return "move";
}

export interface PlanGroup {
  kind: GroupKind;
  items: PlanItem[];
}

/** The non-empty groups, in [`GROUP_ORDER`]. */
export function groupItems(items: readonly PlanItem[]): PlanGroup[] {
  const byKind = new Map<GroupKind, PlanItem[]>();
  for (const item of items) {
    const kind = groupOf(item);
    const list = byKind.get(kind) ?? [];
    list.push(item);
    byKind.set(kind, list);
  }
  return GROUP_ORDER.filter((kind) => byKind.has(kind)).map((kind) => ({ kind, items: byKind.get(kind) ?? [] }));
}

/** Whether an item can be ticked (one that can't be placed stays anyway). */
export function movable(item: PlanItem): boolean {
  return item.status !== "cannot_place" && item.new_path !== undefined;
}

/** Every movable file, ticked (a new plan starts with all of them). */
export function allMovable(items: readonly PlanItem[]): Set<string> {
  return new Set(items.filter(movable).map((item) => item.path));
}

/** A new plan keeps what the user unticked; files new to it are ticked. */
export function carryChoice(
  previous: readonly PlanItem[],
  chosen: ReadonlySet<string>,
  next: readonly PlanItem[],
): Set<string> {
  const known = new Set(previous.map((item) => item.path));
  return new Set(next.filter(movable).filter((item) => !known.has(item.path) || chosen.has(item.path)).map((item) => item.path));
}

/** What "Move" would move: ticked scores and their companions. */
export function chosenCounts(items: readonly PlanItem[], chosen: ReadonlySet<string>): { scores: number; companions: number } {
  let scores = 0;
  let companions = 0;
  for (const item of items) {
    if (!movable(item) || !chosen.has(item.path)) continue;
    scores += 1;
    companions += item.companions?.length ?? 0;
  }
  return { scores, companions };
}

/** `path` under `base`, without it ("Metallica/One.gp5"); `path` itself
 * when it isn't under `base`. Both `/` and `\` separate. */
export function relativeTo(base: string, path: string): string {
  const trimmed = base.replace(/[\\/]+$/, "");
  if (trimmed.length === 0) return path.replace(/^[\\/]+/, "");
  if (path === trimmed) return "";
  const next = path.charAt(trimmed.length);
  if (path.startsWith(trimmed) && (next === "/" || next === "\\")) return path.slice(trimmed.length + 1);
  return path;
}

/** The last part of a path. */
export function baseName(path: string): string {
  const parts = path.split(/[\\/]/);
  return parts[parts.length - 1] ?? path;
}

/** A file of the tree: where it comes from. */
export interface TreeFile {
  name: string;
  /** Its path now. */
  from: string;
  /** The score it belongs to (itself, or the score a companion follows). */
  score: string;
  companion: boolean;
}

export interface TreeFolder {
  name: string;
  folders: TreeFolder[];
  files: TreeFile[];
  /** Files in it and below. */
  count: number;
}

/** The folders the movable files would make under the root (sorted, folders
 * before files). */
export function buildTree(plan: Pick<OrganizePlan, "root" | "items">): TreeFolder {
  const top: TreeFolder = { name: "", folders: [], files: [], count: 0 };
  const add = (newPath: string, file: Omit<TreeFile, "name">): void => {
    const parts = relativeTo(plan.root, newPath).split(/[\\/]/).filter((part) => part.length > 0);
    const name = parts.pop();
    if (name === undefined) return;
    let folder = top;
    folder.count += 1;
    for (const part of parts) {
      let next = folder.folders.find((candidate) => candidate.name === part);
      if (!next) {
        next = { name: part, folders: [], files: [], count: 0 };
        folder.folders.push(next);
      }
      next.count += 1;
      folder = next;
    }
    folder.files.push({ name, ...file });
  };
  for (const item of plan.items) {
    if (!movable(item) || item.new_path === undefined) continue;
    add(item.new_path, { from: item.path, score: item.path, companion: false });
    for (const companion of item.companions ?? []) {
      add(companion.new_path, { from: companion.path, score: item.path, companion: true });
    }
  }
  const sort = (folder: TreeFolder): void => {
    folder.folders.sort((left, right) => left.name.localeCompare(right.name));
    folder.files.sort((left, right) => left.name.localeCompare(right.name));
    folder.folders.forEach(sort);
  };
  sort(top);
  return top;
}

/** The settings a plan was made with. */
export function settingsOf(plan: OrganizePlan): OrganizeSettings {
  return { layout_pattern: plan.layout, orphan_folder: plan.orphan_folder, move_companions: plan.move_companions };
}

/** Only the settings that differ from `current` (what to send). */
export function changedSettings(current: OrganizeSettings, wanted: OrganizeSettings): Partial<OrganizeSettings> {
  const changed: Partial<OrganizeSettings> = {};
  const layout = wanted.layout_pattern.trim();
  const orphan = wanted.orphan_folder.trim();
  if (layout !== current.layout_pattern) changed.layout_pattern = layout;
  if (orphan !== current.orphan_folder) changed.orphan_folder = orphan;
  if (wanted.move_companions !== current.move_companions) changed.move_companions = wanted.move_companions;
  return changed;
}
