// The 🎛 Gear page (Part 12.1): the user's gear listed by kind on the left,
// the selected (or new) item's editor on the right. The list and the
// editor's model live here; the rules (kinds, templates, checks, summaries)
// are gear.ts. Typing only updates the model and the problem line, so the
// field keeps its focus; adding, moving or retyping a control redraws the
// editor.

import {
  type Control,
  type ControlType,
  GEAR_KINDS,
  type GearItem,
  type GearKind,
  type GearSpec,
  LIMITS,
  cloneSpec,
  controlSummary,
  copyName,
  forKind,
  gearProblem,
  gearSubtitle,
  groupByKind,
  hasFrets,
  hasKeys,
  hasStrings,
  isGearKind,
  kindLabel,
  newControl,
  parseOptions,
  templatesFor,
  withType,
} from "./gear";
import { element, fold, labelled, numberInput, postJson, textInput, toolButton } from "./domKit";
import { t } from "./i18n";
import { pitchName } from "./instrument";
import { type Preset, presetsUsing } from "./preset";

export interface GearPageDeps {
  toast(kind: "success" | "error" | "info", title: string, detail?: string): void;
  apiError(res: Response): Promise<{ error: string; detail: string }>;
  /** After a change the presets may show (a renamed control, an item). */
  onChange?(): void;
}

export interface GearPage {
  /** Fetch the list again (the editor keeps what's being edited). */
  refresh(): Promise<void>;
}

interface Editing {
  /** `null`: a new item, not saved yet. */
  id: number | null;
  kind: GearKind;
  name: string;
  spec: GearSpec;
  /** A new item's template. */
  templateId: string;
  dirty: boolean;
}

const CONTROL_TYPES: readonly ControlType[] = ["dial", "switch", "selector"];

function keySelect(value: number | undefined, onChange: (value: number | undefined) => void): HTMLSelectElement {
  const select = element("select");
  select.append(new Option("—", ""));
  for (let midi = 0; midi <= 127; midi++) select.append(new Option(pitchName(midi), String(midi)));
  select.value = value === undefined ? "" : String(value);
  select.addEventListener("change", () => onChange(select.value === "" ? undefined : Number(select.value)));
  return select;
}

