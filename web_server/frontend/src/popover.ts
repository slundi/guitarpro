// A small panel opened by a button (a file's tags, its status in the
// bands): one at a time, closed by Esc, its ✕ or a click outside.

import { element } from "./domKit";
import { t } from "./i18n";

let closeOpen: (() => void) | null = null;

/** Close the open panel; whether there was one. */
export function closePopover(): boolean {
  if (!closeOpen) return false;
  closeOpen();
  return true;
}

/** Under `anchor` (above it without room), inside the window. */
function placeUnder(panel: HTMLElement, anchor: DOMRect): void {
  const margin = 8;
  const { innerWidth, innerHeight } = window;
  const left = Math.min(anchor.left, innerWidth - panel.offsetWidth - margin);
  panel.style.left = `${Math.max(margin, left)}px`;
  // Lists may open under it: what matters is the room they need.
  if (innerHeight - anchor.bottom < 320 && anchor.top > innerHeight / 2) {
    panel.style.bottom = `${innerHeight - anchor.top + 4}px`;
  } else {
    panel.style.top = `${anchor.bottom + 4}px`;
  }
}

/** Open a panel titled `title` where `anchor` is — or was, at `place`, if
 * the answer it waited for took time. The caller fills it. `variant` is a
 * class that changes its size, needed before it's placed. */
export function openPopover(anchor: HTMLElement, place: DOMRect, label: string, title: string, variant = ""): HTMLElement {
  closePopover();
  const panel = element("div", `popover ${variant}`.trim());
  panel.setAttribute("role", "dialog");
  panel.setAttribute("aria-label", label);
  const head = element("div", "popover-head");
  const close = element("button", "popover-close", "✕");
  close.type = "button";
  close.title = t("common.close");
  close.setAttribute("aria-label", t("common.close"));
  close.addEventListener("click", () => closePopover());
  head.append(element("span", "popover-title", title), close);
  panel.append(head);
  document.body.append(panel);
  placeUnder(panel, place);

  const outside = (event: MouseEvent): void => {
    if (!panel.contains(event.target as Node | null)) closePopover();
  };
  panel.addEventListener("keydown", (event) => {
    if (event.key === "Escape") {
      event.preventDefault();
      closePopover();
      if (anchor.isConnected) anchor.focus();
    }
    // The page's shortcuts aren't for what's typed here.
    event.stopPropagation();
  });
  document.addEventListener("mousedown", outside);
  closeOpen = () => {
    closeOpen = null;
    document.removeEventListener("mousedown", outside);
    panel.remove();
  };
  return panel;
}
