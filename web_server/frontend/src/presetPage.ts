// 🎛 Gear › Presets (Part 12.2): the presets listed on the left, the
// selected (or new) one's editor on the right — an optional instrument and
// an ordered effect chain from the gear, with the control values the preset
// sets (empty: the gear's default). Rules in preset.ts. Like the gear
// editor, typing only updates the model; structural changes redraw.

import { element, labelled, postJson, textInput, toolButton } from "./domKit";
import { type Control, type ControlValue, type GearItem, controlAccepts, controlDefault, kindLabel } from "./gear";
import { t } from "./i18n";
import {
  PRESET_LIMITS,
  type Preset,
  type PresetGear,
  type PresetSpec,
  chainChoices,
  cleanSpec,
  clonePresetSpec,
  copyPresetName,
  emptyPresetSpec,
  entryFor,
  entrySummary,
  instrumentChoices,
  presetProblem,
  presetSubtitle,
  resolveEntry,
  sortPresets,
  valueText,
} from "./preset";
import { type SetupFile, presetUses } from "./setups";

export interface PresetPageDeps {
  toast(kind: "success" | "error" | "info", title: string, detail?: string): void;
  apiError(res: Response): Promise<{ error: string; detail: string }>;
}

export interface PresetPage {
  /** Fetch the gear and the presets again (the editor keeps its work). */
  refresh(): Promise<void>;
}

interface Editing {
  id: number | null;
  name: string;
  spec: PresetSpec;
  dirty: boolean;
}

