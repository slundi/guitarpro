// Favorites › Gigs (Part 21.7): every band's gigs, the next ones first and
// the past ones folded; a gig opens its editor beside the list — band,
// venue, date, target, the set list in order (drag, ↑ ↓), breaks, totals —
// and prints its set list in a window of its own.

import { type Band, type BandSong } from "./bands";
import { statusLabel } from "./bandStatus";
import { type BandStore } from "./bandsView";
import { element, postJson, toolButton } from "./domKit";
import {
  type Gig,
  type GigEntry,
  type Totals,
  formatHours,
  formatLength,
  formatSpan,
  gigTotals,
  isoDay,
  moveEntry,
  parseHours,
  parseLength,
  printPage,
  songChoices,
  songLength,
  splitGigs,
} from "./gigs";
import { lang, t } from "./i18n";
import { shownTitle } from "./movedFile";

/** A new break's length. */
const BREAK_S = 15 * 60;

export interface GigsPage {
  /** The gigs, asked again. */
  load(): Promise<void>;
  /** The bands or their songs changed: shown again. */
  render(): void;
}

/** A typed length of `song`, saved for its band on change; MusicBrainz's
 * (else "?") shows when none is typed. */
export function lengthField(store: BandStore, song: BandSong, saved: () => void): HTMLInputElement {
  const field = element("input", "gig-length");
  field.type = "text";
  field.inputMode = "numeric";
  field.size = 6;
  field.value = song.length_s === null ? "" : formatLength(song.length_s);
  field.placeholder = song.mb_length_s === null ? "?" : formatLength(song.mb_length_s);
  field.title = song.mb_length_s === null ? t("gigs.length.title") : t("gigs.length.mbTitle", { length: formatLength(song.mb_length_s) });
  field.setAttribute("aria-label", t("gigs.length.label", { title: song.title }));
  field.addEventListener("change", () => {
    const length = parseLength(field.value);
    if (length === undefined) {
      field.setCustomValidity(t("gigs.length.invalid"));
      field.reportValidity();
      return;
    }
    field.setCustomValidity("");
    void store.post("/api/bands/length", { band: song.band, path: song.path, length_s: length }).then(async (answer) => {
      if (answer) await store.refresh();
      saved();
    });
  });
  return field;
}

/** "+ 2 ?" after a total with songs of no length. */
function totalText(sum: Totals): string {
  const known = formatSpan(sum.seconds);
  return sum.unknown > 0 ? `${known} ${t("gigs.unknown", { count: sum.unknown })}` : known;
}

