// Saving files: exports, extracted tracks, "Download as GP5/GPX/PDF/LilyPond".
//
// In a browser: a download link, clicked. The desktop app's webview can't
// download anything its custom scheme serves (blob links included), so
// there the bytes go to the app's `save_download` command, which writes
// them to the Downloads folder.
//
// Only `clickDownloadLink` needs the DOM — vitest runs the rest on Node.

import { invoke, isTauri } from "@tauri-apps/api/core";

/** The header `save_download` reads the file name from (percent-encoded:
 * header values are ASCII). */
const NAME_HEADER = "X-File-Name";

/** `invoke` as `saveThroughApp` uses it. */
export type Invoker = (
  command: string,
  payload: Uint8Array,
  options: { headers: Record<string, string> },
) => Promise<unknown>;

/** Whether the page runs inside the desktop app. */
export function inDesktopApp(): boolean {
  return isTauri();
}

/** Save `blob` as a file named `filename`. Rejects when the desktop app
 * can't write it. */
export async function saveBlob(blob: Blob, filename: string): Promise<void> {
  if (inDesktopApp()) {
    await saveThroughApp(invoke as Invoker, blob, filename);
  } else {
    clickDownloadLink(blob, filename);
  }
}

/** Send `blob` to the desktop app as the raw request body. Resolves with
 * the path it was saved at. */
export async function saveThroughApp(invoker: Invoker, blob: Blob, filename: string): Promise<string> {
  const bytes = new Uint8Array(await blob.arrayBuffer());
  const saved = await invoker("save_download", bytes, {
    headers: { [NAME_HEADER]: encodeURIComponent(filename) },
  });
  return String(saved);
}

/** The browser's download: a link to the blob, clicked. */
function clickDownloadLink(blob: Blob, filename: string): void {
  const url = URL.createObjectURL(blob);
  const link = document.createElement("a");
  link.href = url;
  link.download = filename;
  document.body.append(link);
  link.click();
  link.remove();
  // Revoking right away can cancel the download in some browsers.
  setTimeout(() => URL.revokeObjectURL(url), 1000);
}

/** Characters no file name may hold (Windows' set, which covers the rest). */
const FORBIDDEN = /[\\/:*?"<>|\u0000-\u001f]/g;

function cleanName(text: string): string {
  return text.replace(FORBIDDEN, " ").replace(/\s+/g, " ").trim().replace(/^\.+|\.+$/g, "").trim();
}

/** `{title} - {track}.{extension}`, or `{title}.{extension}` without a
 * track name; "score" when the title is empty. */
export function trackFileName(title: string, trackName: string, extension: string): string {
  const stem = cleanName(title) || "score";
  const track = cleanName(trackName);
  return track ? `${stem} - ${track}.${extension}` : `${stem}.${extension}`;
}

/** The file name in a `Content-Disposition` header, else `fallback`. */
export function fileNameFromDisposition(header: string | null, fallback: string): string {
  const match = header?.match(/filename="([^"]+)"/);
  return match ? match[1] : fallback;
}

/** The link that downloads a score as `format`: with `tracks` (score track
 * indexes, in that order; none: all of them), and lyrics on other tracks
 * (`target:source` pairs). */
export function downloadUrl(
  scoreId: string,
  format: "gp5" | "gpx" | "pdf" | "ly",
  tracks: readonly number[] = [],
  lyricsFrom = "",
): string {
  const query = new URLSearchParams({ format });
  if (tracks.length > 0) query.set("tracks", tracks.join(","));
  if (lyricsFrom) query.set("lyrics_from", lyricsFrom);
  return `/api/score/${scoreId}/download?${query}`;
}

/** Fetch `url` and save the answer under the name the server gives (else
 * `fallback`). Resolves with `null` once saved, or with the failed
 * response for the caller to read. */
export async function saveFromUrl(
  url: string,
  fallback: string,
  fetcher: typeof fetch = fetch,
  save: (blob: Blob, filename: string) => Promise<void> = saveBlob,
): Promise<Response | null> {
  const res = await fetcher(url);
  if (!res.ok) return res;
  const name = fileNameFromDisposition(res.headers.get("Content-Disposition"), fallback);
  await save(await res.blob(), name);
  return null;
}
