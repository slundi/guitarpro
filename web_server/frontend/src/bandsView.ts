// The user's bands (Part 21) on the page: what the server knows of them
// (`BandStore`), and a score's "Players" section in the Tracks sidebar —
// for the band picked there, who plays each shown track and with which of
// its setups; the track list shows their names too. Rules in bands.ts,
// Favorites › Bands in bandsPage.ts.

import {
  type Band,
  type BandCatalog,
  type BandSong,
  type Person,
  type PlayerEdit,
  EMPTY_BANDS,
  lineUp,
  membersOf,
  playersOfTrack,
  shownBand,
  shownName,
  withPlayer,
  withoutPlayer,
} from "./bands";
import { element, postJson, toolButton } from "./domKit";
import { t } from "./i18n";
import { type Setup } from "./setups";

export interface BandsDeps {
  toast(kind: "success" | "error" | "info", title: string, detail?: string): void;
  apiError(res: Response): Promise<{ error: string; detail: string }>;
}

/** The people and bands as last heard from the server; whoever shows them
 * listens (`onChange`). */
export class BandStore {
  catalog: BandCatalog = EMPTY_BANDS;
  /** The bands' songs under the root, by title. */
  songs: BandSong[] = [];
  /** The server keeps bands (`false` until it answered). */
  available = false;
  private readonly listeners: Array<() => void> = [];

  constructor(readonly deps: BandsDeps) {}

  onChange(listener: () => void): void {
    this.listeners.push(listener);
  }

  private changed(): void {
    for (const listener of this.listeners) listener();
  }

  /** The people, the bands and their songs, asked again. */
  async refresh(): Promise<void> {
    try {
      const [res, songs] = await Promise.all([fetch("/api/bands"), fetch("/api/bands/songs")]);
      this.available = res.ok;
      if (res.ok) this.catalog = await res.json() as BandCatalog;
      if (songs.ok) this.songs = (await songs.json() as { songs: BandSong[] }).songs;
    } catch {
      return;
    }
    this.changed();
  }

  /** The songs of the file `path` (those known since the last refresh). */
  songsOf(path: string): BandSong[] {
    return this.songs.filter((song) => song.path === path);
  }

  /** Change a person or a band: the server answers the catalog. */
  async edit(url: string, request: object): Promise<boolean> {
    const catalog = await this.post<BandCatalog>(url, request);
    if (!catalog) return false;
    this.catalog = catalog;
    this.changed();
    return true;
  }

  /** POST; the answer, or `null` (told in a toast) when it's refused. */
  async post<Answer>(url: string, request: object): Promise<Answer | null> {
    try {
      const res = await postJson(url, request);
      if (res.ok) return await res.json() as Answer;
      const err = await this.deps.apiError(res);
      this.deps.toast("error", t("bands.failed"), err.detail || err.error);
    } catch (error) {
      this.deps.toast("error", t("bands.failed"), error instanceof Error ? error.message : String(error));
    }
    return null;
  }
}

export interface PlayersViewDeps {
  /** The score's file on disk; `null` for an upload. */
  path(): string | null;
  /** The score's track names; `null` without a score. */
  trackNames(): string[] | null;
  /** Indexes of the tracks shown. */
  shownTracks(): number[];
  /** The setups of a track, the default first. */
  setupsOf(track: number): Setup[];
  /** Show Favorites › Bands. */
  openBands(): void;
  /** The score's songs (`PlayersView.songs`) were forgotten or fetched. */
  songsChanged(): void;
}

export interface PlayersView {
  /** A score is being loaded: forget the last one's players. */
  reset(): void;
  /** Its path is known: fetch who plays it. */
  load(): Promise<void>;
  /** The shown tracks, the setups or the track list changed. */
  render(): void;
  /** The song the score is in each band that plays it. */
  songs(): readonly BandSong[];
}

const PREF_BAND = "band";

function readLastBand(): number | null {
  try {
    const stored = Number(localStorage.getItem(PREF_BAND));
    return Number.isInteger(stored) && stored > 0 ? stored : null;
  } catch {
    return null;
  }
}

function writeLastBand(id: number): void {
  try {
    localStorage.setItem(PREF_BAND, String(id));
  } catch {
    // Not remembered: the first band next time.
  }
}

