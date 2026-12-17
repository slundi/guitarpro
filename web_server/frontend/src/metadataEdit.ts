// Editing score metadata in the files (Roadmap-web Part 15): the files read
// from the server merged into one form ("(mixed)" where they differ), the
// fields the user touched, the save request, and what a dry run says will
// change. DOM-free; the dialog is metadataDialog.ts.

import { baseName, displayPath, pathParts, pathRoot, separatorOf } from "./paths";

export type MetadataField =
  | "title"
  | "subtitle"
  | "artist"
  | "album"
  | "music"
  | "words"
  | "copyright"
  | "tabber"
  | "instructions"
  | "notice";

export type PatchFormat = "gp3" | "gp4" | "gp5" | "gpx" | "gp" | "mscz";

/** Display order (the server's). */
export const FIELD_ORDER: readonly MetadataField[] = [
  "title",
  "subtitle",
  "artist",
  "album",
  "music",
  "words",
  "copyright",
  "tabber",
  "instructions",
  "notice",
];

/** Artist, album and title: what MusicBrainz names (and what renames). */
export const NAME_FIELDS: readonly MetadataField[] = ["artist", "album", "title"];

/** The rename pattern the server uses until one is set. */
export const DEFAULT_RENAME_PATTERN = "{artist} - {title}";

/** The longest value the server takes (each format has smaller limits). */
export const MAX_VALUE_CHARS = 2000;

/** The most files one request reads or saves (the server's limit). */
export const MAX_FILES = 2000;

export type MetadataValues = Partial<Record<MetadataField, string>>;

export interface FileMetadata {
  format: PatchFormat;
  fields: MetadataField[];
  values: MetadataValues;
  stamp: string;
}

export type FailureKind =
  | "not_found"
  | "outside_root"
  | "not_a_score"
  | "conflict"
  | "cannot_store"
  | "malformed"
  | "check_failed"
  | "io";

export interface FileFailure {
  kind: FailureKind;
  detail: string;
}

export interface MusicBrainzNames {
  artist?: string | null;
  album?: string | null;
  title?: string | null;
}

export interface ReadItem {
  path: string;
  metadata?: FileMetadata;
  musicbrainz?: MusicBrainzNames;
  error?: FileFailure;
}

export type SaveStatus = "saved" | "unchanged" | "failed";

/** A file moved (or that would be) with a saved one. */
export interface MovedPath {
  path: string;
  new_path: string;
}

export interface SaveItem {
  path: string;
  status: SaveStatus;
  new_path?: string;
  skipped?: MetadataField[];
  metadata?: FileMetadata;
  error?: FileFailure;
  warnings?: string[];
  /** Moved to its place: its files named like it, moved with it. */
  companions?: MovedPath[];
  /** Moved to its place: its artist's files that left the orphan folder. */
  also_moved?: MovedPath[];
  /** Folders its move emptied, removed. */
  removed_folders?: string[];
}

export interface SaveRequest {
  paths: string[];
  set: MetadataValues;
  rename: boolean;
  stamps: Record<string, string>;
  musicbrainz_names: boolean;
  dry_run: boolean;
  move_to_place: boolean;
}

/** One field of the form. */
export interface FieldState {
  field: MetadataField;
  /** The value every file holds; "" when `mixed`. */
  value: string;
  /** The files hold different values. */
  mixed: boolean;
  /** How many of the files' formats can't store it. */
  missingIn: number;
}

/** The form for a set of files. */
export interface EditModel {
  /** The files that could be read, in order. */
  files: Array<{ path: string; metadata: FileMetadata; musicbrainz: MusicBrainzNames | null }>;
  /** Those that couldn't, and why. */
  failed: Array<{ path: string; error: FileFailure }>;
  /** The fields at least one file can store, in display order. */
  fields: FieldState[];
  /** Every readable file is GP3/GP4: the music field is "words & music". */
  wordsAndMusic: boolean;
  /** Some (not all) are GP3/GP4: their music field holds the words too. */
  someWordsAndMusic: boolean;
}

const LEGACY_WORDS_AND_MUSIC: readonly PatchFormat[] = ["gp3", "gp4"];

/** The files read merged into one form. */
export function buildModel(items: ReadItem[]): EditModel {
  const files: EditModel["files"] = [];
  const failed: EditModel["failed"] = [];
  for (const item of items) {
    if (item.metadata) files.push({ path: item.path, metadata: item.metadata, musicbrainz: item.musicbrainz ?? null });
    else failed.push({ path: item.path, error: item.error ?? { kind: "malformed", detail: "No metadata" } });
  }
  const fields: FieldState[] = [];
  for (const field of FIELD_ORDER) {
    const holders = files.filter((file) => file.metadata.fields.includes(field));
    if (holders.length === 0) continue;
    const values = new Set(holders.map((file) => file.metadata.values[field] ?? ""));
    const mixed = values.size > 1;
    fields.push({
      field,
      value: mixed ? "" : [...values][0] ?? "",
      mixed,
      missingIn: files.length - holders.length,
    });
  }
  const legacy = files.filter((file) => LEGACY_WORDS_AND_MUSIC.includes(file.metadata.format)).length;
  return {
    files,
    failed,
    fields,
    wordsAndMusic: files.length > 0 && legacy === files.length,
    someWordsAndMusic: legacy > 0 && legacy < files.length,
  };
}

/** A line break or other control character: refused in one-line fields. */
export function isMultiline(field: MetadataField): boolean {
  return field === "notice";
}

/** What the user typed, as the server will store it (trimmed; the notice
 * keeps its line breaks, `\n` only). */
export function cleanValue(field: MetadataField, value: string): string {
  return isMultiline(field) ? value.replace(/\r\n/g, "\n").trim() : value.trim();
}

