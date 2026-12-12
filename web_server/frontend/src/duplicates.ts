// Library-wide duplicates (Library › ⧉ Duplicates): the answer of
// `GET /api/duplicates/library` and the texts the panel shows for it.
// Files are grouped by song; in a song, files with the same notation form a
// cluster, and clusters relate when they share tracks or have alike notes.
//
// Pure functions only — no DOM — so they can be unit tested with vitest.
// `main.ts` renders them.

import { t } from "./i18n";
import { formatCount } from "./search";

/** The "similar notes" threshold the panel starts with. */
export const DEFAULT_SIMILARITY = 0.85;
/** The lowest threshold the slider offers. */
export const MIN_SIMILARITY = 0.5;
/** Groups a page holds. */
export const DUPLICATES_PAGE = 50;

export interface DuplicateCopy {
  path: string;
  name: string;
  format: string;
  size: number;
  title: string;
  artist: string | null;
  author: string | null;
  tab_writer: string | null;
  notes_text: string | null;
  /** The position in its cluster of an earlier file with the same bytes. */
  same_bytes_as: number | null;
  /** Against the cluster's first file. */
  track_order_differs: boolean;
  mixer_differs: boolean;
  /** Its tracks with something written, in its order. */
  tracks: string[];
}

export interface NotationCluster {
  tracks: number;
  files: DuplicateCopy[];
}

export type RelationKind = "contains" | "shares" | "similar";

export interface ClusterRelation {
  /** Positions in the group's clusters. */
  from: number;
  to: number;
  kind: RelationKind;
  shared: number;
  of: number;
  timeline_same: boolean;
  similarity: number | null;
  differing: string[];
}

export interface DuplicateGroup {
  title: string;
  artist: string | null;
  clusters: NotationCluster[];
  relations: ClusterRelation[];
  other_versions: number;
}

export interface LibraryDuplicates {
  total: number;
  not_hashed: number;
  groups: DuplicateGroup[];
}

export interface DuplicatesQuery {
  text: string;
  threshold: number;
  offset: number;
}

/** The last segment of a `/` or `\` separated path. */
export function baseName(path: string): string {
  return path.split(/[/\\]/).pop() || path;
}

/** Everything before the last segment; `/` for a file at the root. */
export function parentDir(path: string): string {
  const cut = Math.max(path.lastIndexOf("/"), path.lastIndexOf("\\"));
  return cut > 0 ? path.slice(0, cut) : "/";
}

/** The request for a page of `query`. */
export function duplicatesUrl(query: DuplicatesQuery): string {
  const params = new URLSearchParams();
  const text = query.text.trim();
  if (text) params.set("q", text);
  params.set("threshold", String(query.threshold));
  if (query.offset > 0) params.set("offset", String(query.offset));
  params.set("limit", String(DUPLICATES_PAGE));
  return `/api/duplicates/library?${params}`;
}

/** "85%", or "Off" at 1 (no notes compared). */
export function thresholdText(threshold: number): string {
  return threshold >= 1 ? t("dup.similar.off") : `${Math.round(threshold * 100)}%`;
}

/** A cluster's letter: A–Z, then AA, AB… */
export function clusterLabel(index: number): string {
  const letter = String.fromCharCode(65 + (index % 26));
  return index < 26 ? letter : clusterLabel(Math.floor(index / 26) - 1) + letter;
}

/** "2 notations · 5 files · + 1 other version". */
export function groupSummary(group: DuplicateGroup): string {
  const files = group.clusters.reduce((sum, cluster) => sum + cluster.files.length, 0);
  const parts = [
    t("dup.notations", { count: group.clusters.length }),
    t("dup.files", { count: files }),
  ];
  if (group.other_versions > 0) parts.push(t("dup.otherVersions", { count: group.other_versions }));
  return parts.join(" · ");
}

/** "Notation A · 4 tracks". */
export function clusterHeading(index: number, cluster: NotationCluster): string {
  return `${t("dup.cluster", { label: clusterLabel(index) })} · ${t("dup.tracks", { count: cluster.tracks })}`;
}

/** What tells a copy from its cluster's first file. */
export function copyFlags(copy: DuplicateCopy, cluster: NotationCluster): string[] {
  const flags: string[] = [];
  const same = copy.same_bytes_as === null ? undefined : cluster.files[copy.same_bytes_as];
  if (same) {
    flags.push(
      same.name === copy.name
        ? t("dup.sameFileIn", { folder: shortFolder(same.path) })
        : t("dup.sameFile", { name: same.name }),
    );
  }
  if (copy.track_order_differs) flags.push(t("dup.trackOrder"));
  if (copy.mixer_differs) flags.push(t("dup.mixer"));
  return flags;
}

/** The last two folders of a file's path: "Classic/Williams". */
export function shortFolder(path: string): string {
  const folders = parentDir(path).split(/[/\\]/).filter(Boolean);
  return folders.slice(-2).join("/") || "/";
}

/** "GP5 · 12 KB". */
export function copyFormat(copy: DuplicateCopy): string {
  return `${copy.format.toUpperCase()} · ${formatSize(copy.size)}`;
}

/** "12 KB", "1.4 MB". */
export function formatSize(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${Math.round(bytes / 1024)} KB`;
  return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
}

/** Who a copy names: its tab writer and author, when it gives them. */
export function copyCredits(copy: DuplicateCopy): string {
  const parts: string[] = [];
  if (copy.tab_writer?.trim()) parts.push(t("dup.tabWriter", { name: copy.tab_writer.trim() }));
  if (copy.author?.trim()) parts.push(t("dup.author", { name: copy.author.trim() }));
  return parts.join(" · ");
}

/** A copy's notice and comments on one line, cut to `max` characters. */
export function notesLine(copy: DuplicateCopy, max = 160): string {
  const line = (copy.notes_text ?? "").replace(/\s+/g, " ").trim();
  return line.length > max ? `${line.slice(0, max - 1)}…` : line;
}

/** "A contains B: 1 of 4 tracks · tempo… differ · differ: Bass". */
export function relationText(relation: ClusterRelation): string {
  const from = clusterLabel(relation.from);
  const to = clusterLabel(relation.to);
  const parts = [mainRelationText(relation, from, to)];
  if (!relation.timeline_same) parts.push(t("dup.timelineDiffers"));
  if (relation.differing.length > 0) parts.push(t("dup.differing", { names: relation.differing.join(", ") }));
  return parts.join(" · ");
}

function mainRelationText(relation: ClusterRelation, from: string, to: string): string {
  const { shared, of } = relation;
  switch (relation.kind) {
    case "contains":
      return t("dup.contains", { from, to, shared, of });
    case "shares":
      return t("dup.shares", { from, to, shared, of });
    case "similar":
      return t("dup.similarNotes", { from, to, percent: `${Math.round((relation.similarity ?? 0) * 100)}%` });
  }
}

/** "248 songs with duplicates", or that none were found. */
export function totalText(data: LibraryDuplicates): string {
  return data.total === 0 ? t("dup.none") : t("dup.groups", { count: data.total });
}

/** That `count` files weren't compared yet; "" when all were. */
export function notHashedText(count: number): string {
  return count > 0 ? t("dup.notHashed", { count }) : "";
}

/** "Show more (50 of 248)". */
export function moreText(shown: number, total: number): string {
  return t("dup.more", { shown: formatCount(shown), total: formatCount(total) });
}
