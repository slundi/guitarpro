// The organizer (Roadmap-web 16.2): where each score of a folder (or of the
// library) would go in the folder layout — grouped (will move, name taken,
// guessed names, can't place, left behind) or as the folder tree it makes.
// The layout, the orphan folder and the companions option are set here (and
// kept in the user's settings); the plan follows each change. Files can be
// unticked; Move moves the ticked ones (16.3) in the background: the dialog
// shows the progress, and may be closed — a toast tells the result then, and
// opening the organizer during a run shows its progress again.

import { element, postJson } from "./domKit";
import { type MessageKey, t } from "./i18n";
import { displayPath } from "./paths";
import {
  type ApplyResult,
  type ApplyStatus,
  type GroupKind,
  LAYOUT_TOKENS,
  type NameSource,
  type NotMovedKind,
  type OrganizePlan,
  type OrganizeSettings,
  type PlanItem,
  type ResultCounts,
  type TreeFolder,
  allMovable,
  baseName,
  buildTree,
  carryChoice,
  changedSettings,
  chosenCounts,
  groupItems,
  isGuess,
  movable,
  movesOf,
  progressPercent,
  relativeTo,
  resultCounts,
  settingsOf,
} from "./organizePlan";

export type ToastKind = "success" | "error" | "info";

export interface OrganizerHooks {
  toast(kind: ToastKind, title: string, detail?: string): void;
  /** Open Edit info for `paths`; `saved` runs after a save. */
  editInfo(paths: string[], saved: () => void): void;
  /** A run ended: the page follows the files that moved. */
  moved(result: ApplyResult): void;
}

/** Rows shown per group before "Show more". */
const PAGE = 200;
/** A tree of at most this many files opens whole. */
const SMALL_TREE = 300;
/** Edit info takes at most this many files. */
const MAX_EDIT = 2000;

const GROUP_KEYS = {
  move: "organize.group.move",
  clash: "organize.group.clash",
  guessed: "organize.group.guessed",
  cannot_place: "organize.group.cannot_place",
} as const satisfies Record<GroupKind, MessageKey>;

const HINT_KEYS = {
  move: null,
  clash: "organize.hint.clash",
  guessed: "organize.hint.guessed",
  cannot_place: "organize.hint.cannot_place",
} as const satisfies Record<GroupKind, MessageKey | null>;

const KIND_KEYS = {
  changed: "organize.kind.changed",
  missing: "organize.kind.missing",
  invalid: "organize.kind.invalid",
  io: "organize.kind.io",
} as const satisfies Record<NotMovedKind, MessageKey>;

/** How often a run's status is asked for. */
const POLL_MS = 400;
/** Rows of a result list shown. */
const RESULT_ROWS = 200;

const dialog = (): HTMLElement => document.getElementById("organize-dialog")!;
const body = (): HTMLElement => document.getElementById("organize-dialog-body")!;
const heading = (): HTMLElement => document.getElementById("organize-dialog-title")!;

let openSeq = 0;
let closeHandlerSet = false;

/** Whether the organizer is shown (the page's shortcuts stay quiet). */
export function isOrganizerOpen(): boolean {
  return document.getElementById("organize-dialog")?.classList.contains("visible") ?? false;
}

function closeDialog(): void {
  openSeq += 1;
  dialog().classList.remove("visible");
  body().textContent = "";
}

function setUpClose(): void {
  if (closeHandlerSet) return;
  closeHandlerSet = true;
  document.getElementById("organize-dialog-close")!.addEventListener("click", closeDialog);
  dialog().addEventListener("keydown", (event) => {
    if (event.key === "Escape") {
      event.stopPropagation();
      closeDialog();
    }
  });
  dialog().addEventListener("mousedown", (event) => {
    if (event.target === dialog()) closeDialog();
  });
}

async function errorOf(res: Response): Promise<{ error: string; detail: string }> {
  try {
    const parsed = await res.json() as { error?: string; detail?: string };
    return { error: parsed.error ?? res.statusText, detail: parsed.detail ?? "" };
  } catch {
    return { error: res.statusText, detail: "" };
  }
}

function titleOf(scope: string | null): string {
  return scope ? t("organize.title.folder", { name: baseName(scope) }) : t("organize.title.library");
}

