// Favorites › Bands (Part 21): the people (name, nickname, which one is the
// user), the bands with their color and members, and the songs each plays
// with who plays what; a song whose file is gone offers Find or Forget.

import {
  type Band,
  type BandSong,
  type Person,
  MAX_NAME,
  linksOf,
  membersOf,
  shownName,
  songPlayers,
  songsByStatus,
  statusCounts,
} from "./bands";
import { type BandTags } from "./bandFilter";
import { saveStatus, statusLabel, statusSelect } from "./bandStatus";
import { type BandStore } from "./bandsView";
import { element, toolButton } from "./domKit";
import { lengthField } from "./gigsPage";
import { t } from "./i18n";
import { shownTitle, showCandidates } from "./movedFile";
import { displayPath } from "./paths";
import { colorSwatches } from "./tagsView";

export interface BandsPageDeps {
  /** Open the score at `path` (its tab). */
  open(path: string): void;
  /** Songs were moved, removed or given a status: the open score's again. */
  songsChanged(): void;
  /** The `band:` tags that can become statuses; `null` for none. */
  bandTags(): BandTags | null;
  /** Tags were turned into statuses: the tags again. */
  tagsConverted(): void;
}

export interface BandsPage {
  /** The people and the bands, as the store knows them now. */
  render(): void;
  /** The bands and their songs, asked again. */
  loadSongs(): Promise<void>;
}

