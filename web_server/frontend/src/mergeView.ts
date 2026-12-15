// Merging two tracks in the timeline (bottom panel › ⊕): a bar picks the
// pair (A: the instrument kept, the winner where both play; B: the track
// filling in), names the new track and sums up what it takes; a preview row
// under the tracks shows each bar — green where one plays, red where both
// do (click: A → B → both, Shift+click: the whole section), an orange edge
// where B's notes don't all fit A's strings. Saving writes the new track
// into the file (`POST /api/score/:id/merge`); main.ts then shows it after
// A and mutes the two originals. Rules in merge.ts.

import { type EditCheck, acceptedOf } from "./fileEdit";
import { confirmFileEdit } from "./fileEditDialog";
import { t } from "./i18n";
import {
  type Choices,
  type MergeDone,
  type MergePreview,
  type MergeSaved,
  type Take,
  initialPair,
  isClash,
  mergeSummary,
  nextTake,
  previewCell,
  requestTakes,
  sectionOf,
  takeLetters,
  withTake,
} from "./merge";
import type { MergeRow } from "./timelineView";

export interface MergeDeps {
  /** The loaded score's track names (index order) and its drum tracks;
   * `null` without a score. */
  tracks(): { names: string[]; drums: ReadonlySet<number> } | null;
  /** The tracks in the order shown (13.2). */
  order(): number[];
  sessionId(): string | null;
  /** Why the merge can't be written into the file (editing off, an
   * upload); `null` when it can. */
  saveBlocked(): string | null;
  /** The form analysis' sections (0-based bars, inclusive). */
  sections(): Array<{ first: number; last: number }>;
  /** The marker on each bar (`null`: none). */
  markers(): Array<string | null>;
  /** The preview changed: draw the timeline again. */
  changed(): void;
  /** The new track is in the file: show it (`first`, `second`: the pair). */
  saved(result: MergeSaved, first: number, second: number): Promise<void>;
  toast(kind: "success" | "error" | "info", title: string, detail?: string): void;
  parseError(res: Response): Promise<{ error: string; detail: string }>;
}

export interface MergeView {
  /** The preview row while merging. */
  row(): MergeRow | null;
  /** Another score (or the same one again): stop merging. */
  scoreLoaded(): void;
}

function cssVar(name: string, fallback: string): string {
  return getComputedStyle(document.documentElement).getPropertyValue(name).trim() || fallback;
}