/** Open the organizer for the folder `scope` (the library when `null`);
 * during a run, its progress. */
export function openOrganizer(scope: string | null, hooks: OrganizerHooks): void {
  setUpClose();
  openSeq += 1;
  heading().textContent = titleOf(scope);
  dialog().classList.add("visible");
  const organizer = new Organizer(scope, hooks, openSeq);
  void organizer.start();
}

// ── The run, watched whether the dialog is open or not ─────────────────────

let watching = false;
let watchHooks: OrganizerHooks | null = null;
/** The open organizer showing the run. */
let runView: Organizer | null = null;

async function fetchStatus(): Promise<ApplyStatus | null> {
  try {
    const res = await fetch("/api/organize/status");
    return res.ok ? await res.json() as ApplyStatus : null;
  } catch {
    return null;
  }
}

/** Follow the run until it ends, then tell the page (and the user). */
function watchRun(hooks: OrganizerHooks): void {
  watchHooks = hooks;
  if (watching) return;
  watching = true;
  void (async () => {
    let failures = 0;
    for (;;) {
      await new Promise((resolve) => setTimeout(resolve, POLL_MS));
      const status = await fetchStatus();
      if (!status) {
        // The server went away for long: stop asking (opening the
        // organizer again asks again).
        failures += 1;
        if (failures >= 50) break;
        continue;
      }
      failures = 0;
      const view = runView?.live ? runView : null;
      if (status.running) {
        view?.showProgress(status);
        continue;
      }
      if (status.result) runEnded(status.result, view);
      break;
    }
    watching = false;
  })();
}

function runEnded(result: ApplyResult, view: Organizer | null): void {
  watchHooks?.moved(result);
  if (view) {
    view.showResult(result);
    return;
  }
  const counts = resultCounts(result);
  const kind: ToastKind = counts.failed > 0 ? "error" : counts.skipped > 0 || result.cancelled ? "info" : "success";
  watchHooks?.toast(kind, t(result.cancelled ? "organize.toast.cancelled" : "organize.toast.done"), resultLines(counts).join(" · "));
}

/** A result in short lines ("12 files moved", "1 not moved"…). */
function resultLines(counts: ResultCounts): string[] {
  const lines = [t("organize.result.moved", { count: counts.moved })];
  const extra = [
    [counts.renamed, "organize.result.renamed"],
    [counts.skipped, "organize.result.skipped"],
    [counts.failed, "organize.result.failed"],
    [counts.warnings, "organize.result.warnings"],
    [counts.removedFolders, "organize.result.removed"],
    [counts.keptFolders, "organize.result.kept"],
  ] as const;
  for (const [count, key] of extra) if (count > 0) lines.push(t(key, { count }));
  return lines;
}

/** Pick up a run going on (the page was loaded during one). */
export async function resumeOrganizer(hooks: OrganizerHooks): Promise<void> {
  const status = await fetchStatus();
  if (status?.running) watchRun(hooks);
}

/** One open of the organizer. */
class Organizer {
  private plan: OrganizePlan | null = null;
  private chosen = new Set<string>();
  private view: "list" | "tree" = "list";
  private planSeq = 0;
  private settingsTimer: ReturnType<typeof setTimeout> | null = null;

  private readonly layoutInput = element("input");
  private readonly orphanInput = element("input");
  private readonly companionsBox = element("input");
  private readonly settingsError = element("div", "org-settings-error");
  private readonly summary = element("div", "org-summary");
  private readonly content = element("div", "org-view");
  private readonly status = element("div", "meta-status");
  private readonly moveButton = element("button", "meta-primary");
  private readonly moveNote = element("span", "org-move-note");
  private readonly listButton = element("button", "org-view-btn", t("organize.view.list"));
  private readonly treeButton = element("button", "org-view-btn", t("organize.view.tree"));

  constructor(
    private readonly scope: string | null,
    private readonly hooks: OrganizerHooks,
    private readonly seq: number,
  ) {}

  get live(): boolean {
    return this.seq === openSeq;
  }

  /** The progress of a run going on, else the plan. */
  async start(): Promise<void> {
    body().textContent = "";
    body().append(element("p", "meta-note", t("organize.planning")));
    const status = await fetchStatus();
    if (!this.live) return;
    if (status?.running) {
      this.showProgress(status);
      watchRun(this.hooks);
      return;
    }
    this.build();
    await this.load();
  }