export function initPresetPage(deps: PresetPageDeps): PresetPage {
  const list = document.getElementById("preset-list")!;
  const editor = document.getElementById("preset-editor")!;
  const placeholder = document.getElementById("preset-placeholder")!;
  const unavailable = document.getElementById("preset-unavailable")!;
  const addButton = document.getElementById("preset-add") as HTMLButtonElement;

  let gear: GearItem[] = [];
  let gearById = new Map<number, GearItem>();
  let presets: Preset[] = [];
  let editing: Editing | null = null;
  /** Value fields holding what their control can't take ("entry:control"). */
  const badInputs = new Set<string>();
  let problemLine: HTMLElement | null = null;
  let saveButton: HTMLButtonElement | null = null;

  function problem(): string | null {
    if (!editing) return null;
    const current = editing;
    const others = presets.filter((preset) => preset.id !== current.id);
    const found = presetProblem(current.name, current.spec, gearById, others);
    if (found) return found;
    return badInputs.size > 0 ? t("preset.problem.value") : null;
  }

  function refreshStatus(): void {
    const found = problem();
    if (problemLine) problemLine.textContent = found ?? "";
    if (saveButton) saveButton.disabled = found !== null || !editing?.dirty;
  }

  function changed(): void {
    if (!editing) return;
    editing.dirty = true;
    refreshStatus();
  }

  function discardOk(): boolean {
    return !editing?.dirty || confirm(t("gear.discardConfirm"));
  }

  // ── List ──────────────────────────────────────────────────────────────────

  function renderList(): void {
    list.innerHTML = "";
    if (presets.length === 0) {
      list.append(element("p", "panel-note", t("preset.none")));
      return;
    }
    for (const preset of sortPresets(presets)) {
      const row = element("button", "gear-row");
      row.type = "button";
      const active = editing?.id === preset.id;
      row.classList.toggle("active", active);
      row.setAttribute("aria-pressed", String(active));
      row.append(element("span", "gear-row-name", preset.name), element("span", "saved-sub", presetSubtitle(preset, gearById)));
      row.addEventListener("click", () => {
        if (editing?.id === preset.id || !discardOk()) return;
        edit(preset);
      });
      list.append(row);
    }
  }

  function edit(preset: Preset): void {
    badInputs.clear();
    editing = { id: preset.id, name: preset.name, spec: clonePresetSpec(preset.spec), dirty: false };
    renderList();
    renderEditor();
  }

  function startNew(): void {
    if (!discardOk()) return;
    badInputs.clear();
    editing = { id: null, name: "", spec: emptyPresetSpec(), dirty: false };
    renderList();
    renderEditor();
  }

  function close(): void {
    badInputs.clear();
    editing = null;
    renderList();
    renderEditor();
  }

  /** Redraw after a structural change (field keys shift: start clean). */
  function restructure(): void {
    if (!editing) return;
    badInputs.clear();
    editing.dirty = true;
    renderEditor();
  }

  // ── Editor ────────────────────────────────────────────────────────────────

  function renderEditor(): void {
    editor.innerHTML = "";
    problemLine = null;
    saveButton = null;
    editor.hidden = editing === null;
    placeholder.hidden = editing !== null;
    if (!editing) return;
    const current = editing;

    editor.append(element("h2", "gear-editor-title", current.id === null ? t("preset.new") : current.name));
    const nameInput = textInput(current.name, PRESET_LIMITS.name, (value) => {
      current.name = value;
      changed();
    });
    nameInput.placeholder = t("preset.name.placeholder");
    editor.append(labelled(t("gear.name"), nameInput, "gear-field gear-field-wide"));

    if (gear.length === 0) editor.append(element("p", "settings-hint", t("preset.noGear")));

    // Instrument.
    const instrumentSection = element("section", "gear-controls");
    instrumentSection.append(element("span", "gear-field-label", t("preset.instrument")));
    const instrumentSelect = element("select");
    instrumentSelect.append(new Option(t("preset.instrument.none"), ""));
    for (const item of instrumentChoices(gear)) {
      instrumentSelect.append(new Option(`${item.name} — ${kindLabel(item.kind)}`, String(item.id)));
    }
    instrumentSelect.value = current.spec.instrument ? String(current.spec.instrument.gear_id) : "";
    instrumentSelect.addEventListener("change", () => {
      const item = gearById.get(Number(instrumentSelect.value));
      current.spec.instrument = item ? entryFor(item) : null;
      restructure();
    });
    instrumentSection.append(instrumentSelect);
    if (current.spec.instrument) instrumentSection.append(renderEntry(current, current.spec.instrument, "instrument", null));
    editor.append(instrumentSection);

    // Chain.
    const chainSection = element("section", "gear-controls");
    chainSection.append(element("span", "gear-field-label", t("preset.chain")));
    if (current.spec.chain.length === 0) chainSection.append(element("p", "settings-hint", t("preset.chain.none")));
    current.spec.chain.forEach((entry, index) => chainSection.append(renderEntry(current, entry, `chain${index}`, index)));
    const choices = chainChoices(gear, current.spec);
    if (choices.length > 0 && current.spec.chain.length < PRESET_LIMITS.chain) {
      const addSelect = element("select", "preset-chain-add");
      addSelect.append(new Option(`＋ ${t("preset.chain.add")}`, ""));
      for (const item of choices) addSelect.append(new Option(`${item.name} — ${kindLabel(item.kind)}`, String(item.id)));
      addSelect.setAttribute("aria-label", t("preset.chain.add"));
      addSelect.addEventListener("change", () => {
        const item = gearById.get(Number(addSelect.value));
        if (!item) return;
        current.spec.chain.push(entryFor(item));
        restructure();
      });
      chainSection.append(addSelect);
    }
    editor.append(chainSection);

    const notes = element("textarea");
    notes.rows = 2;
    notes.maxLength = PRESET_LIMITS.notes;
    notes.value = current.spec.notes;
    notes.addEventListener("input", () => {
      current.spec.notes = notes.value;
      changed();
    });
    editor.append(labelled(t("gear.notes"), notes, "gear-field gear-field-wide"));

    problemLine = element("p", "gear-problem");
    problemLine.setAttribute("aria-live", "polite");
    editor.append(problemLine);

    const actions = element("div", "gear-actions");
    saveButton = element("button", undefined, t("common.save"));
    saveButton.type = "button";
    saveButton.addEventListener("click", () => void save());
    const cancel = element("button", "secondary", t("common.cancel"));
    cancel.type = "button";
    cancel.addEventListener("click", () => {
      if (!discardOk()) return;
      const saved = presets.find((preset) => preset.id === current.id);
      if (saved) edit(saved);
      else close();
    });
    actions.append(saveButton, cancel);
    if (current.id !== null) {
      const id = current.id;
      const spacer = element("div");
      spacer.style.flex = "1";
      const duplicate = element("button", "secondary", t("gear.duplicate"));
      duplicate.type = "button";
      duplicate.addEventListener("click", () => void duplicatePreset(id));
      const remove = element("button", "secondary danger", t("gear.delete"));
      remove.type = "button";
      remove.addEventListener("click", () => void removePreset(id));
      actions.append(spacer, duplicate, remove);
    }
    editor.append(actions);
    refreshStatus();
  }

  /** A card for one gear item of the preset: its values; in the chain, on /
   * off and ↑ ↓ ✕. `index`: its place in the chain, `null` for the
   * instrument. */
  function renderEntry(current: Editing, entry: PresetGear, key: string, index: number | null): HTMLElement {
    const card = element("fieldset", "gear-control preset-entry");
    const item = gearById.get(entry.gear_id);
    const head = element("div", "gear-editor-row");
    head.append(element("span", "preset-entry-name", item ? item.name : t("preset.missing")));
    if (item) head.append(element("span", "saved-sub", kindLabel(item.kind)));

    if (index !== null) {
      const chain = current.spec.chain;
      const onOff = element("input");
      onOff.type = "checkbox";
      onOff.checked = entry.enabled;
      onOff.addEventListener("change", () => {
        entry.enabled = onOff.checked;
        card.classList.toggle("preset-entry-off", !entry.enabled);
        changed();
      });
      const onOffLabel = element("label", "gear-check");
      onOffLabel.append(onOff, element("span", undefined, t("preset.enabled")));
      card.classList.toggle("preset-entry-off", !entry.enabled);
      const move = (offset: number): void => {
        const target = index + offset;
        if (target < 0 || target >= chain.length) return;
        [chain[index], chain[target]] = [chain[target], chain[index]];
        restructure();
      };
      const tools = element("div", "gear-control-tools");
      tools.append(
        onOffLabel,
        toolButton("↑", t("gear.controlField.up"), index === 0, () => move(-1)),
        toolButton("↓", t("gear.controlField.down"), index === chain.length - 1, () => move(1)),
        toolButton("✕", t("preset.chain.remove"), false, () => {
          chain.splice(index, 1);
          restructure();
        }),
      );
      head.append(tools);
    }
    card.append(head);
    if (!item) return card;

    const resolved = resolveEntry(entry, item);
    if (resolved.stale > 0) card.append(element("p", "settings-hint preset-stale", t("preset.staleValues", { count: resolved.stale })));
    if (item.spec.controls.length === 0) {
      card.append(element("p", "settings-hint", t("preset.noControls")));
      return card;
    }
    const summary = element("div", "settings-hint gear-control-summary", entrySummary(entry, item));
    const touched = (): void => {
      summary.textContent = entrySummary(entry, item);
      changed();
    };
    const fields = element("div", "gear-editor-row");
    for (const { control } of resolved.values) {
      fields.append(valueField(entry, control, `${key}:${control.id}`, touched));
    }
    card.append(fields, summary);
    return card;
  }

  /** The field setting one control's value; empty / "Default" leaves it to
   * the gear. */
  function valueField(entry: PresetGear, control: Control, key: string, touched: () => void): HTMLElement {
    const id = String(control.id);
    const current = entry.values[id];
    const fits = current !== undefined && controlAccepts(control, current);
    const setValue = (value: ControlValue | undefined): void => {
      if (value === undefined) delete entry.values[id];
      else entry.values[id] = value;
      touched();
    };
    const defaultText = valueText(control, controlDefault(control));

    if (control.type === "dial") {
      const input = element("input");
      input.type = "number";
      input.min = String(control.min);
      input.max = String(control.max);
      input.step = String(control.step);
      input.placeholder = defaultText;
      input.value = fits && typeof current === "number" ? String(current) : "";
      input.addEventListener("input", () => {
        const raw = input.value.trim();
        const value = raw === "" ? undefined : Number(raw);
        const bad = value !== undefined && !controlAccepts(control, value);
        input.classList.toggle("invalid", bad);
        input.title = bad ? t("preset.dialRange", { min: control.min, max: control.max, step: control.step }) : "";
        if (bad) badInputs.add(key);
        else badInputs.delete(key);
        if (bad) {
          touched();
          return;
        }
        setValue(value);
      });
      const label = control.unit ? `${control.name} (${control.unit})` : control.name;
      return labelled(label, input);
    }

    const select = element("select");
    select.append(new Option(t("preset.default", { value: defaultText }), ""));
    if (control.type === "switch") {
      select.append(new Option(t("gear.on"), "on"), new Option(t("gear.off"), "off"));
      select.value = fits ? (current ? "on" : "off") : "";
      select.addEventListener("change", () => setValue(select.value === "" ? undefined : select.value === "on"));
    } else {
      for (const option of control.options) select.append(new Option(option, option));
      select.value = fits && typeof current === "string" ? current : "";
      select.addEventListener("change", () => setValue(select.value === "" ? undefined : select.value));
    }
    return labelled(control.name, select);
  }

  // ── Server ────────────────────────────────────────────────────────────────

  async function failed(res: Response, title: string): Promise<void> {
    const err = await deps.apiError(res);
    deps.toast("error", title, err.detail || err.error);
  }

  const message = (error: unknown): string => (error instanceof Error ? error.message : String(error));

  async function save(): Promise<void> {
    if (!editing || problem() !== null) return;
    const current = editing;
    const body = { name: current.name.trim(), spec: cleanSpec(current.spec, gearById) };
    try {
      const res = current.id === null
        ? await postJson("/api/presets/add", body)
        : await postJson("/api/presets/update", { id: current.id, ...body });
      if (!res.ok) {
        await failed(res, t("preset.saveFailed"));
        return;
      }
      const saved = await res.json() as Preset;
      presets = [...presets.filter((preset) => preset.id !== saved.id), saved];
      deps.toast("success", t("gear.saved", { name: saved.name }));
      edit(saved);
    } catch (error) {
      deps.toast("error", t("preset.saveFailed"), message(error));
    }
  }

  async function duplicatePreset(id: number): Promise<void> {
    const original = presets.find((preset) => preset.id === id);
    if (!original || !discardOk()) return;
    try {
      const res = await postJson("/api/presets/duplicate", { id, name: copyPresetName(original.name) });
      if (!res.ok) {
        await failed(res, t("gear.duplicateFailed"));
        return;
      }
      const copy = await res.json() as Preset;
      presets = [...presets, copy];
      edit(copy);
    } catch (error) {
      deps.toast("error", t("gear.duplicateFailed"), message(error));
    }
  }

  async function removePreset(id: number): Promise<void> {
    const preset = presets.find((candidate) => candidate.id === id);
    if (!preset) return;
    // Track setups using it block it (the server refuses anyway): say where.
    try {
      const res = await fetch("/api/setups/files");
      const uses = res.ok ? presetUses(await res.json() as SetupFile[], id) : [];
      if (uses.length > 0) {
        deps.toast("error", t("gear.deleteFailed"), t("preset.deleteUsed", { uses: uses.join(", ") }));
        return;
      }
    } catch {
      // Unknown: the server says.
    }
    if (!confirm(t("gear.deleteConfirm", { name: preset.name }))) return;
    try {
      const res = await postJson("/api/presets/remove", { id });
      if (!res.ok) {
        await failed(res, t("gear.deleteFailed"));
        return;
      }
      presets = presets.filter((candidate) => candidate.id !== id);
      close();
    } catch (error) {
      deps.toast("error", t("gear.deleteFailed"), message(error));
    }
  }

  async function refresh(): Promise<void> {
    try {
      const [gearRes, presetRes] = await Promise.all([fetch("/api/gear"), fetch("/api/presets")]);
      if (gearRes.status === 503 || presetRes.status === 503) {
        unavailable.hidden = false;
        addButton.disabled = true;
        presets = [];
        renderList();
        return;
      }
      if (!gearRes.ok || !presetRes.ok) {
        await failed(gearRes.ok ? presetRes : gearRes, t("preset.loadFailed"));
        return;
      }
      unavailable.hidden = true;
      addButton.disabled = false;
      gear = await gearRes.json() as GearItem[];
      gearById = new Map(gear.map((item) => [item.id, item]));
      presets = await presetRes.json() as Preset[];
      if (editing !== null && editing.id !== null && !presets.some((preset) => preset.id === editing?.id)) editing = null;
      renderList();
      // The gear may have changed: redraw the editor unless the user is typing.
      if (!editing?.dirty) renderEditor();
    } catch (error) {
      deps.toast("error", t("preset.loadFailed"), message(error));
    }
  }

  addButton.addEventListener("click", startNew);
  renderEditor();
  return { refresh };
}
