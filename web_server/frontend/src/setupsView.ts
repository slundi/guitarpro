// Track setups in a score tab (Part 12.3): the Tracks sidebar's "Setups"
// section (per shown track: its setups, the shown one's parts, editing),
// the part and name dialogs, the preset names above the bars (Overlays ›
// Setups, alphaTab beat text, the file's own text kept) and the block the
// print window gets above the score. Rules in setups.ts.

import { downloadText, element, labelled, postJson, textInput, toolButton } from "./domKit";
import { type Control, type ControlValue, type GearItem, controlAccepts } from "./gear";
import { t } from "./i18n";
import { type Preset, valueText } from "./preset";
import {
  type ImportReport,
  type Part,
  type PartOverride,
  SETUP_LIMITS,
  type Setup,
  type SetupFile,
  cleanPart,
  copyChoices,
  exportFileName,
  importStamp,
  importSummary,
  legend,
  overridesSummary,
  partIndexAt,
  presetName,
  resolvePart,
  setupProblem,
  setupsOfTrack,
  shownSetup,
  withPart,
} from "./setups";

/** The bits of alphaTab's model the overlay touches. */
export interface BeatLike {
  text: string | null;
}
export interface ScoreLike {
  tracks: ReadonlyArray<{ name: string; staves: ReadonlyArray<{ bars: ReadonlyArray<{ voices: ReadonlyArray<{ beats: ReadonlyArray<BeatLike> }> }> }> }>;
  masterBars: ReadonlyArray<unknown>;
}

export interface SetupsViewDeps {
  toast(kind: "success" | "error" | "info", title: string, detail?: string): void;
  apiError(res: Response): Promise<{ error: string; detail: string }>;
  score(): ScoreLike | null;
  /** Indexes of the tracks shown. */
  shownTracks(): number[];
  /** Render the score again (the overlay changed). */
  render(): void;
  /** The score's file on disk; `null` for an upload. */
  path(): string | null;
  /** The score's title (export file names). */
  title(): string;
  /** The tab's choices: track index → setup shown instead of the default. */
  choices(): Record<string, number> | null;
  setChoices(choices: Record<string, number> | null): void;
  jumpToBar(bar: number): void;
  /** The loop's first bar (0-based), where "Add a part" starts when there
   * is one; else it's the cursor's bar. */
  loopStart(): number | null;
  /** The setups or what they show changed (the timeline flags them). */
  changed?(): void;
}

export interface SetupsView {
  /** A score is being loaded: forget the last one's setups. */
  reset(): void;
  /** Its path is known: fetch its setups, the presets and the gear. */
  load(): Promise<void>;
  /** A new model (a tab switched back, a reload): put the text back on. */
  scoreLoaded(): void;
  /** The shown tracks may have changed. */
  tracksChanged(): void;
  /** The cursor or playback is at `bar` (1-based). */
  showBar(bar: number): void;
  /** The block for the print window, or `null` (overlay off, no setups). */
  printBlock(doc: Document): HTMLElement | null;
  /** The shown setups' parts (every track's), one flag per bar: the
   * timeline's header. */
  flags(): Array<{ bar: number; name: string }>;
}

const PREF_OVERLAY = "setupsOverlay";

function readOverlayPref(): boolean {
  try {
    return localStorage.getItem(PREF_OVERLAY) !== "off";
  } catch {
    return true;
  }
}

function writeOverlayPref(on: boolean): void {
  try {
    localStorage.setItem(PREF_OVERLAY, on ? "on" : "off");
  } catch {
    // Not remembered: on next time.
  }
}