  build(): void {
    const root = body();
    root.textContent = "";
    heading().textContent = titleOf(this.scope);
    root.append(this.settingsForm(), this.summary, this.toolbar(), this.content, this.status, this.footer());
    this.content.textContent = t("organize.planning");
  }

  /** A path as shown: under the library root when the plan says it. */
  private shown(path: string): string {
    return this.plan ? relativeTo(this.plan.root, path) : displayPath(path);
  }

  // ── Moving ───────────────────────────────────────────────────────────────

  private async startMove(): Promise<void> {
    if (!this.plan) return;
    const moves = movesOf(this.plan.items, this.chosen);
    if (moves.length === 0) return;
    this.moveButton.disabled = true;
    try {
      const res = await postJson("/api/organize/apply", { path: this.plan.scope, moves });
      if (!this.live) return;
      if (!res.ok) {
        const err = await errorOf(res);
        this.status.textContent = `${t("organize.moveFailed")}: ${err.error} ${err.detail}`;
        this.updateFooter();
        return;
      }
      this.showProgress(await res.json() as ApplyStatus);
      watchRun(this.hooks);
    } catch (e) {
      if (!this.live) return;
      this.status.textContent = `${t("organize.moveFailed")}: ${e instanceof Error ? e.message : String(e)}`;
      this.updateFooter();
    }
  }

  private progressBar: HTMLProgressElement | null = null;
  private progressText: HTMLElement | null = null;
  private progressFile: HTMLElement | null = null;

  /** The run's progress, with Cancel (built on first call, then updated). */
  showProgress(status: ApplyStatus): void {
    runView = this;
    if (!this.progressBar || !this.progressBar.isConnected) {
      heading().textContent = t("organize.moving");
      const root = body();
      root.textContent = "";
      const box = element("div", "org-progress");
      this.progressBar = element("progress", "org-progress-bar");
      this.progressBar.max = 100;
      this.progressText = element("div", "org-progress-count");
      this.progressFile = element("div", "org-progress-file");
      box.append(this.progressBar, this.progressText, this.progressFile, element("p", "meta-note", t("organize.keepsGoing")));
      const row = element("div", "meta-actions org-footer");
      const cancel = element("button", "org-cancel", t("common.cancel"));
      cancel.type = "button";
      cancel.addEventListener("click", () => {
        cancel.disabled = true;
        cancel.textContent = t("organize.cancelling");
        void postJson("/api/organize/cancel", {}).catch(() => undefined);
      });
      const close = element("button", "", t("common.close"));
      close.type = "button";
      close.addEventListener("click", closeDialog);
      row.append(element("div", "meta-spacer"), cancel, close);
      root.append(box, row);
    }
    this.progressBar.value = progressPercent(status);
    if (this.progressText) this.progressText.textContent = t("organize.progress", { done: status.done, total: status.total });
    if (this.progressFile) this.progressFile.textContent = status.current ? this.shown(status.current) : "";
  }

  /** What the run did, with Close and Plan again. */
  showResult(result: ApplyResult): void {
    runView = null;
    this.progressBar = null;
    heading().textContent = titleOf(this.scope);
    const root = body();
    root.textContent = "";
    const box = element("div", "org-result");
    box.append(element("h3", "org-result-title", t(result.cancelled ? "organize.toast.cancelled" : "organize.result.done")));
    if (result.cancelled) box.append(element("p", "org-note", t("organize.result.cancelled")));
    const lines = element("ul", "org-result-lines");
    for (const line of resultLines(resultCounts(result))) lines.append(element("li", "", line));
    box.append(lines);

    this.resultList(box, t("organize.list.notMoved"), result.not_moved, (file) =>
      this.resultRow(`${this.shown(file.path)} — ${t(KIND_KEYS[file.kind])}`, file.detail), true);
    this.resultList(box, t("organize.list.renamed"), result.moved.filter((file) => file.renamed), (file) =>
      this.resultRow(`${this.shown(file.path)} → ${this.shown(file.new_path)}`, file.new_path));
    this.resultList(box, t("organize.list.warnings"), result.moved.filter((file) => (file.warnings?.length ?? 0) > 0), (file) =>
      this.resultRow(`${this.shown(file.new_path)}: ${(file.warnings ?? []).join(" · ")}`, file.new_path));
    this.resultList(box, t("organize.list.kept"), result.kept_folders, (folder) => this.resultRow(this.shown(folder), folder));

    const row = element("div", "meta-actions org-footer");
    const again = element("button", "", t("organize.planAgain"));
    again.type = "button";
    // A fresh open: its form and toolbar are built once.
    again.addEventListener("click", () => openOrganizer(this.scope, this.hooks));
    const close = element("button", "meta-primary", t("common.close"));
    close.type = "button";
    close.addEventListener("click", closeDialog);
    row.append(element("div", "meta-spacer"), again, close);
    root.append(box, row);
  }