export function initGearPage(deps: GearPageDeps): GearPage {
  const list = document.getElementById("gear-list")!;
  const editor = document.getElementById("gear-editor")!;
  const placeholder = document.getElementById("gear-placeholder")!;
  const unavailable = document.getElementById("gear-unavailable")!;
  const addButton = document.getElementById("gear-add") as HTMLButtonElement;

  let items: GearItem[] = [];
  let editing: Editing | null = null;
  // Redrawn by renderEditor: the problem line and the Save button.
  let problemLine: HTMLElement | null = null;
  let saveButton: HTMLButtonElement | null = null;

  function problem(): string | null {
    if (!editing) return null;
    const found = gearProblem(editing.kind, editing.name, editing.spec);
    if (found) return found;
    const key = fold(editing.name);
    const clash = items.find((item) => item.kind === editing?.kind && item.id !== editing.id && fold(item.name) === key);
    return clash ? t("gear.problem.nameTaken", { kind: kindLabel(editing.kind), name: clash.name }) : null;
  }

  /** After any edit: mark unsaved, show what's wrong. */
  function changed(): void {
    if (!editing) return;
    editing.dirty = true;
    refreshStatus();
  }

  function refreshStatus(): void {
    const found = problem();
    if (problemLine) problemLine.textContent = found ?? "";
    if (saveButton) saveButton.disabled = found !== null || !editing?.dirty;
  }

  function discardOk(): boolean {
    return !editing?.dirty || confirm(t("gear.discardConfirm"));
  }

  // ── List ──────────────────────────────────────────────────────────────────

  function renderList(): void {
    list.innerHTML = "";
    if (items.length === 0) {
      list.append(element("p", "panel-note", t("gear.empty")));
      return;
    }
    for (const group of groupByKind(items)) {
      const section = element("div", "gear-group");
      section.append(element("div", "gear-group-label", kindLabel(group.kind)));
      for (const item of group.items) {
        const row = element("button", "gear-row");
        row.type = "button";
        row.classList.toggle("active", editing?.id === item.id);
        row.setAttribute("aria-pressed", String(editing?.id === item.id));
        row.append(element("span", "gear-row-name", item.name));
        const subtitle = gearSubtitle(item);
        if (subtitle) row.append(element("span", "saved-sub", subtitle));
        row.addEventListener("click", () => {
          if (editing?.id === item.id || !discardOk()) return;
          edit(item);
        });
        section.append(row);
      }
      list.append(section);
    }
  }

  function edit(item: GearItem): void {
    editing = { id: item.id, kind: item.kind, name: item.name, spec: cloneSpec(item.spec), templateId: "", dirty: false };
    renderList();
    renderEditor();
  }

  function startNew(): void {
    if (!discardOk()) return;
    const kind: GearKind = "electric_guitar";
    const [first] = templatesFor(kind);
    editing = { id: null, kind, name: "", spec: cloneSpec(first.spec), templateId: first.id, dirty: false };
    renderList();
    renderEditor();
  }

  function close(): void {
    editing = null;
    renderList();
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

    editor.append(element("h2", "gear-editor-title", current.id === null ? t("gear.new") : current.name));

    const head = element("div", "gear-editor-row");
    const kindSelect = element("select");
    for (const kind of GEAR_KINDS) kindSelect.append(new Option(kindLabel(kind), kind));
    kindSelect.value = current.kind;
    kindSelect.addEventListener("change", () => {
      if (!isGearKind(kindSelect.value)) return;
      current.kind = kindSelect.value;
      if (current.id === null) {
        // A new item starts from the new kind's first template.
        const [first] = templatesFor(current.kind);
        current.spec = cloneSpec(first.spec);
        current.templateId = first.id;
      } else {
        current.spec = forKind(current.spec, current.kind);
      }
      current.dirty = true;
      renderEditor();
    });
    head.append(labelled(t("gear.kind"), kindSelect));

    if (current.id === null) {
      const templateSelect = element("select");
      for (const choice of templatesFor(current.kind)) templateSelect.append(new Option(choice.label, choice.id));
      templateSelect.value = current.templateId;
      templateSelect.addEventListener("change", () => {
        const chosen = templatesFor(current.kind).find((choice) => choice.id === templateSelect.value);
        if (!chosen) return;
        current.templateId = chosen.id;
        current.spec = cloneSpec(chosen.spec);
        current.dirty = true;
        renderEditor();
      });
      head.append(labelled(t("gear.template"), templateSelect));
    }
    editor.append(head);

    const nameInput = textInput(current.name, LIMITS.name, (value) => {
      current.name = value;
      changed();
    });
    nameInput.placeholder = t("gear.name.placeholder");
    editor.append(labelled(t("gear.name"), nameInput, "gear-field gear-field-wide"));

    const fields = element("div", "gear-editor-row");
    if (hasStrings(current.kind)) {
      fields.append(labelled(t("gear.field.strings"), numberInput(current.spec.strings, (value) => {
        current.spec.strings = value;
        changed();
      })));
    }
    if (hasFrets(current.kind)) {
      fields.append(labelled(t("gear.field.frets"), numberInput(current.spec.frets, (value) => {
        current.spec.frets = value;
        changed();
      })));
    }
    if (hasKeys(current.kind)) {
      fields.append(labelled(t("gear.field.lowest"), keySelect(current.spec.lowest, (value) => {
        current.spec.lowest = value;
        changed();
      })));
      fields.append(labelled(t("gear.field.highest"), keySelect(current.spec.highest, (value) => {
        current.spec.highest = value;
        changed();
      })));
    }
    if (fields.childElementCount > 0) editor.append(fields);

    const notes = element("textarea");
    notes.rows = 2;
    notes.maxLength = LIMITS.notes;
    notes.value = current.spec.notes;
    notes.addEventListener("input", () => {
      current.spec.notes = notes.value;
      changed();
    });
    editor.append(labelled(t("gear.notes"), notes, "gear-field gear-field-wide"));

    editor.append(renderControls(current));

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
      const saved = items.find((item) => item.id === current.id);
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
      duplicate.title = t("gear.duplicate.title");
      duplicate.addEventListener("click", () => void duplicateItem(id));
      const remove = element("button", "secondary danger", t("gear.delete"));
      remove.type = "button";
      remove.addEventListener("click", () => void removeItem(id));
      actions.append(spacer, duplicate, remove);
    }
    editor.append(actions);
    refreshStatus();
  }

  function renderControls(current: Editing): HTMLElement {
    const section = element("section", "gear-controls");
    const heading = element("div", "gear-controls-head");
    heading.append(element("span", "gear-field-label", t("gear.controls.heading")));
    section.append(heading);
    if (current.spec.controls.length === 0) section.append(element("p", "settings-hint", t("gear.controls.none")));

    current.spec.controls.forEach((control, index) => {
      section.append(renderControl(current, control, index));
    });

    const add = element("button", "link-button", `＋ ${t("gear.controls.add")}`);
    add.type = "button";
    add.disabled = current.spec.controls.length >= LIMITS.controls;
    add.addEventListener("click", () => {
      current.spec.controls.push(newControl("dial", t("gear.controls.defaultName", { number: current.spec.controls.length + 1 })));
      current.dirty = true;
      renderEditor();
    });
    section.append(add);
    return section;
  }

  function renderControl(current: Editing, control: Control, index: number): HTMLElement {
    const controls = current.spec.controls;
    const box = element("fieldset", "gear-control");
    const summary = element("div", "settings-hint gear-control-summary", controlSummary(control));
    const touched = (): void => {
      summary.textContent = controlSummary(control);
      changed();
    };

    const top = element("div", "gear-editor-row");
    top.append(labelled(t("gear.controlField.name"), textInput(control.name, LIMITS.controlName, (value) => {
      control.name = value;
      touched();
    })));
    const typeSelect = element("select");
    for (const type of CONTROL_TYPES) typeSelect.append(new Option(t(`gear.type.${type}`), type));
    typeSelect.value = control.type;
    typeSelect.addEventListener("change", () => {
      const type = CONTROL_TYPES.find((candidate) => candidate === typeSelect.value);
      if (!type) return;
      controls[index] = withType(control, type);
      current.dirty = true;
      renderEditor();
    });
    top.append(labelled(t("gear.controlField.type"), typeSelect));

    const tools = element("div", "gear-control-tools");
    const move = (offset: number): void => {
      const target = index + offset;
      if (target < 0 || target >= controls.length) return;
      [controls[index], controls[target]] = [controls[target], controls[index]];
      current.dirty = true;
      renderEditor();
    };
    tools.append(
      toolButton("↑", t("gear.controlField.up"), index === 0, () => move(-1)),
      toolButton("↓", t("gear.controlField.down"), index === controls.length - 1, () => move(1)),
      toolButton("✕", t("gear.controlField.remove"), false, () => {
        controls.splice(index, 1);
        current.dirty = true;
        renderEditor();
      }),
    );
    top.append(tools);
    box.append(top);

    const details = element("div", "gear-editor-row");
    if (control.type === "dial") {
      details.append(
        labelled(t("gear.dial.min"), numberInput(control.min, (value) => { control.min = value ?? Number.NaN; touched(); }, "any")),
        labelled(t("gear.dial.max"), numberInput(control.max, (value) => { control.max = value ?? Number.NaN; touched(); }, "any")),
        labelled(t("gear.dial.step"), numberInput(control.step, (value) => { control.step = value ?? Number.NaN; touched(); }, "any")),
        labelled(t("gear.dial.unit"), textInput(control.unit, LIMITS.unit, (value) => { control.unit = value; touched(); })),
        labelled(t("gear.default"), numberInput(control.default, (value) => { control.default = value ?? null; touched(); }, "any")),
      );
    } else if (control.type === "switch") {
      const checkbox = element("input");
      checkbox.type = "checkbox";
      checkbox.checked = control.default;
      checkbox.addEventListener("change", () => {
        control.default = checkbox.checked;
        touched();
      });
      const wrapper = element("label", "gear-check");
      wrapper.append(checkbox, element("span", undefined, t("gear.switch.onByDefault")));
      details.append(wrapper);
    } else {
      const positions = element("textarea");
      positions.rows = Math.min(Math.max(control.options.length, 2), 8);
      positions.value = control.options.join("\n");
      const defaultSelect = element("select");
      const fillDefault = (): void => {
        defaultSelect.innerHTML = "";
        for (const option of control.options) defaultSelect.append(new Option(option, option));
        if (control.default === null || !control.options.includes(control.default)) control.default = control.options[0] ?? null;
        defaultSelect.value = control.default ?? "";
      };
      fillDefault();
      positions.addEventListener("input", () => {
        control.options = parseOptions(positions.value);
        fillDefault();
        touched();
      });
      defaultSelect.addEventListener("change", () => {
        control.default = defaultSelect.value;
        touched();
      });
      details.append(
        labelled(t("gear.selector.positions"), positions, "gear-field gear-field-wide"),
        labelled(t("gear.default"), defaultSelect),
      );
    }
    box.append(details, summary);
    return box;
  }

  // ── Server ────────────────────────────────────────────────────────────────

  const post = postJson;

  async function failed(res: Response, title: string): Promise<void> {
    const err = await deps.apiError(res);
    deps.toast("error", title, err.detail || err.error);
  }

  /** The presets, to say in the UI's language what blocks a change (the
   * server refuses it anyway); `null` when they can't be read. */
  async function fetchPresets(): Promise<Preset[] | null> {
    try {
      const res = await fetch("/api/presets");
      return res.ok ? await res.json() as Preset[] : null;
    } catch {
      return null;
    }
  }

  async function save(): Promise<void> {
    if (!editing || problem() !== null) return;
    const current = editing;
    const before = items.find((item) => item.id === current.id);
    if (before && before.kind !== current.kind) {
      const blocked = presetsUsing(await fetchPresets() ?? [], before.id, current.kind);
      if (blocked.length > 0) {
        deps.toast("error", t("gear.saveFailed"), t("gear.kindUsed", { presets: blocked.join(", ") }));
        return;
      }
    }
    const body = { kind: current.kind, name: current.name.trim(), spec: forKind(current.spec, current.kind) };
    try {
      const res = current.id === null
        ? await post("/api/gear/add", body)
        : await post("/api/gear/update", { id: current.id, ...body });
      if (!res.ok) {
        await failed(res, t("gear.saveFailed"));
        return;
      }
      const saved = await res.json() as GearItem;
      items = [...items.filter((item) => item.id !== saved.id), saved];
      deps.toast("success", t("gear.saved", { name: saved.name }));
      deps.onChange?.();
      edit(saved);
    } catch (error) {
      deps.toast("error", t("gear.saveFailed"), error instanceof Error ? error.message : String(error));
    }
  }

  async function duplicateItem(id: number): Promise<void> {
    const original = items.find((item) => item.id === id);
    if (!original || !discardOk()) return;
    try {
      const res = await post("/api/gear/duplicate", { id, name: copyName(original.name) });
      if (!res.ok) {
        await failed(res, t("gear.duplicateFailed"));
        return;
      }
      const copy = await res.json() as GearItem;
      items = [...items, copy];
      deps.onChange?.();
      edit(copy);
    } catch (error) {
      deps.toast("error", t("gear.duplicateFailed"), error instanceof Error ? error.message : String(error));
    }
  }

  async function removeItem(id: number): Promise<void> {
    const item = items.find((candidate) => candidate.id === id);
    if (!item) return;
    const users = presetsUsing(await fetchPresets() ?? [], id, null);
    if (users.length > 0) {
      deps.toast("error", t("gear.deleteFailed"), t("gear.deleteUsed", { presets: users.join(", ") }));
      return;
    }
    if (!confirm(t("gear.deleteConfirm", { name: item.name }))) return;
    try {
      const res = await post("/api/gear/remove", { id });
      if (!res.ok) {
        await failed(res, t("gear.deleteFailed"));
        return;
      }
      items = items.filter((candidate) => candidate.id !== id);
      deps.onChange?.();
      close();
    } catch (error) {
      deps.toast("error", t("gear.deleteFailed"), error instanceof Error ? error.message : String(error));
    }
  }

  async function refresh(): Promise<void> {
    try {
      const res = await fetch("/api/gear");
      if (res.status === 503) {
        unavailable.hidden = false;
        addButton.disabled = true;
        items = [];
        renderList();
        return;
      }
      if (!res.ok) {
        await failed(res, t("gear.loadFailed"));
        return;
      }
      unavailable.hidden = true;
      addButton.disabled = false;
      items = await res.json() as GearItem[];
      // The item being edited may have gone (removed elsewhere).
      if (editing?.id !== null && editing !== null && !items.some((item) => item.id === editing?.id)) editing = null;
      renderList();
      if (!editing) renderEditor();
    } catch (error) {
      deps.toast("error", t("gear.loadFailed"), error instanceof Error ? error.message : String(error));
    }
  }

  addButton.addEventListener("click", startNew);
  renderEditor();
  return { refresh };
}