export function initSetupsView(deps: SetupsViewDeps): SetupsView {
  const section = document.getElementById("setups-info")!;
  const divider = document.getElementById("setups-divider")!;
  const label = document.getElementById("setups-label")!;
  const overlayButton = document.getElementById("setups-btn") as HTMLButtonElement;
  const dialog = document.getElementById("setup-dialog")!;
  const dialogTitle = document.getElementById("setup-dialog-title")!;
  const dialogBody = document.getElementById("setup-dialog-body")!;

  let setups: Setup[] = [];
  let presetList: Preset[] = [];
  let presets = new Map<number, Preset>();
  let gear = new Map<number, GearItem>();
  let available = true;
  let loadedPath: string | null = null;
  let shownKey = "";
  let bar = 0;
  let overlay = readOverlayPref();
  /** Per model: the beats given a preset name, with their own text. */
  const originals = new WeakMap<ScoreLike, Map<BeatLike, string | null>>();
  let textShown = false;

  const trackNames = (): string[] => deps.score()?.tracks.map((track) => track.name) ?? [];
  const measures = (): number => deps.score()?.masterBars.length ?? 0;
  /** Where a new part starts (0-based): the loop's first bar, else the cursor's. */
  const partBar = (): number => Math.min(deps.loopStart() ?? bar, Math.max(measures() - 1, 0));
  const message = (error: unknown): string => (error instanceof Error ? error.message : String(error));

  // ── Overlay ───────────────────────────────────────────────────────────────

  function clearText(score: ScoreLike): void {
    const kept = originals.get(score);
    if (!kept) return;
    for (const [beat, text] of kept) beat.text = text;
    kept.clear();
  }

  /** Put each shown setup's preset names above their bars (or take them off). */
  function applyText(score: ScoreLike): boolean {
    clearText(score);
    if (!overlay || setups.length === 0) return false;
    let kept = originals.get(score);
    if (!kept) {
      kept = new Map();
      originals.set(score, kept);
    }
    const names = score.tracks.map((track) => track.name);
    const choices = deps.choices() ?? {};
    let any = false;
    score.tracks.forEach((_, index) => {
      const setup = shownSetup(setupsOfTrack(setups, index, names), choices[String(index)]);
      if (!setup) return;
      for (const part of setup.parts) {
        const beat = score.tracks[index]?.staves[0]?.bars[part.bar]?.voices[0]?.beats[0];
        if (!beat || !kept) continue;
        if (!kept.has(beat)) kept.set(beat, beat.text);
        const own = kept.get(beat);
        const name = presetName(presets, part.preset_id);
        beat.text = own ? `${name} — ${own}` : name;
        any = true;
      }
    });
    return any;
  }

  function refreshText(): void {
    deps.changed?.();
    const score = deps.score();
    if (!score) return;
    const before = textShown;
    textShown = applyText(score);
    if (before || textShown) deps.render();
  }

  function showOverlayButton(): void {
    overlayButton.classList.toggle("active", overlay);
    overlayButton.setAttribute("aria-checked", String(overlay));
  }

  overlayButton.addEventListener("click", () => {
    overlay = !overlay;
    writeOverlayPref(overlay);
    showOverlayButton();
    refreshText();
  });
  showOverlayButton();

  // ── Sidebar ───────────────────────────────────────────────────────────────

  function setChoice(trackIndex: number, setup: Setup): void {
    const choices = { ...(deps.choices() ?? {}) };
    if (setup.is_default) delete choices[String(trackIndex)];
    else choices[String(trackIndex)] = setup.id;
    deps.setChoices(Object.keys(choices).length > 0 ? choices : null);
  }

  function renderSection(): void {
    section.innerHTML = "";
    const path = deps.path();
    const score = deps.score();
    const visible = available && score !== null;
    divider.hidden = !visible;
    label.hidden = !visible;
    if (!visible) return;
    if (!path) {
      section.append(element("p", "setups-note", t("setups.diskOnly")));
      return;
    }
    const names = trackNames();
    const choices = deps.choices() ?? {};
    for (const index of deps.shownTracks()) {
      section.append(renderTrack(index, names, choices[String(index)]));
    }
  }

  function renderTrack(index: number, names: string[], choice: number | undefined): HTMLElement {
    const box = element("div", "setup-track");
    const head = element("div", "setup-track-head");
    head.append(element("span", "setup-track-name", names[index] || t("setups.track", { number: index + 1 })));
    box.append(head);
    const ofTrack = setupsOfTrack(setups, index, names);
    const setup = shownSetup(ofTrack, choice);
    const tools = element("div", "setup-tools");

    if (!setup) {
      const create = element("button", "link-button", `＋ ${t("setups.new")}`);
      create.type = "button";
      create.disabled = presetList.length === 0;
      create.title = presetList.length === 0 ? t("setups.needPreset") : "";
      create.addEventListener("click", () => openNameDialog(index, null));
      const importButton = element("button", "link-button", `⤓ ${t("transfer.import")}`);
      importButton.type = "button";
      importButton.addEventListener("click", () => void openImportDialog(index));
      const row = element("div", "setup-tools");
      row.append(create, importButton);
      box.append(row);
      if (presetList.length === 0) box.append(element("p", "setups-note", t("setups.needPreset")));
      return box;
    }

    const select = element("select", "setup-select");
    select.setAttribute("aria-label", t("setups.choose"));
    for (const candidate of ofTrack) {
      select.append(new Option(candidate.is_default ? `★ ${candidate.name}` : candidate.name, String(candidate.id)));
    }
    select.value = String(setup.id);
    select.addEventListener("change", () => {
      const picked = ofTrack.find((candidate) => String(candidate.id) === select.value);
      if (!picked) return;
      setChoice(index, picked);
      renderSection();
      refreshText();
    });
    head.append(select);

    if (!setup.is_default) {
      tools.append(toolButton("★", t("setups.makeDefault"), false, () => void makeDefault(index, setup)));
    }
    tools.append(
      toolButton("✎", t("setups.rename"), false, () => openNameDialog(index, setup)),
      toolButton("＋", t("setups.new"), false, () => openNameDialog(index, null)),
      toolButton("⤓", t("transfer.import"), false, () => void openImportDialog(index)),
      toolButton("⤒", t("transfer.export"), false, () => void exportSetup(setup, names[index] ?? "")),
      toolButton("✕", t("setups.delete"), false, () => void removeSetup(setup)),
    );
    box.append(tools);

    const list = element("ol", "setup-parts");
    const playing = partIndexAt(setup.parts, bar);
    setup.parts.forEach((part, partIndex) => {
      const item = element("li", "setup-part");
      item.classList.toggle("current", partIndex === playing);
      item.dataset.bar = String(part.bar);
      const go = element("button", "setup-part-go");
      go.type = "button";
      go.title = t("setups.goTo", { bar: part.bar + 1 });
      go.append(
        element("span", "setup-part-bar", t("setups.bar", { bar: part.bar + 1 })),
        element("span", "setup-part-preset", presetName(presets, part.preset_id)),
      );
      const changes = overridesSummary(part, presets.get(part.preset_id), gear);
      if (changes) go.append(element("span", "saved-sub setup-part-changes", changes));
      go.addEventListener("click", () => deps.jumpToBar(part.bar + 1));
      const partTools = element("span", "setup-part-tools");
      partTools.append(toolButton("✎", t("setups.part.edit"), false, () => openPartDialog(setup, partIndex)));
      if (partIndex > 0) {
        partTools.append(toolButton("✕", t("setups.part.remove"), false, () => {
          void saveSetup(setup, setup.name, setup.parts.filter((_, kept) => kept !== partIndex));
        }));
      }
      item.append(go, partTools);
      list.append(item);
    });
    box.append(list);

    const add = element("button", "link-button setup-part-add", `＋ ${t("setups.part.addAt", { bar: partBar() + 1 })}`);
    add.type = "button";
    add.addEventListener("click", () => {
      const at = partBar();
      const existing = setup.parts.findIndex((part) => part.bar === at);
      if (existing >= 0) {
        openPartDialog(setup, existing);
        return;
      }
      const from = setup.parts[partIndexAt(setup.parts, at)];
      openPartDialog(setup, null, { bar: at, preset_id: from?.preset_id ?? presetList[0]?.id ?? 0, overrides: [] });
    });
    box.append(add);
    return box;
  }

  function showCurrentParts(): void {
    section.querySelectorAll<HTMLOListElement>(".setup-parts").forEach((list) => {
      const items = [...list.querySelectorAll<HTMLLIElement>(".setup-part")];
      const parts = items.map((item) => ({ bar: Number(item.dataset.bar), preset_id: 0, overrides: [] }));
      const playing = partIndexAt(parts, bar);
      items.forEach((item, index) => item.classList.toggle("current", index === playing));
    });
    const label = `＋ ${t("setups.part.addAt", { bar: partBar() + 1 })}`;
    section.querySelectorAll<HTMLButtonElement>(".setup-part-add").forEach((button) => {
      button.textContent = label;
    });
  }

  // ── Dialogs ───────────────────────────────────────────────────────────────

  function openDialog(title: string): void {
    dialogTitle.textContent = title;
    dialogBody.innerHTML = "";
    dialog.classList.add("visible");
  }

  function closeDialog(): void {
    dialog.classList.remove("visible");
    dialogBody.innerHTML = "";
  }

  document.getElementById("setup-dialog-close")!.addEventListener("click", closeDialog);
  dialog.addEventListener("mousedown", (event) => {
    if (event.target === dialog) closeDialog();
  });
  dialog.addEventListener("keydown", (event) => {
    if (event.key === "Escape") {
      event.stopPropagation();
      closeDialog();
    }
  });

  function presetSelect(selected: number): HTMLSelectElement {
    const select = element("select");
    for (const preset of presetList) select.append(new Option(preset.name, String(preset.id)));
    if (!presets.has(selected)) select.append(new Option(t("setups.missingPreset"), String(selected)));
    select.value = String(selected);
    return select;
  }

  function dialogActions(onSave: () => void, extra?: HTMLElement): { save: HTMLButtonElement; problem: HTMLElement } {
    const problem = element("p", "gear-problem");
    problem.setAttribute("aria-live", "polite");
    const actions = element("div", "gear-actions");
    const save = element("button", undefined, t("common.save"));
    save.type = "button";
    save.addEventListener("click", onSave);
    const cancel = element("button", "secondary", t("common.cancel"));
    cancel.type = "button";
    cancel.addEventListener("click", closeDialog);
    actions.append(save, cancel);
    if (extra) {
      const spacer = element("div");
      spacer.style.flex = "1";
      actions.append(spacer, extra);
    }
    dialogBody.append(problem, actions);
    return { save, problem };
  }

  /** New setup for track `index` (`existing` null), or rename `existing`. */
  function openNameDialog(index: number, existing: Setup | null): void {
    openDialog(existing ? t("setups.rename") : t("setups.newFor", { track: trackNames()[index] || String(index + 1) }));
    let name = existing?.name ?? "";
    const nameInput = textInput(name, SETUP_LIMITS.name, (value) => {
      name = value;
      refresh();
    });
    nameInput.placeholder = t("setups.name.placeholder");
    dialogBody.append(labelled(t("gear.name"), nameInput, "gear-field gear-field-wide"));
    let preset = presetList[0]?.id ?? 0;
    if (!existing) {
      const select = presetSelect(preset);
      select.addEventListener("change", () => {
        preset = Number(select.value);
        refresh();
      });
      dialogBody.append(labelled(t("setups.firstPreset"), select, "gear-field gear-field-wide"));
    }
    const others = setupsOfTrack(setups, index, trackNames()).filter((setup) => setup.id !== existing?.id).map((setup) => setup.name);
    const parts = (): Part[] => existing?.parts ?? [{ bar: 0, preset_id: preset, overrides: [] }];
    const { save, problem } = dialogActions(() => {
      if (setupProblem(name, others, parts(), presets, measures()) !== null) return;
      closeDialog();
      if (existing) void saveSetup(existing, name.trim(), existing.parts);
      else void createSetup(index, name.trim(), preset);
    });
    function refresh(): void {
      const found = setupProblem(name, others, parts(), presets, measures());
      problem.textContent = found ?? "";
      save.disabled = found !== null;
    }
    refresh();
    nameInput.focus();
  }

  /** Edit part `partIndex` of `setup`, or a new part (`draft`). */
  function openPartDialog(setup: Setup, partIndex: number | null, draft?: Part): void {
    const original = partIndex !== null ? setup.parts[partIndex] : draft;
    if (!original) return;
    const part: Part = JSON.parse(JSON.stringify(original)) as Part;
    const first = partIndex === 0;
    openDialog(partIndex === null ? t("setups.part.new") : t("setups.part.editTitle", { bar: part.bar + 1 }));

    const row = element("div", "gear-editor-row");
    const barInput = element("input");
    barInput.type = "number";
    barInput.min = "1";
    barInput.max = String(measures());
    barInput.step = "1";
    barInput.value = String(part.bar + 1);
    barInput.disabled = first;
    barInput.title = first ? t("setups.part.firstFixed") : "";
    barInput.addEventListener("input", () => {
      part.bar = Number(barInput.value) - 1;
      refresh();
    });
    row.append(labelled(t("setups.part.bar"), barInput));
    const select = presetSelect(part.preset_id);
    select.addEventListener("change", () => {
      part.preset_id = Number(select.value);
      // Another preset: the changes made to the last one don't apply.
      part.overrides = [];
      drawOverrides();
      refresh();
    });
    row.append(labelled(t("setups.part.preset"), select));
    dialogBody.append(row);
    const overridesBox = element("div", "setup-overrides");
    dialogBody.append(overridesBox);

    const parts = (): Part[] => withPart(setup.parts, part, partIndex);
    const remove = partIndex !== null && !first ? element("button", "secondary danger", t("setups.part.remove")) : undefined;
    if (remove && partIndex !== null) {
      remove.type = "button";
      remove.addEventListener("click", () => {
        closeDialog();
        void saveSetup(setup, setup.name, setup.parts.filter((_, kept) => kept !== partIndex));
      });
    }
    const badInputs = new Set<string>();
    const { save, problem } = dialogActions(() => {
      if (refresh() !== null) return;
      closeDialog();
      void saveSetup(setup, setup.name, parts());
    }, remove);

    function refresh(): string | null {
      const others = setupsOfTrack(setups, setup.track, trackNames()).filter((other) => other.id !== setup.id).map((other) => other.name);
      const found = setupProblem(setup.name, others, parts(), presets, measures()) ?? (badInputs.size > 0 ? t("preset.problem.value") : null);
      problem.textContent = found ?? "";
      save.disabled = found !== null;
      return found;
    }

    function overrideFor(gearId: number): PartOverride {
      let entry = part.overrides.find((candidate) => candidate.gear_id === gearId);
      if (!entry) {
        entry = { gear_id: gearId, values: {} };
        part.overrides.push(entry);
      }
      return entry;
    }

    function drawOverrides(): void {
      overridesBox.innerHTML = "";
      badInputs.clear();
      const preset = presets.get(part.preset_id);
      if (!preset) return;
      const resolved = resolvePart(part, preset, gear);
      // The preset's own values (what "As preset" means), same entry order.
      const base = resolvePart({ ...part, overrides: [] }, preset, gear).entries;
      if (resolved.stale > 0) overridesBox.append(element("p", "settings-hint preset-stale", t("setups.part.stale", { count: resolved.stale })));
      overridesBox.append(element("p", "settings-hint", t("setups.part.hint")));
      resolved.entries.forEach((entry, entryIndex) => {
        if (!entry.item) return;
        const item = entry.item;
        const card = element("fieldset", "gear-control preset-entry");
        const head = element("div", "gear-editor-row");
        head.append(element("span", "preset-entry-name", item.name));
        if (entry.role === "chain") {
          const presetEntry = preset.spec.chain.find((candidate) => candidate.gear_id === item.id);
          const onOff = element("select");
          onOff.append(
            new Option(t("setups.asPreset", { value: presetEntry?.enabled === false ? t("gear.off") : t("gear.on") }), ""),
            new Option(t("gear.on"), "on"),
            new Option(t("gear.off"), "off"),
          );
          onOff.value = entry.enabledOverride ? (entry.enabled ? "on" : "off") : "";
          onOff.setAttribute("aria-label", t("preset.enabled"));
          onOff.addEventListener("change", () => {
            const override = overrideFor(item.id);
            if (onOff.value === "") delete override.enabled;
            else override.enabled = onOff.value === "on";
            refresh();
          });
          head.append(onOff);
        }
        card.append(head);
        const fields = element("div", "gear-editor-row");
        entry.values.forEach((value, valueIndex) => {
          const presetValue = base[entryIndex]?.values[valueIndex]?.value;
          fields.append(overrideField(item, value.control, value.source === "override" ? value.value : undefined, presetValue));
        });
        if (entry.values.length > 0) card.append(fields);
        overridesBox.append(card);
      });
    }

    /** A control's field: empty / "As preset" keeps the preset's value. */
    function overrideField(item: GearItem, control: Control, current: ControlValue | undefined, presetValue: ControlValue | undefined): HTMLElement {
      const id = String(control.id);
      const key = `${item.id}:${id}`;
      const presetText = presetValue === undefined ? "" : valueText(control, presetValue);
      const setValue = (value: ControlValue | undefined): void => {
        const override = overrideFor(item.id);
        if (value === undefined) delete override.values[id];
        else override.values[id] = value;
        refresh();
      };
      if (control.type === "dial") {
        const input = element("input");
        input.type = "number";
        input.min = String(control.min);
        input.max = String(control.max);
        input.step = String(control.step);
        input.placeholder = presetText;
        input.value = typeof current === "number" ? String(current) : "";
        input.addEventListener("input", () => {
          const raw = input.value.trim();
          const value = raw === "" ? undefined : Number(raw);
          const bad = value !== undefined && !controlAccepts(control, value);
          input.classList.toggle("invalid", bad);
          input.title = bad ? t("preset.dialRange", { min: control.min, max: control.max, step: control.step }) : "";
          if (bad) {
            badInputs.add(key);
            refresh();
            return;
          }
          badInputs.delete(key);
          setValue(value);
        });
        return labelled(control.unit ? `${control.name} (${control.unit})` : control.name, input);
      }
      const select = element("select");
      select.append(new Option(t("setups.asPreset", { value: presetText }), ""));
      if (control.type === "switch") {
        select.append(new Option(t("gear.on"), "on"), new Option(t("gear.off"), "off"));
        select.value = typeof current === "boolean" ? (current ? "on" : "off") : "";
        select.addEventListener("change", () => setValue(select.value === "" ? undefined : select.value === "on"));
      } else {
        for (const option of control.options) select.append(new Option(option, option));
        select.value = typeof current === "string" ? current : "";
        select.addEventListener("change", () => setValue(select.value === "" ? undefined : select.value));
      }
      return labelled(control.name, select);
    }

    drawOverrides();
    refresh();
  }

  // ── Server ────────────────────────────────────────────────────────────────

  async function failed(res: Response, title: string): Promise<void> {
    const err = await deps.apiError(res);
    deps.toast("error", title, err.detail || err.error);
  }

  function replaced(saved: Setup): void {
    setups = [...setups.filter((setup) => setup.id !== saved.id), saved];
    renderSection();
    refreshText();
  }

  async function createSetup(index: number, name: string, presetId: number): Promise<void> {
    const path = deps.path();
    if (!path) return;
    try {
      const res = await postJson("/api/setups/add", { path, track: index, name, parts: [{ bar: 0, preset_id: presetId, overrides: [] }] });
      if (!res.ok) {
        await failed(res, t("setups.saveFailed"));
        return;
      }
      const saved = await res.json() as Setup;
      setChoice(index, saved);
      replaced(saved);
    } catch (error) {
      deps.toast("error", t("setups.saveFailed"), message(error));
    }
  }

  async function saveSetup(setup: Setup, name: string, parts: Part[]): Promise<void> {
    const clean = parts.map((part) => cleanPart(part, presets.get(part.preset_id), gear));
    try {
      const res = await postJson("/api/setups/update", { id: setup.id, name, parts: clean });
      if (!res.ok) {
        await failed(res, t("setups.saveFailed"));
        return;
      }
      replaced(await res.json() as Setup);
    } catch (error) {
      deps.toast("error", t("setups.saveFailed"), message(error));
    }
  }

  async function makeDefault(index: number, setup: Setup): Promise<void> {
    try {
      const res = await postJson("/api/setups/default", { id: setup.id });
      if (!res.ok) {
        await failed(res, t("setups.saveFailed"));
        return;
      }
      const saved = await res.json() as Setup;
      // One default per stored track (the server's rule).
      setups = setups.map((other) => (other.path === saved.path && other.track === saved.track ? { ...other, is_default: other.id === saved.id } : other));
      setChoice(index, saved);
      renderSection();
    } catch (error) {
      deps.toast("error", t("setups.saveFailed"), message(error));
    }
  }

  async function removeSetup(setup: Setup): Promise<void> {
    if (!confirm(t("gear.deleteConfirm", { name: setup.name }))) return;
    try {
      const res = await postJson("/api/setups/remove", { id: setup.id });
      if (!res.ok) {
        await failed(res, t("gear.deleteFailed"));
        return;
      }
      await load();
    } catch (error) {
      deps.toast("error", t("gear.deleteFailed"), message(error));
    }
  }

  // ── Import / export (Part 12.4) ───────────────────────────────────────────

  /** Save `setup` with its presets and gear as a JSON file. */
  async function exportSetup(setup: Setup, trackName: string): Promise<void> {
    try {
      const res = await fetch(`/api/setups/export?${new URLSearchParams({ id: String(setup.id) })}`);
      if (!res.ok) {
        await failed(res, t("transfer.exportFailed"));
        return;
      }
      const document = await res.json() as unknown;
      const title = deps.title();
      await downloadText(exportFileName(title, trackName, setup.name), `${JSON.stringify(document, null, 2)}\n`);
    } catch (error) {
      deps.toast("error", t("transfer.exportFailed"), message(error));
    }
  }

  /** After an import or a copy: say what came, show the new setup. */
  async function imported(res: Response, index: number): Promise<void> {
    if (!res.ok) {
      await failed(res, t("transfer.importFailed"));
      return;
    }
    const report = await res.json() as ImportReport;
    const created = report.setups[0];
    if (created) setChoice(index, created);
    deps.toast(created ? "success" : "info", created ? t("transfer.done") : t("transfer.nothing"), importSummary(report));
    await load();
  }

  /** Copy a setup of the library onto track `index`, or import a file. */
  async function openImportDialog(index: number): Promise<void> {
    const path = deps.path();
    if (!path) return;
    openDialog(t("transfer.importFor", { track: trackNames()[index] || String(index + 1) }));
    dialogBody.append(element("p", "settings-hint", t("transfer.hint")));

    // From the library.
    const copyRow = element("div", "gear-editor-row");
    const choose = element("select");
    choose.append(new Option(t("transfer.loading"), ""));
    choose.disabled = true;
    const copyButton = element("button", undefined, t("transfer.copy"));
    copyButton.type = "button";
    copyButton.disabled = true;
    copyRow.append(labelled(t("transfer.fromLibrary"), choose, "gear-field gear-field-wide"), copyButton);
    dialogBody.append(copyRow);
    copyButton.addEventListener("click", () => {
      if (!choose.value) return;
      closeDialog();
      void (async () => {
        try {
          const res = await postJson("/api/setups/copy", { id: Number(choose.value), path, track: index, stamp: importStamp(new Date()) });
          await imported(res, index);
        } catch (error) {
          deps.toast("error", t("transfer.importFailed"), message(error));
        }
      })();
    });

    // From a file.
    const file = element("input");
    file.type = "file";
    file.accept = ".json,application/json";
    dialogBody.append(labelled(t("transfer.fromFile"), file, "gear-field gear-field-wide"));
    file.addEventListener("change", () => {
      const picked = file.files?.[0];
      if (!picked) return;
      void (async () => {
        let document: unknown;
        try {
          document = JSON.parse(await picked.text()) as unknown;
        } catch {
          deps.toast("error", t("transfer.importFailed"), t("transfer.notJson"));
          return;
        }
        closeDialog();
        try {
          const res = await postJson("/api/setups/import", { document, path, track: index, stamp: importStamp(new Date()) });
          await imported(res, index);
        } catch (error) {
          deps.toast("error", t("transfer.importFailed"), message(error));
        }
      })();
    });

    const actions = element("div", "gear-actions");
    const cancel = element("button", "secondary", t("common.cancel"));
    cancel.type = "button";
    cancel.addEventListener("click", closeDialog);
    actions.append(cancel);
    dialogBody.append(actions);

    try {
      const res = await fetch("/api/setups/files");
      const choices = res.ok ? copyChoices(await res.json() as SetupFile[]) : [];
      choose.innerHTML = "";
      if (choices.length === 0) {
        choose.append(new Option(t("transfer.noneToCopy"), ""));
        return;
      }
      for (const choice of choices) choose.append(new Option(choice.label, String(choice.id)));
      choose.disabled = false;
      copyButton.disabled = false;
    } catch {
      choose.innerHTML = "";
      choose.append(new Option(t("transfer.noneToCopy"), ""));
    }
  }

  async function load(): Promise<void> {
    const path = deps.path();
    loadedPath = path;
    if (!path) {
      setups = [];
      renderSection();
      refreshText();
      return;
    }
    try {
      const query = new URLSearchParams({ path }).toString();
      const [setupRes, presetRes, gearRes] = await Promise.all([fetch(`/api/setups?${query}`), fetch("/api/presets"), fetch("/api/gear")]);
      // Another score loaded meanwhile: its own load is coming.
      if (loadedPath !== deps.path()) return;
      if ([setupRes, presetRes, gearRes].some((res) => res.status === 503)) {
        available = false;
        setups = [];
        renderSection();
        return;
      }
      if (!setupRes.ok || !presetRes.ok || !gearRes.ok) {
        await failed([setupRes, presetRes, gearRes].find((res) => !res.ok) ?? setupRes, t("setups.loadFailed"));
        return;
      }
      available = true;
      setups = await setupRes.json() as Setup[];
      presetList = await presetRes.json() as Preset[];
      presets = new Map(presetList.map((preset) => [preset.id, preset]));
      const gearList = await gearRes.json() as GearItem[];
      gear = new Map(gearList.map((item) => [item.id, item]));
      renderSection();
      refreshText();
    } catch (error) {
      deps.toast("error", t("setups.loadFailed"), message(error));
    }
  }

  // ── Print ─────────────────────────────────────────────────────────────────

  function printBlock(doc: Document): HTMLElement | null {
    if (!overlay || setups.length === 0) return null;
    const names = trackNames();
    const choices = deps.choices() ?? {};
    const shown = deps.shownTracks().flatMap((index) => {
      const setup = shownSetup(setupsOfTrack(setups, index, names), choices[String(index)]);
      return setup ? [{ track: names[index] || String(index + 1), setup }] : [];
    });
    if (shown.length === 0) return null;
    const data = legend(shown, presets, gear);
    const make = <K extends keyof HTMLElementTagNameMap>(tag: K, text?: string, style?: string): HTMLElementTagNameMap[K] => {
      const created = doc.createElement(tag);
      if (text !== undefined) created.textContent = text;
      if (style) created.setAttribute("style", style);
      return created;
    };
    const block = make("div", undefined, "font: 11px/1.4 sans-serif; color: #000; margin: 0 0 10px; padding: 6px 8px; border: 1px solid #999; break-inside: avoid;");
    block.className = "guitar-io-setups";
    block.append(make("div", t("setups.print.title"), "font-weight: bold; font-size: 12px; margin-bottom: 4px;"));
    for (const track of data.tracks) {
      const line = make("div", undefined, "margin: 2px 0;");
      line.append(make("b", `${track.track} — ${track.setup}: `));
      line.append(doc.createTextNode(track.parts.map((part) => `${t("setups.bar", { bar: part.bar })} ${part.preset}${part.changes ? ` (${part.changes})` : ""}`).join(" · ")));
      block.append(line);
    }
    for (const preset of data.presets) {
      const item = make("div", undefined, "margin: 4px 0 0;");
      item.append(make("b", preset.name));
      item.append(doc.createTextNode(` — ${preset.lines.join(" → ")}`));
      if (preset.notes) item.append(make("div", preset.notes, "font-style: italic;"));
      block.append(item);
    }
    return block;
  }

  return {
    reset() {
      setups = [];
      loadedPath = null;
      shownKey = "";
      textShown = false;
      renderSection();
    },
    load,
    scoreLoaded() {
      const score = deps.score();
      if (score) textShown = applyText(score);
    },
    tracksChanged() {
      const key = deps.shownTracks().join(",");
      if (key === shownKey) return;
      shownKey = key;
      renderSection();
    },
    showBar(next) {
      const zeroBased = next - 1;
      if (zeroBased === bar) return;
      bar = zeroBased;
      showCurrentParts();
    },
    printBlock,
    flags() {
      const names = trackNames();
      const choices = deps.choices() ?? {};
      const byBar = new Map<number, string[]>();
      names.forEach((_, index) => {
        const setup = shownSetup(setupsOfTrack(setups, index, names), choices[String(index)]);
        for (const part of setup?.parts ?? []) {
          const name = presetName(presets, part.preset_id);
          const at = byBar.get(part.bar) ?? [];
          if (!at.includes(name)) at.push(name);
          byBar.set(part.bar, at);
        }
      });
      return [...byBar].sort(([left], [right]) => left - right).map(([at, list]) => ({ bar: at, name: list.join(" / ") }));
    },
  };
}