  private resultList<T>(into: HTMLElement, title: string, items: readonly T[], row: (item: T) => HTMLElement, open = false): void {
    if (items.length === 0) return;
    const box = element("details", "org-group org-result-list");
    box.open = open;
    box.append(element("summary", "org-group-head", `${title} (${items.length})`));
    for (const item of items.slice(0, RESULT_ROWS)) box.append(row(item));
    const rest = items.length - RESULT_ROWS;
    if (rest > 0) box.append(element("div", "org-hint", t("organize.list.more", { count: rest })));
    into.append(box);
  }

  private resultRow(text: string, title: string): HTMLElement {
    const row = element("div", "org-result-row", text);
    row.title = title;
    return row;
  }

  // ── Settings ─────────────────────────────────────────────────────────────

  private settingsForm(): HTMLElement {
    const form = element("form", "meta-form org-settings");
    form.addEventListener("submit", (event) => {
      event.preventDefault();
      void this.applySettings();
    });
    const field = (label: string, input: HTMLInputElement, hint: string): void => {
      const row = element("label", "meta-field");
      const control = element("span", "meta-field-control");
      input.type = "text";
      input.spellcheck = false;
      input.addEventListener("input", () => this.scheduleSettings());
      control.append(input);
      row.append(element("span", "meta-field-label", label), control, element("span", "meta-field-hint", hint));
      form.append(row);
    };
    field(t("organize.layout"), this.layoutInput, t("organize.layout.hint", { tokens: LAYOUT_TOKENS.map((token) => `{${token}}`).join(" ") }));
    field(t("organize.orphanFolder"), this.orphanInput, t("organize.orphanFolder.hint"));
    const check = element("label", "meta-check org-companions");
    this.companionsBox.type = "checkbox";
    this.companionsBox.addEventListener("change", () => void this.applySettings());
    check.append(this.companionsBox, element("span", "", t("organize.companions")));
    form.append(check, this.settingsError);
    this.settingsError.hidden = true;
    return form;
  }

  private fillSettings(settings: OrganizeSettings): void {
    // Not while the user types in it.
    if (document.activeElement !== this.layoutInput) this.layoutInput.value = settings.layout_pattern;
    if (document.activeElement !== this.orphanInput) this.orphanInput.value = settings.orphan_folder;
    this.companionsBox.checked = settings.move_companions;
  }

  private scheduleSettings(): void {
    if (this.settingsTimer) clearTimeout(this.settingsTimer);
    this.settingsTimer = setTimeout(() => void this.applySettings(), 600);
  }

  /** Keep the changed settings, then plan again; a refused one is shown. */
  private async applySettings(): Promise<void> {
    if (this.settingsTimer) clearTimeout(this.settingsTimer);
    if (!this.plan) return;
    const changed = changedSettings(settingsOf(this.plan), {
      layout_pattern: this.layoutInput.value,
      orphan_folder: this.orphanInput.value,
      move_companions: this.companionsBox.checked,
    });
    if (Object.keys(changed).length === 0) {
      this.settingsError.hidden = true;
      return;
    }
    try {
      const res = await postJson("/api/settings", changed);
      if (!this.live) return;
      if (!res.ok) {
        const err = await errorOf(res);
        this.settingsError.textContent = `${err.error}: ${err.detail}`;
        this.settingsError.hidden = false;
        return;
      }
    } catch (e) {
      if (!this.live) return;
      this.settingsError.textContent = e instanceof Error ? e.message : String(e);
      this.settingsError.hidden = false;
      return;
    }
    this.settingsError.hidden = true;
    await this.load();
  }

