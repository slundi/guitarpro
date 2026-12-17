// A track's menu in the Tracks sidebar: its ⋯ button (shown on hover or
// focus) or a right-click on the track opens one shared menu, with what
// can be done to that track (22.2 "Remove from file…", 22.5 lyrics, 22.6
// chords); a beat's right-click menu (22.6c) shows in it too. A track with nothing to offer shows no ⋯ and keeps the browser's
// own right-click menu.

import { element } from "./domKit";
import { t } from "./i18n";

export interface TrackMenuItem {
  label: string;
  run(): void;
}

export interface TrackMenuDeps {
  /** What track `index` offers now (none: no ⋯, no menu). */
  items(index: number): TrackMenuItem[];
}

export interface TrackMenu {
  /** A track row's ⋯ button. */
  button(index: number, name: string): HTMLButtonElement;
  /** Show or hide each row's ⋯ after what's offered changed. */
  refresh(): void;
  /** The same menu with `items`, at (`x`, `y`) (a beat's, 22.6c). */
  openItems(items: TrackMenuItem[], x: number, y: number): void;
  close(): void;
}

/** Keep a menu of `width`×`height` at (`x`, `y`) inside the window. */
export function fitInWindow(
  x: number,
  y: number,
  width: number,
  height: number,
  windowWidth: number,
  windowHeight: number,
): { left: number; top: number } {
  const margin = 4;
  return {
    left: Math.max(margin, Math.min(x, windowWidth - width - margin)),
    top: Math.max(margin, Math.min(y, windowHeight - height - margin)),
  };
}

export function initTrackMenu(list: HTMLElement, deps: TrackMenuDeps): TrackMenu {
  const menu = document.getElementById("track-menu")!;
  /** The ⋯ that opened the menu (focus goes back to it). */
  let opener: HTMLButtonElement | null = null;

  function close(): void {
    if (menu.hidden) return;
    menu.hidden = true;
    menu.textContent = "";
    opener?.setAttribute("aria-expanded", "false");
    opener = null;
  }

  function open(index: number, x: number, y: number, from: HTMLButtonElement | null): void {
    openWith(deps.items(index), x, y, from);
  }

  function openWith(items: TrackMenuItem[], x: number, y: number, from: HTMLButtonElement | null): void {
    close();
    if (items.length === 0) return;
    for (const item of items) {
      const button = element("button", "menu-item", item.label);
      button.type = "button";
      button.setAttribute("role", "menuitem");
      button.addEventListener("click", () => {
        close();
        item.run();
      });
      menu.append(button);
    }
    menu.hidden = false;
    const box = menu.getBoundingClientRect();
    const place = fitInWindow(x, y, box.width, box.height, window.innerWidth, window.innerHeight);
    menu.style.left = `${place.left}px`;
    menu.style.top = `${place.top}px`;
    opener = from;
    opener?.setAttribute("aria-expanded", "true");
    menu.querySelector<HTMLButtonElement>("button")?.focus();
  }

  const indexOf = (row: Element | null): number => parseInt((row as HTMLElement | null)?.dataset.index ?? "-1", 10);

  list.addEventListener("contextmenu", (event) => {
    const row = (event.target as Element).closest(".track-item");
    const index = indexOf(row);
    if (index < 0 || deps.items(index).length === 0) return;
    event.preventDefault();
    open(index, event.clientX, event.clientY, null);
  });

  document.addEventListener("mousedown", (event) => {
    if (!menu.hidden && !menu.contains(event.target as Node) && event.target !== opener) close();
  });
  menu.addEventListener("keydown", (event) => {
    const buttons = [...menu.querySelectorAll<HTMLButtonElement>("button")];
    const at = buttons.indexOf(document.activeElement as HTMLButtonElement);
    if (event.key === "Escape") {
      event.stopPropagation();
      const back = opener;
      close();
      back?.focus();
    } else if (event.key === "ArrowDown" || event.key === "ArrowUp") {
      event.preventDefault();
      const step = event.key === "ArrowDown" ? 1 : -1;
      buttons[(at + step + buttons.length) % buttons.length]?.focus();
    } else if (event.key === "Tab") {
      close();
    }
  });
  window.addEventListener("resize", close);
  window.addEventListener("blur", close);
  list.addEventListener("scroll", close);

  return {
    button(index, name) {
      const button = element("button", "track-menu-btn", "⋯");
      button.type = "button";
      button.title = t("trackMenu.button", { name });
      button.setAttribute("aria-label", button.title);
      button.setAttribute("aria-haspopup", "menu");
      button.setAttribute("aria-expanded", "false");
      button.dataset.index = String(index);
      button.hidden = deps.items(index).length === 0;
      button.addEventListener("click", (event) => {
        // Inside the track's <label>: don't toggle its checkbox.
        event.preventDefault();
        event.stopPropagation();
        if (opener === button) {
          close();
          return;
        }
        const box = button.getBoundingClientRect();
        open(index, box.left, box.bottom + 2, button);
      });
      return button;
    },
    refresh() {
      for (const button of list.querySelectorAll<HTMLButtonElement>(".track-menu-btn")) {
        button.hidden = deps.items(parseInt(button.dataset.index ?? "-1", 10)).length === 0;
      }
    },
    openItems: (items, x, y) => openWith(items, x, y, null),
    close,
  };
}
