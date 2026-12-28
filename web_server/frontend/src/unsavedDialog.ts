// "Unsaved note edits": asked on leaving edit mode or closing a tab
// (docs/Roadmap-editor.md, phase 3).

/** What to do with them; `keep`: leave edit mode, they wait in the tab. */
export type UnsavedChoice = "save" | "discard" | "keep" | "stay";

/** The open question's answer. */
let answer: ((choice: UnsavedChoice) => void) | null = null;
let handlersSet = false;

const dialog = (): HTMLElement => document.getElementById("unsaved-dialog")!;
const buttons = (): HTMLButtonElement[] => [...dialog().querySelectorAll<HTMLButtonElement>("button[data-choice]")];

function close(choice: UnsavedChoice): void {
  dialog().classList.remove("visible");
  const resolve = answer;
  answer = null;
  resolve?.(choice);
}

function setUpHandlers(): void {
  if (handlersSet) return;
  handlersSet = true;
  for (const button of buttons()) button.addEventListener("click", () => close(button.dataset.choice as UnsavedChoice));
  document.getElementById("unsaved-close")!.addEventListener("click", () => close("stay"));
  dialog().addEventListener("keydown", (event) => {
    // The viewer's keys (digits, Space, E) are not for it meanwhile.
    event.stopPropagation();
    if (event.key === "Escape") close("stay");
  });
  dialog().addEventListener("mousedown", (event) => {
    if (event.target === dialog()) close("stay");
  });
}

/** Ask with `message`; `keep`: leaving them waiting is offered. */
export function askUnsaved(message: string, keep: boolean): Promise<UnsavedChoice> {
  setUpHandlers();
  if (answer) close("stay");
  document.getElementById("unsaved-message")!.textContent = message;
  document.getElementById("unsaved-keep")!.hidden = !keep;
  dialog().classList.add("visible");
  buttons().find((button) => button.dataset.choice === "save")?.focus();
  return new Promise((resolve) => {
    answer = resolve;
  });
}