  // ── The plan ─────────────────────────────────────────────────────────────

  async load(): Promise<void> {
    const seq = ++this.planSeq;
    this.status.textContent = t("organize.planning");
    this.content.classList.add("busy");
    try {
      const res = await postJson("/api/organize/plan", this.scope ? { path: this.scope } : {});
      if (seq !== this.planSeq || !this.live) return;
      if (!res.ok) {
        const err = await errorOf(res);
        this.status.textContent = `${t("organize.planFailed")}: ${err.error} ${err.detail}`;
        return;
      }
      const plan = await res.json() as OrganizePlan;
      if (seq !== this.planSeq || !this.live) return;
      this.chosen = this.plan ? carryChoice(this.plan.items, this.chosen, plan.items) : allMovable(plan.items);
      this.plan = plan;
      this.status.textContent = "";
      if (plan.scope === plan.root) heading().textContent = t("organize.title.library");
      this.fillSettings(settingsOf(plan));
      this.render();
    } catch (e) {
      if (seq === this.planSeq && this.live) {
        this.status.textContent = `${t("organize.planFailed")}: ${e instanceof Error ? e.message : String(e)}`;
      }
    } finally {
      if (seq === this.planSeq && this.live) this.content.classList.remove("busy");
    }
  }

  private render(): void {
    const plan = this.plan;
    if (!plan) return;
    this.renderSummary(plan);
    this.content.textContent = "";
    if (plan.items.length === 0 && plan.left_behind.length === 0) {
      this.content.append(element("p", "meta-note", t("organize.nothing")));
    } else if (this.view === "list") {
      this.renderList(plan);
    } else {
      this.renderTree(plan);
    }
    this.updateFooter();
  }

  private renderSummary(plan: OrganizePlan): void {
    const counts = plan.counts;
    const parts = [
      t("organize.count.moves", { count: counts.moves + counts.clashes }),
      t("organize.count.inPlace", { count: counts.in_place }),
    ];
    if (counts.guessed > 0) parts.push(t("organize.count.guessed", { count: counts.guessed }));
    if (counts.cannot_place > 0) parts.push(t("organize.count.cannotPlace", { count: counts.cannot_place }));
    if (counts.companions > 0) parts.push(t("organize.count.companions", { count: counts.companions }));
    if (counts.left_behind > 0) parts.push(t("organize.count.leftBehind", { count: counts.left_behind }));
    this.summary.textContent = parts.join(" · ");
    if (!plan.library_counted) this.summary.append(element("div", "org-note", t("organize.notCounted")));
  }

  private toolbar(): HTMLElement {
    const bar = element("div", "org-toolbar");
    for (const [button, view] of [[this.listButton, "list"], [this.treeButton, "tree"]] as const) {
      button.type = "button";
      button.setAttribute("aria-pressed", String(this.view === view));
      button.addEventListener("click", () => {
        this.view = view;
        this.listButton.setAttribute("aria-pressed", String(view === "list"));
        this.treeButton.setAttribute("aria-pressed", String(view === "tree"));
        this.render();
      });
      bar.append(button);
    }
    return bar;
  }

  // ── List ─────────────────────────────────────────────────────────────────

