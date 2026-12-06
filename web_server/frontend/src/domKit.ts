// Small DOM builders shared by the editors of the 🎛 Gear tab (gear,
// presets): an element, a labelled field, inputs that report as you type,
// and the server calls they make.

export function element<K extends keyof HTMLElementTagNameMap>(tag: K, className?: string, text?: string): HTMLElementTagNameMap[K] {
  const created = document.createElement(tag);
  if (className) created.className = className;
  if (text !== undefined) created.textContent = text;
  return created;
}

/** `control` under its label (a `<label>`, so clicking the label focuses it). */
export function labelled(label: string, control: HTMLElement, className = "gear-field"): HTMLLabelElement {
  const wrapper = element("label", className);
  wrapper.append(element("span", "gear-field-label", label), control);
  return wrapper;
}

/** A number field; `undefined` while empty. */
export function numberInput(value: number | undefined | null, onInput: (value: number | undefined) => void, step = "1"): HTMLInputElement {
  const input = element("input");
  input.type = "number";
  input.step = step;
  input.value = value === undefined || value === null ? "" : String(value);
  input.addEventListener("input", () => onInput(input.value.trim() === "" ? undefined : Number(input.value)));
  return input;
}

export function textInput(value: string, maxLength: number, onInput: (value: string) => void): HTMLInputElement {
  const input = element("input");
  input.type = "text";
  input.value = value;
  input.maxLength = maxLength;
  input.addEventListener("input", () => onInput(input.value));
  return input;
}

/** A small button with a glyph and a label for screen readers. */
export function toolButton(glyph: string, label: string, disabled: boolean, onClick: () => void): HTMLButtonElement {
  const button = element("button", "gear-tool", glyph);
  button.type = "button";
  button.title = label;
  button.setAttribute("aria-label", label);
  button.disabled = disabled;
  button.addEventListener("click", onClick);
  return button;
}

/** POST `body` as JSON. */
export function postJson(url: string, body: unknown): Promise<Response> {
  return fetch(url, {
    method: "POST",
    headers: { "content-type": "application/json" },
    body: JSON.stringify(body),
  });
}

/** Save `text` as a file named `filename` (the browser's download; the
 * desktop app saves it to Downloads). */
export function downloadText(filename: string, text: string, type = "application/json"): void {
  const url = URL.createObjectURL(new Blob([text], { type }));
  const link = element("a");
  link.href = url;
  link.download = filename;
  document.body.append(link);
  link.click();
  link.remove();
  setTimeout(() => URL.revokeObjectURL(url), 1000);
}

/** Lower case without accents, trimmed (the server's name keys). */
export function fold(text: string): string {
  return text.normalize("NFKD").replace(/\p{M}/gu, "").toLowerCase().trim();
}