export function initGigsPage(store: BandStore): GigsPage {
  const listBox = document.getElementById("gigs-list")!;
  const editor = document.getElementById("gigs-editor")!;
  const empty = document.getElementById("gigs-empty")!;
  const addButton = document.getElementById("gigs-add") as HTMLButtonElement;
  const count = document.getElementById("gigs-count")!;
  let gigs: Gig[] = [];
  let selected: number | null = null;
  let available = true;
  /** Saves go one after the other; an answer older than the last edit
   * doesn't replace what's shown. */
  let queue: Promise<void> = Promise.resolve();
  let edits = 0;
  let pastOpen = false;

  const bandOf = (id: number): Band | undefined => store.catalog.bands.find((band) => band.id === id);
  const songsById = (): Map<number, BandSong> => new Map(store.songs.map((song) => [song.id, song]));

  function day(gig: Gig, long: boolean): string {
    const [year, month, date] = gig.date.split("-").map(Number);
    const when = new Date(year, month - 1, date);
    const sameYear = year === new Date().getFullYear();
    const format = new Intl.DateTimeFormat(lang(), {
      weekday: long ? "long" : "short",
      day: "numeric",
      month: long ? "long" : "short",
      ...(sameYear && !long ? {} : { year: "numeric" }),
    });
    return gig.time ? `${format.format(when)} · ${gig.time}` : format.format(when);
  }

  function gigTitle(gig: Gig): string {
    const band = bandOf(gig.band)?.name ?? "?";
    return gig.venue ? `${band} — ${gig.venue}` : band;
  }

  async function post<Answer>(url: string, request: object): Promise<Answer | null> {
    try {
      const res = await postJson(url, request);
      if (res.ok) return await res.json() as Answer;
      const err = await store.deps.apiError(res);
      store.deps.toast("error", t("gigs.failed"), err.detail || err.error);
    } catch (error) {
      store.deps.toast("error", t("gigs.failed"), error instanceof Error ? error.message : String(error));
    }
    return null;
  }

  /** Show `gig` changed at once, and save it (a new one: `id` 0). */
  function save(gig: Gig): void {
    edits += 1;
    const edit = edits;
    if (gig.id !== 0) gigs = gigs.map((other) => other.id === gig.id ? gig : other);
    render();
    queue = queue.then(async () => {
      const answer = await post<{ id: number; gigs: Gig[] }>("/api/gigs/save", {
        ...(gig.id === 0 ? {} : { id: gig.id }),
        band: gig.band,
        venue: gig.venue,
        date: gig.date,
        time: gig.time,
        target_s: gig.target_s,
        entries: gig.entries,
      });
      if (answer) {
        if (gig.id === 0) selected = answer.id;
        if (edit === edits || gig.id === 0) gigs = answer.gigs;
      } else if (edit === edits) {
        // Refused: as the server has it.
        await load();
        return;
      }
      render();
    });
  }

  function remove(gig: Gig): void {
    if (!confirm(t("gigs.removeConfirm", { gig: gigTitle(gig) }))) return;
    queue = queue.then(async () => {
      const answer = await post<{ gigs: Gig[] }>("/api/gigs/remove", { id: gig.id });
      if (!answer) return;
      gigs = answer.gigs;
      selected = null;
      render();
    });
  }

  async function load(): Promise<void> {
    try {
      const res = await fetch("/api/gigs");
      available = res.ok;
      if (res.ok) gigs = (await res.json() as { gigs: Gig[] }).gigs;
    } catch {
      return;
    }
    render();
  }

  function renderList(): void {
    const { upcoming, past } = splitGigs(gigs, isoDay(new Date()));
    count.textContent = upcoming.length > 0 ? String(upcoming.length) : "";
    const row = (gig: Gig): HTMLElement => {
      const button = element("button", "gear-row gig-row");
      button.type = "button";
      button.classList.toggle("active", gig.id === selected);
      button.setAttribute("aria-current", String(gig.id === selected));
      const band = bandOf(gig.band);
      const name = element("span", "gear-row-name", day(gig, false));
      const sub = element("span", "saved-sub");
      const dot = element("span", "gig-dot");
      if (band) dot.dataset.color = band.color;
      sub.append(dot, gigTitle(gig));
      button.append(name, sub);
      button.addEventListener("click", () => {
        selected = gig.id;
        render();
      });
      return button;
    };
    const rows: HTMLElement[] = upcoming.map(row);
    if (upcoming.length === 0) rows.push(element("p", "saved-sub gigs-none", t(gigs.length === 0 ? "gigs.none" : "gigs.noneNext")));
    if (past.length > 0) {
      const folded = element("details", "gigs-past");
      folded.open = pastOpen || past.some((gig) => gig.id === selected);
      folded.addEventListener("toggle", () => {
        pastOpen = folded.open;
      });
      folded.append(element("summary", "gear-group-label", t("gigs.past", { count: past.length })), ...past.map(row));
      rows.push(folded);
    }
    listBox.replaceChildren(...rows);
  }

  function entryRow(gig: Gig, entry: GigEntry, index: number, number: number, songs: Map<number, BandSong>): HTMLElement {
    const row = element("li", `gig-entry gig-${entry.kind}`);
    row.draggable = true;
    row.dataset.index = String(index);
    const handle = element("span", "gig-handle", "⠇");
    handle.setAttribute("aria-hidden", "true");
    row.append(handle);
    const change = (entries: GigEntry[]): void => save({ ...gig, entries });
    if (entry.kind === "song") {
      const song = songs.get(entry.song);
      row.append(element("span", "gig-number", String(number)));
      const title = element("span", "gig-title", song ? shownTitle(song.title, song.path) : "?");
      if (song?.artist) title.append(element("span", "saved-sub", ` ${song.artist}`));
      if (song && song.status !== "approved") title.append(element("span", "gig-status", statusLabel(song.status)));
      row.append(title);
      if (song) row.append(lengthField(store, song, render));
    } else {
      const label = element("input", "gig-break-label");
      label.type = "text";
      label.maxLength = 60;
      label.value = entry.label;
      label.placeholder = t("gigs.break");
      label.setAttribute("aria-label", t("gigs.break.name"));
      label.addEventListener("change", () =>
        change(gig.entries.map((other, at) => at === index ? { ...entry, label: label.value.trim() } : other)));
      const length = element("input", "gig-length");
      length.type = "text";
      length.size = 5;
      length.value = formatHours(entry.length_s);
      length.title = t("gigs.hours.title");
      length.setAttribute("aria-label", t("gigs.break.length"));
      length.addEventListener("change", () => {
        const seconds = parseHours(length.value);
        if (seconds === undefined || seconds === null) {
          length.setCustomValidity(t("gigs.hours.invalid"));
          length.reportValidity();
          return;
        }
        length.setCustomValidity("");
        change(gig.entries.map((other, at) => at === index ? { ...entry, length_s: seconds } : other));
      });
      row.append(label, length);
    }
    const last = gig.entries.length - 1;
    row.append(
      toolButton("↑", t("gigs.up"), index === 0, () => change(moveEntry(gig.entries, index, index - 1))),
      toolButton("↓", t("gigs.down"), index === last, () => change(moveEntry(gig.entries, index, index + 1))),
      toolButton("✕", t("gigs.removeEntry"), false, () => change(gig.entries.filter((_, at) => at !== index))),
    );
    row.addEventListener("dragstart", (event) => {
      event.dataTransfer?.setData("text/plain", String(index));
      row.classList.add("dragging");
    });
    row.addEventListener("dragend", () => row.classList.remove("dragging"));
    row.addEventListener("dragover", (event) => {
      event.preventDefault();
      row.classList.add("drop-target");
    });
    row.addEventListener("dragleave", () => row.classList.remove("drop-target"));
    row.addEventListener("drop", (event) => {
      event.preventDefault();
      row.classList.remove("drop-target");
      const from = Number(event.dataTransfer?.getData("text/plain"));
      if (Number.isInteger(from) && from !== index) change(moveEntry(gig.entries, from, index));
    });
    return row;
  }

  function totalsLine(gig: Gig, songs: Map<number, BandSong>): HTMLElement {
    const totals = gigTotals(gig.entries, songs);
    const line = element("p", "gig-totals");
    const parts: string[] = [];
    if (gig.target_s !== null) parts.push(t("gigs.target", { length: formatSpan(gig.target_s) }));
    parts.push(t("gigs.total", { length: totalText(totals.total) }));
    line.textContent = parts.join(" · ");
    if (gig.target_s !== null && totals.total.songs + gig.entries.length > 0) {
      // As shown: both rounded up to the minute.
      const minutes = Math.ceil(totals.total.seconds / 60) - Math.ceil(gig.target_s / 60);
      const diff = element("span", minutes > 0 ? "gig-over" : "gig-under", ` (${minutes > 0 ? "+" : minutes < 0 ? "−" : "±"}${Math.abs(minutes)} min)`);
      line.append(diff);
    }
    line.append(element("span", "saved-sub", ` · ${t("gigs.music", { length: totalText(totals.music) })}`));
    return line;
  }

  function field(label: string, control: HTMLElement): HTMLLabelElement {
    const wrap = element("label", "gear-field");
    wrap.append(element("span", "gear-field-label", label), control);
    return wrap;
  }

  function renderEditor(): void {
    const gig = gigs.find((other) => other.id === selected);
    editor.hidden = !gig;
    empty.hidden = Boolean(gig);
    if (!gig) {
      editor.replaceChildren();
      return;
    }
    const songs = songsById();
    const heading = element("h3", "gear-editor-title", `${gigTitle(gig)} · ${day(gig, true)}`);

    const band = element("select");
    for (const other of store.catalog.bands) {
      const option = element("option", undefined, other.name);
      option.value = String(other.id);
      option.selected = other.id === gig.band;
      band.append(option);
    }
    band.addEventListener("change", () => {
      const picked = Number(band.value);
      if (gig.entries.some((entry) => entry.kind === "song") && !confirm(t("gigs.bandConfirm"))) {
        band.value = String(gig.band);
        return;
      }
      save({ ...gig, band: picked, entries: gig.entries.filter((entry) => entry.kind === "break") });
    });
    const venue = element("input");
    venue.type = "text";
    venue.maxLength = 120;
    venue.value = gig.venue;
    venue.addEventListener("change", () => save({ ...gig, venue: venue.value.trim() }));
    const date = element("input");
    date.type = "date";
    date.required = true;
    date.value = gig.date;
    date.addEventListener("change", () => {
      if (date.value) save({ ...gig, date: date.value });
    });
    const time = element("input");
    time.type = "time";
    time.value = gig.time;
    time.addEventListener("change", () => save({ ...gig, time: time.value }));
    const target = element("input");
    target.type = "text";
    target.size = 6;
    target.placeholder = "1:30";
    target.title = t("gigs.hours.title");
    target.value = gig.target_s === null ? "" : formatHours(gig.target_s);
    target.addEventListener("change", () => {
      const seconds = parseHours(target.value);
      if (seconds === undefined) {
        target.setCustomValidity(t("gigs.hours.invalid"));
        target.reportValidity();
        return;
      }
      target.setCustomValidity("");
      save({ ...gig, target_s: seconds });
    });
    const fields = element("div", "gear-editor-row");
    fields.append(
      field(t("gigs.band"), band),
      field(t("gigs.venue"), venue),
      field(t("gigs.date"), date),
      field(t("gigs.time"), time),
      field(t("gigs.targetLabel"), target),
    );

    // The set list, a set's total after it when there are several.
    const list = element("ol", "gig-entries");
    const totals = gigTotals(gig.entries, songs);
    let number = 0;
    let set = 0;
    const setTotal = (): void => {
      const sum = totals.sets[set];
      set += 1;
      if (sum && totals.sets.length > 1) list.append(element("li", "gig-set-total", t("gigs.set", { number: set, length: totalText(sum) })));
    };
    gig.entries.forEach((entry, index) => {
      if (entry.kind === "break" && gig.entries[index - 1]?.kind === "song") setTotal();
      if (entry.kind === "song") number += 1;
      list.append(entryRow(gig, entry, index, number, songs));
    });
    if (gig.entries[gig.entries.length - 1]?.kind === "song") setTotal();
    if (gig.entries.length === 0) list.append(element("li", "saved-sub gig-empty", t("gigs.emptyList")));

    // + Song…, + Break, Print, Delete.
    const tools = element("div", "gear-editor-row gig-tools");
    const pick = element("select", "gig-add-song");
    pick.setAttribute("aria-label", t("gigs.addSong"));
    pick.append(element("option", undefined, t("gigs.addSong")));
    const choices = songChoices(store.songs, gig.band);
    for (const song of choices) {
      const length = songLength(song);
      const status = song.status === "approved" ? "" : ` (${statusLabel(song.status)})`;
      const option = element("option", undefined, `${shownTitle(song.title, song.path)}${status} · ${length === null ? "?" : formatLength(length)}`);
      option.value = String(song.id);
      pick.append(option);
    }
    pick.disabled = choices.length === 0;
    pick.title = choices.length === 0 ? t("gigs.noSongs") : "";
    pick.addEventListener("change", () => {
      const song = Number(pick.value);
      if (Number.isInteger(song)) save({ ...gig, entries: [...gig.entries, { kind: "song", song }] });
    });
    const addBreak = element("button", "secondary", t("gigs.addBreak"));
    addBreak.type = "button";
    addBreak.addEventListener("click", () =>
      save({ ...gig, entries: [...gig.entries, { kind: "break", length_s: BREAK_S, label: "" }] }));
    const print = element("button", "secondary", `🖨 ${t("gigs.print")}`);
    print.type = "button";
    print.addEventListener("click", () => printGig(gig));
    const removeButton = element("button", "secondary danger", t("gigs.remove"));
    removeButton.type = "button";
    removeButton.addEventListener("click", () => remove(gig));
    tools.append(pick, addBreak, print, removeButton);

    editor.replaceChildren(heading, fields, totalsLine(gig, songs), list, tools);
  }

  function printGig(gig: Gig): void {
    const page = printPage(gig, songsById(), {
      title: gigTitle(gig),
      when: day(gig, true),
      breakLabel: t("gigs.break"),
      set: (number) => t("gigs.setPrint", { number }),
      total: t("gigs.totalPrint"),
      target: t("gigs.targetPrint"),
      unknown: (unknown) => t("gigs.unknown", { count: unknown }),
    });
    const popup = window.open("", "_blank");
    if (!popup) {
      store.deps.toast("error", t("gigs.printBlocked"));
      return;
    }
    popup.document.open();
    popup.document.write(page);
    popup.document.close();
    popup.focus();
    popup.print();
  }

  function render(): void {
    addButton.disabled = !available || store.catalog.bands.length === 0;
    addButton.title = store.catalog.bands.length === 0 ? t("gigs.needBand") : "";
    empty.textContent = !available ? t("gigs.unavailable") : store.catalog.bands.length === 0 ? t("gigs.needBand") : t("gigs.pick");
    renderList();
    renderEditor();
  }

  addButton.addEventListener("click", () => {
    const band = store.catalog.bands[0];
    if (!band) return;
    save({ id: 0, band: band.id, venue: "", date: isoDay(new Date()), time: "", target_s: null, entries: [] });
  });

  return { load, render };
}