  private renderList(plan: OrganizePlan): void {
    for (const group of groupItems(plan.items)) {
      const box = element("details", `org-group org-group-${group.kind}`);
      box.open = true;
      const summary = element("summary", "org-group-head");
      const movableItems = group.items.filter(movable);
      if (movableItems.length > 0) {
        const all = element("input", "org-group-check");
        all.type = "checkbox";
        all.setAttribute("aria-label", t("organize.allGroup"));
        all.dataset.group = group.kind;
        all.addEventListener("click", (event) => event.stopPropagation());
        all.addEventListener("change", () => {
          for (const item of movableItems) this.setChosen(item.path, all.checked);
          this.syncChecks();
        });
        summary.append(all);
      }
      summary.append(element("span", "org-group-title", `${t(GROUP_KEYS[group.kind])} (${group.items.length})`));
      if (group.kind === "guessed" || group.kind === "cannot_place") {
        const fix = element("button", "link-button org-fix", t("organize.fix"));
        fix.type = "button";
        fix.title = t("organize.fix.title");
        fix.addEventListener("click", (event) => {
          event.preventDefault();
          this.hooks.editInfo(group.items.slice(0, MAX_EDIT).map((item) => item.path), () => void this.load());
        });
        summary.append(fix);
      }
      box.append(summary);
      const hint = HINT_KEYS[group.kind];
      if (hint) box.append(element("div", "org-hint", t(hint)));
      this.appendRows(box, group.items, 0);
      this.content.append(box);
    }
    if (plan.left_behind.length > 0) {
      const box = element("details", "org-group org-group-left");
      box.append(element("summary", "org-group-head", `${t("organize.group.leftBehind")} (${plan.left_behind.length})`));
      box.append(element("div", "org-hint", t("organize.hint.leftBehind")));
      for (const path of plan.left_behind) box.append(element("div", "org-left", relativeTo(plan.scope, path)));
      this.content.append(box);
    }
    this.syncChecks();
  }

  /** Rows `from`…`from + PAGE` of `items`, then "Show more". */
  private appendRows(box: HTMLElement, items: PlanItem[], from: number): void {
    for (const item of items.slice(from, from + PAGE)) box.append(this.row(item));
    const rest = items.length - from - PAGE;
    if (rest <= 0) return;
    const more = element("button", "link-button org-more", t("organize.showMore", { count: Math.min(rest, PAGE) }));
    more.type = "button";
    more.addEventListener("click", () => {
      more.remove();
      this.appendRows(box, items, from + PAGE);
      this.syncChecks();
    });
    box.append(more);
  }

  private row(item: PlanItem): HTMLElement {
    const plan = this.plan;
    const row = element("div", "org-row");
    row.dataset.score = item.path;
    if (movable(item)) {
      const box = element("input", "org-check");
      box.type = "checkbox";
      box.dataset.score = item.path;
      box.setAttribute("aria-label", baseName(item.path));
      box.addEventListener("change", () => {
        this.setChosen(item.path, box.checked);
        this.syncChecks();
      });
      row.append(box);
    } else {
      row.append(element("span", "org-check-space"));
    }
    const paths = element("div", "org-paths");
    const base = item.outside_scope ? plan?.root ?? "" : plan?.scope ?? "";
    paths.append(element("div", "org-from", relativeTo(base, item.path)));
    const target = element("div", "org-to");
    target.textContent = item.new_path ? `→ ${relativeTo(plan?.root ?? "", item.new_path)}` : t("organize.noArtist");
    for (const tag of this.tags(item)) target.append(tag);
    paths.append(target);
    for (const companion of item.companions ?? []) {
      paths.append(element("div", "org-companion", `+ ${baseName(companion.path)} → ${relativeTo(plan?.root ?? "", companion.new_path)}`));
    }
    row.append(paths);
    row.title = displayPath(item.path);
    return row;
  }

  private tags(item: PlanItem): HTMLElement[] {
    const tags: HTMLElement[] = [];
    const tag = (text: string, title: string, className = ""): void => {
      const span = element("span", `org-tag ${className}`.trim(), text);
      span.title = title;
      tags.push(span);
    };
    if (item.orphan) tag(t("organize.tag.orphan"), t("organize.tag.orphan.title"));
    if (item.outside_scope) tag(t("organize.tag.outside"), t("organize.tag.outside.title"));
    if (item.long_path) tag(t("organize.tag.long"), t("organize.tag.long.title"), "org-tag-warn");
    const from = (source: NameSource): string => (source === "folder" ? t("organize.from.folder") : t("organize.from.fileName"));
    if (item.sources.artist && isGuess(item.sources.artist)) {
      tag(t("organize.guess.artist", { name: item.names.artist ?? "", from: from(item.sources.artist) }), "", "org-tag-guess");
    }
    if (item.sources.title && isGuess(item.sources.title)) {
      tag(t("organize.guess.title", { name: item.names.title ?? "", from: from(item.sources.title) }), "", "org-tag-guess");
    }
    return tags;
  }

  // ── Tree ─────────────────────────────────────────────────────────────────

