// MusicBrainz metadata (docs/Roadmap-musicbrainz.md): what the server's
// database holds, shown in Settings.
//
// Pure functions only — no DOM, no fetch — so they can be unit tested with
// vitest. `main.ts` renders them.

import { formatCount, formatTimestamp } from "./search";

/** `GET /api/musicbrainz/status`. */
export interface MusicBrainzStatus {
  /** `false` with `--no-musicbrainz` (or no database): the counts are 0. */
  enabled: boolean;
  artists: number;
  albums: number;
  songs: number;
  /** Score files under the root with a match… */
  files_matched: number;
  /** …of which automatic and below the confidence shown as fact. */
  unsure: number;
  /** Files waiting for the crawler. */
  queued: number;
  /** The dump imported last. */
  dump: { folder: string; imported_at: number | null } | null;
}

function counted(count: number, word: string): string {
  return `${formatCount(count)} ${word}${count === 1 ? "" : "s"}`;
}

/** The Settings line: "12 artists · 30 albums · 120 songs · 80 files matched (5 unsure) · …". */
export function formatMusicBrainzStatus(status: MusicBrainzStatus): string {
  if (!status.enabled) return "Disabled on this server (--no-musicbrainz)";
  const empty = status.artists + status.albums + status.songs + status.files_matched + status.queued === 0;
  if (empty && !status.dump) return "Nothing looked up yet";
  const parts = [
    counted(status.artists, "artist"),
    counted(status.albums, "album"),
    counted(status.songs, "song"),
    `${counted(status.files_matched, "file")} matched` + (status.unsure > 0 ? ` (${formatCount(status.unsure)} unsure)` : ""),
  ];
  if (status.queued > 0) parts.push(`${formatCount(status.queued)} queued`);
  if (status.dump) {
    const when = status.dump.imported_at === null ? "" : `, imported ${formatTimestamp(status.dump.imported_at / 1000)}`;
    parts.push(`dump ${status.dump.folder}${when}`);
  } else {
    parts.push("no dump imported");
  }
  return parts.join(" · ");
}
