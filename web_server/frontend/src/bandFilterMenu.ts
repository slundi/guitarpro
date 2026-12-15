// The Bands menu of Search and Favorites (Part 21.6): each band, status
// and person wanted (☑) or unwanted (≠). Hidden while there is no band.
// The rules are in bandFilter.ts.

import {
  type BandFilter,
  type BandFilterKind,
  type BandVocabulary,
  NO_BAND_FILTER,
  bandFilterCounts,
  isBandFilterSet,
  knownBandFilter,
  setBandFilter,
  withWords,
} from "./bandFilter";
import { SONG_STATUSES, type SongStatus, shownName } from "./bands";
import { type BandStore } from "./bandsView";
import { element } from "./domKit";
import { t } from "./i18n";

/** The words typed in the UI language, with the English ones. */
export function bandVocabulary(): BandVocabulary {
  return withWords({
    band: t("bands.word.band"),
    player: t("bands.word.player"),
    status: t("bands.word.status"),
    me: t("bands.me"),
    statuses: Object.fromEntries(SONG_STATUSES.map((status) => [status, t(`bands.status.${status}`)])) as Record<SongStatus, string>,
  });
}

interface Row {
  box: HTMLInputElement;
  not: HTMLButtonElement;
  kind: BandFilterKind;
  id: number | SongStatus;
  label: string;
}

export class BandFilterMenu {
  private picked: BandFilter = NO_BAND_FILTER;
  private readonly summary = element("summary", "", t("bands.filter"));
  private readonly list = element("div", "search-tuning-list");
  private rows: Row[] = [];

  constructor(
    private readonly menu: HTMLDetailsElement,
    private readonly store: BandStore,
    private readonly changed: () => void,
  ) {
    this.summary.title = t("bands.filter.title");
    const panel = element("div", "menu-panel search-tuning-panel");
    panel.setAttribute("role", "group");
    panel.setAttribute("aria-label", t("bands.filter"));
    const clear = element("button", "link-button", t("common.clear"));
    clear.type = "button";
    clear.addEventListener("click", () => this.change(NO_BAND_FILTER));
    panel.append(this.list, clear);
    menu.replaceChildren(this.summary, panel);
    this.refresh();
  }

  get filter(): BandFilter {
    return this.picked;
  }

  /** Show `filter` (no change is reported). */
  set filter(filter: BandFilter) {
    this.picked = filter;
    this.show();
  }

  private change(filter: BandFilter): void {
    this.filter = filter;
    this.changed();
  }

  /** The bands, people or songs changed: those gone are unpicked. */
  refresh(): void {
    const { catalog } = this.store;
    this.menu.hidden = !this.store.available || catalog.bands.length === 0;
    if (this.store.available) this.picked = knownBandFilter(catalog, this.picked);
    const counts = bandFilterCounts(this.store.songs);
    this.rows = [];
    const heading = (text: string): HTMLElement => element("div", "tag-filter-space", text);
    this.list.replaceChildren(
      heading(t("bands.filter.bands")),
      ...catalog.bands.map((band) => {
        const row = this.row("bands", band.id, band.name, counts.bands.get(band.id) ?? 0);
        row.dataset.color = band.color;
        return row;
      }),
      heading(t("bands.filter.statuses")),
      ...SONG_STATUSES.map((status) => this.row("statuses", status, t(`bands.status.${status}`), counts.statuses.get(status) ?? 0)),
      ...(catalog.people.length > 0 ? [heading(t("bands.filter.players"))] : []),
      ...catalog.people.map((person) => this.row("players", person.id, shownName(person), counts.players.get(person.id) ?? 0)),
    );
    this.show();
  }

  private row(kind: BandFilterKind, id: number | SongStatus, label: string, count: number): HTMLElement {
    const set = (how: "include" | "exclude" | null): void =>
      this.change(setBandFilter(this.picked, kind, id as never, how));
    const row = element("div", "tag-filter-row band-filter-row");
    const wanted = element("label", "search-tuning-item");
    const box = element("input");
    box.type = "checkbox";
    box.addEventListener("change", () => set(box.checked ? "include" : null));
    wanted.append(box, element("span", "tag-filter-name", label), element("span", "suggest-count", String(count)));
    const not = element("button", "tag-filter-not", "≠");
    not.type = "button";
    not.title = t(`bands.filter.without.${kind}`, { name: label });
    not.setAttribute("aria-label", not.title);
    not.addEventListener("click", () => {
      const without = (this.picked[kind].exclude as Array<typeof id>).includes(id);
      set(without ? null : "exclude");
    });
    row.append(wanted, not);
    this.rows.push({ box, not, kind, id, label });
    return row;
  }

  private show(): void {
    const picked = this.rows.filter(({ kind, id }) => this.isPicked(kind, id, "include") || this.isPicked(kind, id, "exclude"));
    const only = picked.length === 1 ? picked[0] : null;
    this.summary.textContent = only
      ? `${this.isPicked(only.kind, only.id, "exclude") ? "≠ " : ""}${only.label}`
      : picked.length > 0 ? `${t("bands.filter")} (${picked.length})` : t("bands.filter");
    this.menu.classList.toggle("has-active", isBandFilterSet(this.picked));
    for (const { box, not, kind, id } of this.rows) {
      box.checked = this.isPicked(kind, id, "include");
      not.setAttribute("aria-pressed", String(this.isPicked(kind, id, "exclude")));
    }
  }

  private isPicked(kind: BandFilterKind, id: number | SongStatus, how: "include" | "exclude"): boolean {
    return (this.picked[kind][how] as Array<number | SongStatus>).includes(id);
  }
}