  private renderTree(plan: OrganizePlan): void {
    const tree = buildTree(plan);
    if (tree.count === 0) {
      this.content.append(element("p", "meta-note", t("organize.treeEmpty")));
      return;
    }
    const top = element("div", "org-tree");
    // Letters and artists open (all of it when small); deeper folders open
    // on demand.
    const openDepth = tree.count <= SMALL_TREE ? Number.POSITIVE_INFINITY : 2;
    this.appendFolderContents(top, tree, plan, 0, openDepth);
    this.content.append(top);
    this.syncChecks();
  }

  private appendFolderContents(into: HTMLElement, folder: TreeFolder, plan: OrganizePlan, depth: number, openDepth: number): void {
    const open = depth < openDepth;
    for (const child of folder.folders) {
      const box = element("details", "org-folder");
      box.append(element("summary", "", `📁 ${child.name} (${child.count})`));
      const inner = element("div", "org-folder-inner");
      box.append(inner);
      // Built when first opened: a library makes a big tree.
      let filled = false;
      const fill = (): void => {
        if (filled) return;
        filled = true;
        this.appendFolderContents(inner, child, plan, depth + 1, openDepth);
        this.syncChecks();
      };
      box.addEventListener("toggle", () => {
        if (box.open) fill();
      });
      if (open) {
        box.open = true;
        fill();
      }
      into.append(box);
    }
    for (const file of folder.files) {
      const row = element("div", file.companion ? "org-tree-file org-tree-companion" : "org-tree-file");
      row.dataset.score = file.score;
      if (file.companion) {
        row.append(element("span", "org-check-space", "↳"));
      } else {
        const box = element("input", "org-check");
        box.type = "checkbox";
        box.dataset.score = file.score;
        box.setAttribute("aria-label", file.name);
        box.addEventListener("change", () => {
          this.setChosen(file.score, box.checked);
          this.syncChecks();
        });
        row.append(box);
      }
      row.append(element("span", "org-tree-name", file.name), element("span", "org-tree-from", `← ${relativeTo(plan.scope, file.from)}`));
      row.title = file.from;
      into.append(row);
    }
  }

  // ── Choice and footer ────────────────────────────────────────────────────

  private setChosen(path: string, on: boolean): void {
    if (on) this.chosen.add(path);
    else this.chosen.delete(path);
  }

  /** Checkboxes, dimmed rows, group boxes and the Move button follow the choice. */
  private syncChecks(): void {
    this.content.querySelectorAll<HTMLInputElement>("input.org-check").forEach((box) => {
      box.checked = this.chosen.has(box.dataset.score ?? "");
    });
    this.content.querySelectorAll<HTMLElement>("[data-score]:not(input)").forEach((row) => {
      const path = row.dataset.score ?? "";
      const item = this.plan?.items.find((entry) => entry.path === path);
      row.classList.toggle("off", item !== undefined && movable(item) && !this.chosen.has(path));
    });
    if (this.plan) {
      for (const group of groupItems(this.plan.items)) {
        const all = this.content.querySelector<HTMLInputElement>(`input.org-group-check[data-group="${group.kind}"]`);
        if (!all) continue;
        const paths = group.items.filter(movable).map((item) => item.path);
        const ticked = paths.filter((path) => this.chosen.has(path)).length;
        all.checked = ticked === paths.length && paths.length > 0;
        all.indeterminate = ticked > 0 && ticked < paths.length;
      }
    }
    this.updateFooter();
  }

  private footer(): HTMLElement {
    const row = element("div", "meta-actions org-footer");
    row.append(element("span", "org-undo", t("organize.noUndo")), element("div", "meta-spacer"), this.moveNote);
    const close = element("button", "", t("common.close"));
    close.type = "button";
    close.addEventListener("click", closeDialog);
    this.moveButton.type = "button";
    this.moveButton.addEventListener("click", () => void this.startMove());
    row.append(close, this.moveButton);
    this.updateFooter();
    return row;
  }

  private updateFooter(): void {
    const counts = this.plan ? chosenCounts(this.plan.items, this.chosen) : { scores: 0, companions: 0 };
    this.moveButton.textContent = t("organize.move", { count: counts.scores });
    this.moveButton.disabled = counts.scores === 0;
    this.moveNote.textContent = counts.companions > 0 ? t("organize.withCompanions", { count: counts.companions }) : "";
  }
}
