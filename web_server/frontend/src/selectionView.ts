// The DOM of a batch selection: a row's checkbox and ✎, the list's
// "Select" toggle and its bar ("3 selected · Select all · Bands… · Tags… ·
// Edit… · Done"). Shown only where the server lets files be edited or tagged
// (`html.can-edit`, `html.can-tag`, see styles/files.css).

import { element } from "./domKit";
import { t } from "./i18n";
import { type Selection } from "./selection";

/** A row's checkbox for `path` in `selection`. */
export function rowCheckbox(selection: Selection, path: string): HTMLInputElement {
  const box = element("input", "row-check");
  box.type = "checkbox";
  box.dataset.path = path;
  box.checked = selection.has(path);
  box.setAttribute("aria-label", t("select.row"));
  box.addEventListener("click", (event) => event.stopPropagation());
  box.addEventListener("change", () => selection.set(path, box.checked));
  return box;
}

/** A ✎ button (editing a file, a group). */
export function editButton(label: string, onClick: () => void): HTMLButtonElement {
  const button = element("button", "edit-btn", "✎");
  button.type = "button";
  button.title = label;
  button.setAttribute("aria-label", label);
  button.addEventListener("click", (event) => {
    event.preventDefault();
    event.stopPropagation();
    onClick();
  });
  return button;
}

export interface BatchBarOptions {
  /** Every file of the list (a whole search, not only the rows shown). */
  selectAll(): Promise<string[]> | string[];
  edit(paths: string[]): void;
  /** Tag the files, in a panel by `anchor`. */
  tag(paths: string[], anchor: HTMLElement): void;
  /** Set where the files stand in the bands, in a panel by `anchor`. */
  band(paths: string[], anchor: HTMLElement): void;
}

/** The "Select" toggle, the bar and the list's checkboxes kept in step with
 * `selection`. `list` holds the rows (its `.selecting` shows their boxes). */
export function attachSelection(
  selection: Selection,
  list: HTMLElement,
  options: BatchBarOptions,
): { toggle: HTMLButtonElement; bar: HTMLElement } {
  const toggle = element("button", "select-toggle", `☑ ${t("select.toggle")}`);
  toggle.type = "button";
  toggle.title = t("select.toggle.title");
  toggle.setAttribute("aria-pressed", "false");
  toggle.addEventListener("click", (event) => {
    event.preventDefault();
    event.stopPropagation();
    selection.setActive(!selection.active);
  });

  const bar = element("div", "batch-bar");
  bar.hidden = true;
  const count = element("span", "batch-count");
  const all = element("button", "", t("select.all"));
  all.type = "button";
  all.addEventListener("click", () => {
    all.disabled = true;
    void Promise.resolve(options.selectAll())
      .then((paths) => selection.addAll(paths))
      .finally(() => (all.disabled = false));
  });
  const clear = element("button", "", t("common.clear"));
  clear.type = "button";
  clear.addEventListener("click", () => selection.clear());
  const tag = element("button", "batch-tags tag-only", `🏷 ${t("select.tags")}`);
  tag.type = "button";
  tag.addEventListener("click", () => options.tag(selection.paths(), tag));
  const band = element("button", "batch-bands band-only", `👥 ${t("select.bands")}`);
  band.type = "button";
  band.addEventListener("click", () => options.band(selection.paths(), band));
  const edit = element("button", "batch-edit edit-only", t("select.edit"));
  edit.type = "button";
  edit.addEventListener("click", () => options.edit(selection.paths()));
  const done = element("button", "", t("select.done"));
  done.type = "button";
  done.addEventListener("click", () => selection.setActive(false));
  bar.append(count, all, clear, element("span", "batch-spacer"), band, tag, edit, done);

  const sync = (): void => {
    toggle.setAttribute("aria-pressed", String(selection.active));
    toggle.classList.toggle("active", selection.active);
    list.classList.toggle("selecting", selection.active);
    bar.hidden = !selection.active;
    count.textContent = t("select.count", { count: selection.size });
    tag.disabled = selection.size === 0;
    band.disabled = selection.size === 0;
    edit.disabled = selection.size === 0;
    clear.disabled = selection.size === 0;
    list.querySelectorAll<HTMLInputElement>(".row-check[data-path]").forEach((box) => {
      box.checked = selection.has(box.dataset.path ?? "");
    });
  };
  selection.onChange(sync);
  sync();
  return { toggle, bar };
}