/** Why `value` can't be saved in `field`; `null` when it can. */
export function valueProblem(field: MetadataField, value: string): "tooLong" | "lineBreak" | null {
  if ([...value].length > MAX_VALUE_CHARS) return "tooLong";
  // eslint-disable-next-line no-control-regex
  if (!isMultiline(field) && /[\u0000-\u001f\u007f]/.test(value)) return "lineBreak";
  return null;
}

/** The fields to write: those touched whose value differs from what every
 * file holds (a touched "(mixed)" field is written, even empty). */
export function changedValues(
  model: EditModel,
  edits: ReadonlyMap<MetadataField, string>,
): MetadataValues {
  const set: MetadataValues = {};
  for (const state of model.fields) {
    const typed = edits.get(state.field);
    if (typed === undefined) continue;
    const value = cleanValue(state.field, typed);
    if (!state.mixed && value === cleanValue(state.field, state.value)) continue;
    set[state.field] = value;
  }
  return set;
}

/** Whether a save would ask for anything. */
export function hasChanges(set: MetadataValues, rename: boolean, musicbrainzNames: boolean, moveToPlace = false): boolean {
  return Object.keys(set).length > 0 || rename || musicbrainzNames || moveToPlace;
}

/** The save (or its dry run) of the model's readable files. Moving to its
 * place names the file: no rename with it. */
export function buildSaveRequest(
  model: EditModel,
  set: MetadataValues,
  options: { rename: boolean; musicbrainzNames: boolean; dryRun: boolean; moveToPlace?: boolean },
): SaveRequest {
  const moveToPlace = options.moveToPlace === true;
  // With MusicBrainz names, each file's own replace the typed ones.
  const values: MetadataValues = { ...set };
  if (options.musicbrainzNames) for (const field of NAME_FIELDS) delete values[field];
  return {
    paths: model.files.map((file) => file.path),
    set: values,
    rename: options.rename && !moveToPlace,
    stamps: Object.fromEntries(model.files.map((file) => [file.path, file.metadata.stamp])),
    musicbrainz_names: options.musicbrainzNames,
    dry_run: options.dryRun,
    move_to_place: moveToPlace,
  };
}

/** The MusicBrainz names of a file as the form's values (those it has). */
export function musicBrainzValues(names: MusicBrainzNames | null): MetadataValues {
  const values: MetadataValues = {};
  if (!names) return values;
  for (const field of NAME_FIELDS) {
    const value = names[field as keyof MusicBrainzNames]?.trim();
    if (value) values[field] = value;
  }
  return values;
}

/** How many of the model's files have a sure MusicBrainz match. */
export function matchedCount(model: EditModel): number {
  return model.files.filter((file) => Object.keys(musicBrainzValues(file.musicbrainz)).length > 0).length;
}

/** One change a save makes to a file. */
export interface FieldChange {
  field: MetadataField;
  from: string;
  to: string;
}

/** What a (dry run of a) save changes in one file. */
export interface FileChange {
  path: string;
  /** The file's name now. */
  name: string;
  /** Its new name when renamed; with the folders that change when moved. */
  newName: string | null;
  changes: FieldChange[];
  skipped: MetadataField[];
  warnings: string[];
  /** Files moved with it: named like it, and its artist's orphans. */
  companions: MovedPath[];
  alsoMoved: MovedPath[];
}

/** The last part of a path. */
export function fileName(path: string): string {
  return baseName(path);
}

/** Where `to` is, from the folder it shares with `from`: the file name
 * when only that changes ("One.gp5"), else the folders that change too
 * ("M/Metallica/One.gp5" for "/lib/pack/a.gp5" → "/lib/M/Metallica/One.gp5";
 * `\` between them on Windows). A different drive shows the whole path. */
export function movedName(from: string, to: string): string {
  const fromParts = [displayPath(pathRoot(from)), ...pathParts(from)];
  const toParts = [displayPath(pathRoot(to)), ...pathParts(to)];
  let shared = 0;
  // Folders only: the file name is always shown.
  while (shared < fromParts.length - 1 && shared < toParts.length - 1 && fromParts[shared] === toParts[shared]) shared += 1;
  if (shared === 0) return displayPath(to);
  return toParts.slice(shared).join(separatorOf(to));
}

/** Per file, what the save changed (or would): the values that differ from
 * the model's, and the new name; files left as they were are counted. */
export function summarizeSave(
  model: EditModel,
  items: SaveItem[],
): { changed: FileChange[]; unchanged: number; failed: Array<{ path: string; error: FileFailure }> } {
  const before = new Map(model.files.map((file) => [file.path, file.metadata.values]));
  const changed: FileChange[] = [];
  const failed: Array<{ path: string; error: FileFailure }> = [];
  let unchanged = 0;
  for (const item of items) {
    if (item.status === "failed") {
      failed.push({ path: item.path, error: item.error ?? { kind: "io", detail: "" } });
      continue;
    }
    if (item.status === "unchanged") {
      unchanged += 1;
      continue;
    }
    const old = before.get(item.path) ?? {};
    const now = item.metadata?.values ?? {};
    const changes = FIELD_ORDER.filter((field) => (old[field] ?? "") !== (now[field] ?? "")).map((field) => ({
      field,
      from: old[field] ?? "",
      to: now[field] ?? "",
    }));
    changed.push({
      path: item.path,
      name: fileName(item.path),
      newName: item.new_path ? movedName(item.path, item.new_path) : null,
      changes,
      skipped: item.skipped ?? [],
      warnings: item.warnings ?? [],
      companions: item.companions ?? [],
      alsoMoved: item.also_moved ?? [],
    });
  }
  return { changed, unchanged, failed };
}
