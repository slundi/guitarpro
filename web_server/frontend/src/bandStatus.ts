// Where files stand in each band (Part 21.3), set in a small panel opened
// by the score bar's 👥 or a selection's "Bands…". A file given a status
// becomes a song of the band.

import {
  type Band,
  type BandSong,
  type SongStatus,
  type StatusChoice,
  SONG_STATUSES,
  sharedStatus,
  statusCounts,
} from "./bands";
import { type BandStore } from "./bandsView";
import { element } from "./domKit";
import { t } from "./i18n";
import { baseName } from "./paths";
import { closePopover, openPopover } from "./popover";

interface StatusSet {
  changed: number;
  skipped: number;
}

export function statusLabel(status: StatusChoice): string {
  return t(`bands.status.${status}`);
}

/** The statuses to pick from; the one a song has is `value`. */
export function statusSelect(band: Band, value: SongStatus, pick: (status: SongStatus) => void): HTMLSelectElement {
  const select = element("select", "setup-select band-status");
  const label = t("bands.status.of", { band: band.name });
  select.title = label;
  select.setAttribute("aria-label", label);
  for (const status of SONG_STATUSES) select.append(new Option(statusLabel(status), status));
  select.value = value;
  select.addEventListener("change", () => pick(select.value as SongStatus));
  return select;
}

/** Give the files a status in `band`, or take them out of it ("none");
 * `false` when refused (told in a toast). */
export async function saveStatus(store: BandStore, band: Band, paths: readonly string[], status: StatusChoice): Promise<boolean> {
  const done = await store.post<StatusSet>("/api/bands/status", { band: band.id, paths, status });
  if (!done) return false;
  // Taken out, those skipped weren't its songs anyway.
  if (status !== "none" && done.skipped > 0) {
    store.deps.toast("info", t("bands.status.skipped", { count: done.skipped }));
  }
  return true;
}

/** The bands' songs among `paths`; `null` when they can't be told. */
async function songsAmong(store: BandStore, paths: readonly string[]): Promise<BandSong[] | null> {
  const query = paths.length === 1 ? `?${new URLSearchParams({ path: paths[0] })}` : "";
  try {
    const res = await fetch(`/api/bands/songs${query}`);
    if (res.ok) {
      const wanted = new Set(paths);
      return (await res.json() as { songs: BandSong[] }).songs.filter((song) => wanted.has(song.path));
    }
    const err = await store.deps.apiError(res);
    store.deps.toast("error", t("bands.status.failed"), err.detail || err.error);
  } catch (error) {
    store.deps.toast("error", t("bands.status.failed"), error instanceof Error ? error.message : String(error));
  }
  return null;
}

/** Set where `paths` stand in each band, in a small panel by `anchor`:
 * what's picked is saved at once, then `changed` is called. */
export async function openBandStatus(
  store: BandStore,
  anchor: HTMLElement,
  paths: string[],
  changed: () => Promise<void>,
): Promise<void> {
  closePopover();
  if (paths.length === 0) return;
  const place = anchor.getBoundingClientRect();
  let songs = await songsAmong(store, paths);
  if (!songs) return;

  const name = baseName(paths[0]);
  const panel = openPopover(
    anchor,
    place,
    t("bands.status.edit"),
    paths.length === 1 ? t("bands.status.editor.one", { name }) : t("bands.status.editor.several", { count: paths.length }),
  );
  const rows = element("div", "band-status-rows");
  panel.append(rows, element("div", "popover-hint", t("bands.status.hint")));

  const pick = async (band: Band, status: StatusChoice): Promise<void> => {
    const played = (songs ?? []).filter((song) => song.band === band.id && song.players.length > 0).length;
    if (status === "none" && played > 0) {
      const question = paths.length === 1
        ? t("players.removeConfirm", { band: band.name })
        : t("bands.status.removeConfirm", { band: band.name, count: played });
      if (!confirm(question)) {
        render();
        return;
      }
    }
    if (await saveStatus(store, band, paths, status)) {
      songs = await songsAmong(store, paths) ?? songs;
      await changed();
    }
    if (!panel.isConnected) return;
    // Refused: as it was.
    render();
    rows.querySelector<HTMLSelectElement>(`[data-band="${band.id}"]`)?.focus();
  };

  const bandRow = (band: Band): HTMLElement => {
    const row = element("label", "band-status-row");
    row.dataset.color = band.color;
    const own = (songs ?? []).filter((song) => song.band === band.id);
    const shared = sharedStatus(own, paths.length);
    const select = element("select", "setup-select band-status");
    select.dataset.band = String(band.id);
    select.setAttribute("aria-label", t("bands.status.of", { band: band.name }));
    if (shared === null) {
      const mixed = new Option(t("bands.status.mixed"), "");
      mixed.disabled = true;
      select.append(mixed);
    }
    for (const status of ["none", ...SONG_STATUSES] as const) select.append(new Option(statusLabel(status), status));
    select.value = shared ?? "";
    select.addEventListener("change", () => {
      select.disabled = true;
      void pick(band, select.value as StatusChoice);
    });
    row.append(element("span", "band-status-name", band.name), select);
    if (shared === null) {
      const counts = statusCounts(own, paths.length).map(({ status, count }) => `${statusLabel(status)} ${count}`);
      row.append(element("span", "band-status-mixed", counts.join(" · ")));
    }
    return row;
  };

  const render = (): void => {
    rows.replaceChildren(...store.catalog.bands.map(bandRow));
  };
  render();
  rows.querySelector("select")?.focus();
}