export function initBandsPage(store: BandStore, deps: BandsPageDeps): BandsPage {
  const peopleBox = document.getElementById("bands-people")!;
  const bandsBox = document.getElementById("bands-list")!;
  const count = document.getElementById("bands-count")!;
  const personForm = document.getElementById("bands-add-person") as HTMLFormElement;
  const personName = document.getElementById("bands-person-name") as HTMLInputElement;
  const personNickname = document.getElementById("bands-person-nickname") as HTMLInputElement;
  const bandForm = document.getElementById("bands-add-band") as HTMLFormElement;
  const bandName = document.getElementById("bands-band-name") as HTMLInputElement;
  const convertBox = document.getElementById("bands-convert")!;
  /** What's being edited ("person 3", "band 1"), and the band whose colors
   * or songs show. */
  let editing: string | null = null;
  let coloring: number | null = null;
  const opened = new Set<number>();

  function nameField(value: string, label: string): HTMLInputElement {
    const field = element("input", "tag-rename");
    field.type = "text";
    field.maxLength = MAX_NAME;
    field.value = value;
    field.placeholder = label;
    field.setAttribute("aria-label", label);
    return field;
  }

  /** A form in place of a row: Save or Enter keeps it, Escape leaves it. */
  function editForm(fields: HTMLElement[], save: () => Promise<boolean>): HTMLFormElement {
    const form = element("form", "band-edit");
    const leave = (): void => {
      editing = null;
      render();
    };
    const button = element("button", undefined, t("common.save"));
    button.type = "submit";
    const cancel = element("button", "secondary", t("common.cancel"));
    cancel.type = "button";
    cancel.addEventListener("click", leave);
    form.append(...fields, button, cancel);
    form.addEventListener("keydown", (event) => {
      event.stopPropagation();
      if (event.key === "Escape") leave();
    });
    form.addEventListener("submit", (event) => {
      event.preventDefault();
      const before = editing;
      // The store's answer renders the page: without the form.
      editing = null;
      void save().then((done) => {
        // Refused: the form is still there, to be corrected.
        if (!done) editing = before;
      });
    });
    setTimeout(() => form.querySelector("input")?.focus(), 0);
    return form;
  }

  function edit(key: string): void {
    editing = key;
    render();
  }

  // ── People ────────────────────────────────────────────────────────────────

  function removePerson(person: Person): void {
    const name = shownName(person);
    const links = linksOf(store.catalog, person.id);
    if (links.bands.length > 0) {
      const bands = links.bands.join(", ");
      const question = links.songs > 0
        ? t("bands.person.removeConfirm", { name, bands, count: links.songs })
        : t("bands.person.removeMemberConfirm", { name, bands });
      if (!confirm(question)) return;
    }
    void store.edit("/api/bands/person/remove", { id: person.id }).then((done) => {
      if (done) changedSongs();
    });
  }

  function renderPerson(person: Person): HTMLElement {
    const key = `person ${person.id}`;
    if (editing === key) {
      const name = nameField(person.name, t("bands.person.name"));
      const nickname = nameField(person.nickname, t("bands.person.nickname"));
      const me = element("label", "tag-one-value");
      const box = element("input");
      box.type = "checkbox";
      box.checked = person.is_me;
      me.append(box, element("span", "", t("bands.person.me")));
      return editForm([name, nickname, me], () =>
        store.edit("/api/bands/person", { id: person.id, name: name.value, nickname: nickname.value, is_me: box.checked }));
    }
    const row = element("div", "band-person");
    row.append(element("span", "band-person-name", shownName(person)));
    if (person.nickname) row.append(element("span", "saved-sub", person.name));
    if (person.is_me) row.append(element("span", "band-me", t("bands.me")));
    const { bands } = linksOf(store.catalog, person.id);
    row.append(
      element("span", "saved-sub band-person-bands", bands.join(", ")),
      toolButton("✎", t("bands.person.edit", { name: shownName(person) }), false, () => edit(key)),
      toolButton("✕", t("bands.person.remove", { name: shownName(person) }), false, () => removePerson(person)),
    );
    return row;
  }

  // ── Bands ─────────────────────────────────────────────────────────────────

  /** Save a band's `change`, the rest as it is. */
  function saveBand(band: Band, change: { name?: string; color?: string; members?: number[] }): Promise<boolean> {
    const members = band.members.map((member) => member.person);
    return store.edit("/api/bands/band", { id: band.id, name: band.name, members, ...change });
  }

  function removeBand(band: Band): void {
    const linked = band.members.length > 0 || band.songs > 0 || band.gigs > 0;
    const message = band.gigs > 0
      ? t("bands.band.removeGigsConfirm", { name: band.name, songs: band.songs, count: band.gigs })
      : t("bands.band.removeConfirm", { name: band.name, count: band.songs });
    if (linked && !confirm(message)) return;
    void store.edit("/api/bands/band/remove", { id: band.id }).then((done) => {
      if (done) changedSongs();
    });
  }

  function removeMember(band: Band, person: Person): void {
    const played = band.members.find((member) => member.person === person.id)?.songs ?? 0;
    const names = { name: shownName(person), band: band.name, count: played };
    if (played > 0 && !confirm(t("bands.member.removeConfirm", names))) return;
    const members = band.members.map((member) => member.person).filter((id) => id !== person.id);
    void saveBand(band, { members }).then((done) => {
      if (done) changedSongs();
    });
  }

  function renderMembers(band: Band): HTMLElement {
    const row = element("div", "band-members");
    const members = membersOf(store.catalog, band);
    for (const person of members) {
      const chip = element("span", "tag-chip band-member", shownName(person));
      chip.title = person.name;
      chip.dataset.color = band.color;
      const label = t("bands.member.remove", { name: shownName(person), band: band.name });
      const remove = element("button", "tag-chip-action", "✕");
      remove.type = "button";
      remove.title = label;
      remove.setAttribute("aria-label", label);
      remove.addEventListener("click", () => removeMember(band, person));
      chip.append(remove);
      row.append(chip);
    }
    const others = store.catalog.people.filter((person) => !members.includes(person));
    if (others.length > 0) {
      const add = element("select", "setup-select");
      add.setAttribute("aria-label", t("bands.member.addTo", { band: band.name }));
      add.append(new Option(t("bands.member.add"), ""));
      for (const person of others) add.append(new Option(shownName(person), String(person.id)));
      add.addEventListener("change", () => {
        if (add.value === "") return;
        void saveBand(band, { members: [...members.map((person) => person.id), Number(add.value)] });
      });
      row.append(add);
    } else if (members.length === 0) {
      row.append(element("span", "saved-sub", t("bands.needPeople")));
    }
    return row;
  }

  function renderSong(band: Band, song: BandSong): HTMLElement {
    const row = element("div", "band-song");
    row.classList.toggle("missing", !song.exists);
    row.classList.toggle("not-played", song.status === "rejected" || song.status === "dropped");
    const open = element("button", "saved-open");
    open.type = "button";
    open.disabled = !song.exists;
    const title = shownTitle(song.title, song.path);
    open.append(element("span", "", song.artist ? `${title} — ${song.artist}` : title));
    const players = songPlayers(store.catalog, song, (track) => t("setups.track", { number: track + 1 }));
    const line = players.map(({ name, tracks }) => `${name}: ${tracks.join(", ")}`).join(" · ");
    open.append(element("span", "saved-sub", line || t("bands.song.noPlayer")));
    open.title = displayPath(song.path);
    open.addEventListener("click", () => deps.open(song.path));
    const head = element("div", "band-song-head");
    const candidates = element("div", "setup-file-candidates");
    head.append(open);
    if (!song.exists) {
      head.append(element("span", "setup-file-missing", t("setupFiles.missing")));
      if (song.can_find) {
        const find = element("button", "link-button", t("setupFiles.find"));
        find.type = "button";
        find.addEventListener("click", () =>
          void showCandidates(store.deps, candidates, "/api/bands/find", song.path, t("bands.song.moveHere"), (to) =>
            void changeSongs("/api/bands/move", { from: song.path, to })));
        head.append(find);
      }
    }
    const status = statusSelect(band, song.status, (picked) => {
      status.disabled = true;
      void saveStatus(store, band, [song.path], picked).then(async (done) => {
        if (done) deps.songsChanged();
        // Refused: as it was.
        await loadSongs();
        // It's in another place now, the keys with it.
        bandsBox.querySelector<HTMLSelectElement>(statusOf(band, song))?.focus();
      });
    });
    status.dataset.song = `${band.id} ${song.path}`;
    head.append(lengthField(store, song, () => undefined), status);
    head.append(toolButton("✕", t("players.remove", { band: band.name }), false, () => {
      if (players.length > 0 && !confirm(t("players.removeConfirm", { band: band.name }))) return;
      void changeSongs("/api/bands/songs/remove", { band: band.id, path: song.path });
    }));
    row.append(head, candidates);
    return row;
  }

  /** The selector of a song's status. */
  function statusOf(band: Band, song: BandSong): string {
    return `[data-song="${CSS.escape(`${band.id} ${song.path}`)}"]`;
  }

  async function changeSongs(url: string, request: object): Promise<void> {
    if ((await store.post(url, request)) === null) return;
    changedSongs();
  }

  function changedSongs(): void {
    deps.songsChanged();
    void loadSongs();
  }

  function renderBand(band: Band): HTMLElement {
    const box = element("section", "tag-section band-box");
    const head = element("div", "tag-space-head");
    const key = `band ${band.id}`;
    const dot = element("button", "tag-dot");
    dot.type = "button";
    dot.dataset.color = band.color;
    dot.title = t("tags.color");
    dot.setAttribute("aria-label", t("tags.color"));
    dot.setAttribute("aria-expanded", String(coloring === band.id));
    dot.addEventListener("click", () => {
      coloring = coloring === band.id ? null : band.id;
      render();
    });
    head.append(dot);
    if (editing === key) {
      const name = nameField(band.name, t("bands.band.name"));
      head.append(editForm([name], () => saveBand(band, { name: name.value })));
    } else {
      head.append(
        element("h4", "tag-space-name", band.name),
        toolButton("✎", t("bands.band.rename"), false, () => edit(key)),
        toolButton("✕", t("bands.band.remove"), false, () => removeBand(band)),
      );
    }
    if (coloring === band.id) {
      head.append(colorSwatches(band.color, (color) => {
        coloring = null;
        void saveBand(band, { color });
      }));
    }
    box.append(head, renderMembers(band));

    const list = element("details", "band-songs");
    list.open = opened.has(band.id);
    list.addEventListener("toggle", () => {
      if (list.open) opened.add(band.id);
      else opened.delete(band.id);
    });
    const own = store.songs.filter((song) => song.band === band.id);
    const counts = statusCounts(own).map(({ status, count }) => `${statusLabel(status)} ${count}`);
    list.append(element("summary", "", [t("bands.songs", { count: own.length }), ...counts].join(" · ")));
    if (own.length === 0) list.append(element("p", "settings-hint", t("bands.songs.none")));
    for (const group of songsByStatus(own)) {
      list.append(element("h5", "band-songs-status", statusLabel(group.status)), ...group.songs.map((song) => renderSong(band, song)));
    }
    box.append(list);
    return box;
  }

  // ── `band:` tags into statuses ─────────────────────────────────────────

  function renderConversion(): void {
    const found = store.available && store.catalog.bands.length > 0 ? deps.bandTags() : null;
    convertBox.hidden = found === null;
    if (!found) {
      convertBox.replaceChildren();
      return;
    }
    const files = found.convertible.reduce((sum, { tag }) => sum + tag.files, 0);
    const list = found.convertible
      .map(({ tag, status }) => `${found.namespace}:${tag.name} → ${t(`bands.status.${status}`)} (${tag.files})`)
      .join(", ");
    const line = element("p", "bands-convert-text", t("bands.convert.text", { tags: list }));
    const band = element("select", "setup-select");
    band.setAttribute("aria-label", t("bands.convert.band"));
    for (const other of store.catalog.bands) band.append(new Option(other.name, String(other.id)));
    const go = element("button", undefined, t("bands.convert.go"));
    go.type = "button";
    go.addEventListener("click", () => {
      const picked = store.catalog.bands.find((other) => String(other.id) === band.value);
      if (!picked || !confirm(t("bands.convert.confirm", { count: found.convertible.length, band: picked.name, files }))) return;
      go.disabled = true;
      const tags = found.convertible.map(({ tag, status }) => ({ tag: tag.id, status }));
      void store.post<{ changed: number; skipped: number }>("/api/bands/convert-tags", { band: picked.id, tags }).then(async (done) => {
        go.disabled = false;
        if (!done) return;
        store.deps.toast("success", t("bands.convert.done", { count: done.changed, band: picked.name }),
          done.skipped > 0 ? t("bands.convert.skipped", { count: done.skipped }) : undefined);
        deps.tagsConverted();
        changedSongs();
      });
    });
    const row = element("div", "bands-convert-row");
    row.append(element("span", "", t("bands.convert.for")), band, go);
    convertBox.replaceChildren(line, row);
    if (found.others.length > 0) {
      const others = found.others.map((tag) => `${found.namespace}:${tag.name}`).join(", ");
      convertBox.append(element("p", "settings-hint", t("bands.convert.others", { tags: others })));
    }
  }

  function render(): void {
    const { catalog, available } = store;
    renderConversion();
    count.textContent = catalog.bands.length > 0 ? `(${catalog.bands.length})` : "";
    personForm.hidden = !available;
    bandForm.hidden = !available;
    peopleBox.replaceChildren(...catalog.people.map(renderPerson));
    if (available && catalog.people.length === 0) peopleBox.append(element("p", "settings-hint", t("bands.people.none")));
    bandsBox.replaceChildren(...catalog.bands.map(renderBand));
    if (available && catalog.bands.length === 0) bandsBox.append(element("p", "settings-hint", t("bands.none")));
  }

  personForm.addEventListener("submit", (event) => {
    event.preventDefault();
    if (personName.value.trim() === "") return;
    void store.edit("/api/bands/person", { name: personName.value, nickname: personNickname.value }).then((done) => {
      if (!done) return;
      personName.value = "";
      personNickname.value = "";
      personName.focus();
    });
  });
  bandForm.addEventListener("submit", (event) => {
    event.preventDefault();
    if (bandName.value.trim() === "") return;
    void store.edit("/api/bands/band", { name: bandName.value }).then((done) => {
      if (done) bandName.value = "";
    });
  });

  function loadSongs(): Promise<void> {
    return store.refresh();
  }

  return { render, loadSongs };
}