export function initMergeView(deps: MergeDeps): MergeView {
  const toggle = document.getElementById("timeline-merge") as HTMLButtonElement;
  const bar = document.getElementById("timeline-merge-bar")!;
  const firstSelect = document.getElementById("merge-first") as HTMLSelectElement;
  const secondSelect = document.getElementById("merge-second") as HTMLSelectElement;
  const swap = document.getElementById("merge-swap") as HTMLButtonElement;
  const nameInput = document.getElementById("merge-name") as HTMLInputElement;
  const summary = document.getElementById("merge-summary")!;
  const save = document.getElementById("merge-save") as HTMLButtonElement;
  const cancel = document.getElementById("merge-cancel") as HTMLButtonElement;

  let open = false;
  let pair: { first: number; second: number } | null = null;
  let preview: MergePreview | null = null;
  let choices: Choices = new Map<number, Take>();
  let saving = false;
  /** The latest preview asked for: an older answer is dropped. */
  let asked = 0;

  function trackName(index: number): string {
    return deps.tracks()?.names[index]?.trim() || t("setups.track", { number: index + 1 });
  }

  function fillSelects(): void {
    const tracks = deps.tracks();
    for (const select of [firstSelect, secondSelect]) {
      select.innerHTML = "";
      for (const index of deps.order()) {
        const drum = tracks?.drums.has(index) ? " 🥁" : "";
        select.append(new Option(`${index + 1}. ${trackName(index)}${drum}`, String(index)));
      }
    }
    if (pair) {
      firstSelect.value = String(pair.first);
      secondSelect.value = String(pair.second);
    }
  }

  function setOpen(next: boolean): void {
    open = next;
    bar.hidden = !open;
    toggle.setAttribute("aria-pressed", String(open));
    toggle.classList.toggle("active", open);
    if (!open) {
      preview = null;
      choices = new Map();
      asked++;
    }
    deps.changed();
  }

  function start(): void {
    const tracks = deps.tracks();
    const initial = tracks ? initialPair(deps.order(), tracks.drums) : null;
    if (!initial) {
      deps.toast("info", t("merge.needTwo"));
      return;
    }
    pair = initial;
    nameInput.value = "";
    fillSelects();
    setOpen(true);
    void loadPreview();
  }

  async function loadPreview(): Promise<void> {
    const id = deps.sessionId();
    if (!pair || !id) return;
    const request = ++asked;
    preview = null;
    choices = new Map();
    showSummary();
    deps.changed();
    try {
      const res = await fetch(`/api/score/${id}/merge/preview`, {
        method: "POST",
        headers: { "content-type": "application/json" },
        body: JSON.stringify(pair),
      });
      if (request !== asked) return;
      if (!res.ok) {
        const err = await deps.parseError(res);
        deps.toast("error", t("merge.previewFailed"), err.detail || err.error);
        showSummary();
        return;
      }
      preview = await res.json() as MergePreview;
      nameInput.placeholder = preview.name;
    } catch (e) {
      if (request !== asked) return;
      deps.toast("error", t("merge.previewFailed"), e instanceof Error ? e.message : String(e));
    }
    showSummary();
    deps.changed();
  }

  function showSummary(): void {
    const blocked = deps.saveBlocked();
    save.disabled = saving || preview === null || blocked !== null;
    save.title = blocked ?? t("merge.save.title");
    if (!preview) {
      summary.textContent = t("merge.loading");
      return;
    }
    const sum = mergeSummary(preview, choices);
    const parts = [t("merge.summary", { first: sum.firstOnly, second: sum.secondOnly, clashes: sum.clashes })];
    if (sum.clashes > 0) {
      parts.push(t("merge.summary.clashes", { first: sum.clashFirst, second: sum.clashSecond, both: sum.clashBoth }));
    }
    if (preview.refret) parts.push(t("merge.summary.refret"));
    if (sum.outOfRange > 0) parts.push(t("merge.summary.outOfRange", { count: sum.outOfRange }));
    summary.textContent = parts.join(" · ");
    summary.title = t("merge.summary.title");
  }

  function setPair(first: number, second: number): void {
    if (first === second) return;
    pair = { first, second };
    fillSelects();
    void loadPreview();
  }

  toggle.addEventListener("click", () => (open ? setOpen(false) : start()));
  cancel.addEventListener("click", () => setOpen(false));
  firstSelect.addEventListener("change", () => {
    if (!pair) return;
    const first = Number(firstSelect.value);
    // Picking B's track as A swaps them.
    setPair(first, first === pair.second ? pair.first : pair.second);
  });
  secondSelect.addEventListener("change", () => {
    if (!pair) return;
    const second = Number(secondSelect.value);
    setPair(second === pair.first ? pair.second : pair.first, second);
  });
  swap.addEventListener("click", () => {
    if (pair) setPair(pair.second, pair.first);
  });

  async function saveMerge(): Promise<void> {
    const id = deps.sessionId();
    const blocked = deps.saveBlocked();
    if (!preview || !pair || !id || saving) return;
    if (blocked) {
      deps.toast("error", t("merge.failed"), blocked);
      return;
    }
    const { first, second } = pair;
    const request = { first, second, takes: requestTakes(preview, choices), name: nameInput.value.trim() };
    const post = (path: string, body: object): Promise<Response> =>
      fetch(`/api/score/${id}${path}`, {
        method: "POST",
        headers: { "content-type": "application/json" },
        body: JSON.stringify(body),
      });
    const failed = async (res: Response): Promise<void> => {
      const err = await deps.parseError(res);
      const detail = res.status === 409 ? t("merge.conflict") : err.detail || err.error;
      deps.toast("error", t("merge.failed"), detail);
    };
    saving = true;
    showSummary();
    try {
      // A trial run first: what the save writes, other tracks that change.
      const checked = await post("/merge/check", request);
      if (!checked.ok) {
        await failed(checked);
        return;
      }
      const check = await checked.json() as EditCheck<MergeDone>;
      const details = check.dropped_notes > 0 ? [t("merge.done.dropped", { count: check.dropped_notes })] : [];
      if (!await confirmFileEdit({ title: t("merge.confirm.title", { name: check.name }), details, check })) return;
      const res = await post("/merge", { ...request, accept: acceptedOf(check) });
      if (!res.ok) {
        await failed(res);
        return;
      }
      const result = await res.json() as MergeSaved;
      setOpen(false);
      await deps.saved(result, first, second);
    } catch (e) {
      deps.toast("error", t("merge.failed"), e instanceof Error ? e.message : String(e));
    } finally {
      saving = false;
      showSummary();
    }
  }
  save.addEventListener("click", () => void saveMerge());

  function hover(index: number): string {
    if (!preview) return "";
    const bars = preview.bars[index];
    if (!bars) return "";
    const cell = previewCell(preview, choices, index);
    const words: string[] = [];
    if (cell.kind === "empty") words.push(t("merge.hover.empty"));
    else if (cell.kind === "one") words.push(bars.first ? t("merge.hover.first") : t("merge.hover.second"));
    else {
      words.push(t("merge.hover.clash", { take: t(`merge.take.${cell.take}`) }));
      if (!bars.both_fit) words.push(t("merge.hover.noBoth", { count: preview.voice_limit }));
    }
    if (cell.outOfRange) words.push(t("merge.hover.outOfRange", { count: bars.out_of_range }));
    return words.join(" · ");
  }

  function click(index: number, shift: boolean): boolean {
    const bars = preview?.bars[index];
    if (!preview || !bars || !isClash(bars)) return false;
    const take = nextTake(bars, previewCell(preview, choices, index).take);
    const targets = shift
      ? (() => {
        const section = sectionOf(preview, index, deps.sections(), deps.markers());
        return Array.from({ length: section.last - section.first + 1 }, (_, offset) => section.first + offset);
      })()
      : [index];
    choices = withTake(preview, choices, targets, take);
    showSummary();
    deps.changed();
    return true;
  }

  return {
    row() {
      if (!open || !pair) return null;
      const current = preview;
      const one = cssVar("--effort-easy", "#5aa86a");
      const clash = cssVar("--effort-very-hard", "#d4504a");
      const reach = cssVar("--effort-hard", "#d9823b");
      return {
        label: `⊕ ${t("merge.row")}`,
        badges: new Map([[pair.first, "A"], [pair.second, "B"]]),
        cell(index) {
          if (!current) return null;
          const cell = previewCell(current, choices, index);
          if (cell.kind === "empty") return null;
          const bars = current.bars[index];
          const letters = cell.kind === "clash" ? takeLetters(cell.take) : bars?.first ? "A" : "B";
          return {
            color: cell.kind === "clash" ? clash : one,
            alpha: cell.kind === "clash" ? 0.85 : 0.6,
            text: letters,
            edge: cell.outOfRange ? reach : null,
          };
        },
        hover,
        click,
      };
    },
    scoreLoaded() {
      if (open) setOpen(false);
    },
  };
}