export function initPlayersView(store: BandStore, deps: PlayersViewDeps): PlayersView {
  const section = document.getElementById("players-info")!;
  const divider = document.getElementById("players-divider")!;
  const label = document.getElementById("players-label")!;
  const trackList = document.getElementById("track-list")!;

  let songs: BandSong[] = [];
  /** The band picked for this score. */
  let picked: number | null = null;
  let last = readLastBand();

  const names = (): string[] => deps.trackNames() ?? [];
  const songOf = (band: Band): BandSong | undefined => songs.find((song) => song.band === band.id);

  async function save(band: Band, players: PlayerEdit[]): Promise<void> {
    const path = deps.path();
    if (path === null) return;
    const answer = await store.post<{ songs: BandSong[] }>("/api/bands/players", { band: band.id, path, players });
    // Another score meanwhile has its own.
    if (answer && path === deps.path()) songs = answer.songs;
    // The bands' song counts, and the section again (refused: as it was).
    await store.refresh();
  }

  async function removeSong(band: Band): Promise<void> {
    const path = deps.path();
    const players = songOf(band)?.players.length ?? 0;
    if (path === null || (players > 0 && !confirm(t("players.removeConfirm", { band: band.name })))) return;
    const answer = await store.post<{ songs: BandSong[] }>("/api/bands/songs/remove", { band: band.id, path });
    if (answer && path === deps.path()) songs = answer.songs;
    await store.refresh();
  }

  function pick(id: number): void {
    picked = id;
    last = id;
    writeLastBand(id);
    render();
  }

  function bandRow(band: Band): HTMLElement {
    const row = element("div", "players-band");
    const select = element("select", "setup-select");
    select.setAttribute("aria-label", t("players.band"));
    for (const other of store.catalog.bands) {
      select.append(new Option(songOf(other) ? `● ${other.name}` : other.name, String(other.id)));
    }
    select.value = String(band.id);
    select.title = t("players.band.title");
    select.addEventListener("change", () => pick(Number(select.value)));
    row.append(select);
    if (songOf(band)) {
      row.append(toolButton("✕", t("players.remove", { band: band.name }), false, () => void removeSong(band)));
    } else {
      row.append(toolButton("＋", t("players.addSong", { band: band.name }), false, () => void save(band, [])));
    }
    return row;
  }

  function playerRow(band: Band, players: PlayerEdit[], index: number, person: Person, setup: number | null): HTMLElement {
    const row = element("div", "player-row");
    const name = element("span", "player-name", shownName(person));
    name.title = person.name;
    row.append(name);
    const setups = deps.setupsOf(index);
    if (setups.length > 0) {
      const select = element("select", "setup-select");
      select.setAttribute("aria-label", t("players.setup", { name: shownName(person) }));
      select.title = t("players.setup", { name: shownName(person) });
      const standard = setups.find((other) => other.is_default) ?? setups[0];
      select.append(new Option(t("players.setup.default", { name: standard.name }), ""));
      for (const other of setups) select.append(new Option(other.name, String(other.id)));
      select.value = setups.some((other) => other.id === setup) ? String(setup) : "";
      select.addEventListener("change", () =>
        void save(band, withPlayer(players, person.id, index, select.value === "" ? null : Number(select.value))));
      row.append(select);
    }
    row.append(toolButton("✕", t("players.takeOff", { name: shownName(person) }), false, () =>
      void save(band, withoutPlayer(players, person.id, index))));
    return row;
  }

  function trackBox(band: Band, players: PlayerEdit[], index: number): HTMLElement {
    const box = element("div", "setup-track");
    const track = names()[index] || t("setups.track", { number: index + 1 });
    box.append(element("span", "setup-track-name", track));
    const here = playersOfTrack(store.catalog, players, index);
    for (const { person, setup } of here) box.append(playerRow(band, players, index, person, setup));
    const others = membersOf(store.catalog, band).filter((person) => !here.some((player) => player.person.id === person.id));
    if (others.length > 0) {
      const add = element("select", "setup-select player-add");
      add.setAttribute("aria-label", t("players.addTo", { track }));
      add.append(new Option(t("players.add"), ""));
      for (const person of others) add.append(new Option(shownName(person), String(person.id)));
      add.addEventListener("change", () => {
        if (add.value !== "") void save(band, withPlayer(players, Number(add.value), index, null));
      });
      box.append(add);
    }
    return box;
  }

  /** Who plays each track, under its name in the track list. */
  function nameTracks(band: Band | null, players: PlayerEdit[]): void {
    trackList.querySelectorAll(".track-players").forEach((line) => line.remove());
    if (!band) return;
    for (const item of trackList.querySelectorAll<HTMLElement>(".track-item")) {
      const here = playersOfTrack(store.catalog, players, Number(item.dataset.index));
      if (here.length === 0) continue;
      const line = element("div", "track-players", here.map(({ person }) => shownName(person)).join(", "));
      line.dataset.color = band.color;
      line.title = t("players.track.title", { band: band.name });
      item.querySelector(".track-body")?.append(line);
    }
  }

  function render(): void {
    const { catalog } = store;
    const path = deps.path();
    const visible = store.available && catalog.bands.length > 0 && deps.trackNames() !== null;
    divider.hidden = !visible;
    label.hidden = !visible;
    section.replaceChildren();
    const band = visible ? shownBand(catalog, songs, picked, last) : null;
    const players = band ? lineUp(songOf(band), names()) : [];
    nameTracks(band, players);
    if (!band) return;
    if (path === null) {
      section.append(element("p", "setups-note", t("players.diskOnly")));
      return;
    }
    section.append(bandRow(band));
    if (band.members.length === 0) {
      section.append(element("p", "setups-note", t("players.noMember", { band: band.name })));
      const open = element("button", "link-button", t("players.openBands"));
      open.type = "button";
      open.addEventListener("click", () => deps.openBands());
      section.append(open);
      return;
    }
    for (const index of deps.shownTracks()) section.append(trackBox(band, players, index));
  }

  async function load(): Promise<void> {
    const path = deps.path();
    songs = [];
    if (path !== null && store.available) {
      try {
        const res = await fetch(`/api/bands/songs?${new URLSearchParams({ path })}`);
        const found = res.ok ? (await res.json() as { songs: BandSong[] }).songs : [];
        if (path !== deps.path()) return;
        songs = found;
      } catch {
        // No players shown; they're still on the server.
      }
    }
    render();
    deps.songsChanged();
  }

  store.onChange(render);
  return {
    reset() {
      songs = [];
      picked = null;
      render();
      deps.songsChanged();
    },
    load,
    render,
    songs: () => songs,
  };
}
