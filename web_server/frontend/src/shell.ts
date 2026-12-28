// The page shell (UI redesign): the tab strip, which page shows, the side
// menus of the Library and Favorites pages, and the score bar's dropdown
// menus. DOM only; what a tab holds is `tabs.ts`, what switching does is
// `main.ts`.

import { displayPath } from "./paths";
import { type ActiveTab, type TabsState, isActive, tabLabel } from "./tabs";

export interface TabStripHandlers {
  activate(tab: ActiveTab): void;
  close(key: string): void;
}

/** Draw the score tabs (each a label and a ✕; middle-click closes too) and
 * mark the active tab, Library and Favorites included. */
export function renderTabStrip(state: TabsState, handlers: TabStripHandlers): void {
  document.querySelectorAll<HTMLButtonElement>(".tab-page").forEach((button) => {
    const selected = state.active.kind === button.dataset.page;
    button.setAttribute("aria-selected", String(selected));
    button.classList.toggle("active", selected);
  });

  const container = document.getElementById("score-tabs");
  if (!container) return;
  container.innerHTML = "";
  for (const tab of state.tabs) {
    const active = isActive(state, { kind: "score", key: tab.key });
    const label = tabLabel(tab);
    const wrapper = document.createElement("div");
    wrapper.className = "tab score-tab";
    wrapper.classList.toggle("active", active);

    const open = document.createElement("button");
    open.className = "score-tab-open";
    open.setAttribute("role", "tab");
    open.setAttribute("aria-selected", String(active));
    open.title = tab.path ? displayPath(tab.path) : `${label} (uploaded)`;
    open.textContent = `♪ ${label}`;
    open.addEventListener("click", () => handlers.activate({ kind: "score", key: tab.key }));

    const close = document.createElement("button");
    close.className = "score-tab-close";
    close.textContent = "✕";
    close.title = `Close ${label}`;
    close.setAttribute("aria-label", `Close ${label}`);
    close.addEventListener("click", (event) => {
      event.stopPropagation();
      handlers.close(tab.key);
    });

    wrapper.addEventListener("auxclick", (event) => {
      if (event.button === 1) {
        event.preventDefault();
        handlers.close(tab.key);
      }
    });
    wrapper.append(open, close);
    container.append(wrapper);
    if (active) wrapper.scrollIntoView({ block: "nearest", inline: "nearest" });
  }
}

const PAGE_IDS: Record<ActiveTab["kind"], string> = {
  library: "library-page",
  favorites: "favorites-page",
  gear: "gear-page",
  score: "score-page",
};

/** Show the page of `active`. The others stay laid out but invisible, so a
 * score keeps its size and scroll position while another page shows. */
export function showPage(active: ActiveTab): void {
  for (const [kind, id] of Object.entries(PAGE_IDS)) {
    const page = document.getElementById(id);
    if (!page) continue;
    const shown = kind === active.kind;
    page.classList.toggle("active", shown);
    page.toggleAttribute("inert", !shown);
  }
}

/** The side menu of a page: each button shows its panel (same
 * `data-panel`), `onShow` hears which. */
export function initPanelNav(page: HTMLElement, onShow?: (panel: string) => void): void {
  const buttons = page.querySelectorAll<HTMLButtonElement>(".page-nav-btn[data-panel]");
  const panels = page.querySelectorAll<HTMLElement>(".page-panel[data-panel]");
  for (const button of buttons) {
    button.addEventListener("click", () => {
      const panel = button.dataset.panel ?? "";
      showPanel(page, panel);
      onShow?.(panel);
    });
  }
  // The first panel shows until another is picked.
  if (buttons[0]?.dataset.panel && panels.length > 0) showPanel(page, buttons[0].dataset.panel);
}

export function showPanel(page: HTMLElement, panel: string): void {
  page.querySelectorAll<HTMLButtonElement>(".page-nav-btn[data-panel]").forEach((button) => {
    const shown = button.dataset.panel === panel;
    button.classList.toggle("active", shown);
    button.setAttribute("aria-pressed", String(shown));
  });
  page.querySelectorAll<HTMLElement>(".page-panel[data-panel]").forEach((element) => {
    element.hidden = element.dataset.panel !== panel;
  });
}

// ── Dropdown menus (<details class="menu">) ──────────────────────────────────

function menus(): HTMLDetailsElement[] {
  return Array.from(document.querySelectorAll<HTMLDetailsElement>("details.menu"));
}

/** Close every open menu; whether one was. */
export function closeMenus(except?: HTMLDetailsElement): boolean {
  let closed = false;
  for (const menu of menus()) {
    if (menu !== except && menu.open) {
      menu.open = false;
      closed = true;
    }
  }
  return closed;
}

/** Mark a menu whose toggles are on (its summary gets `has-active`). */
export function refreshMenuBadges(): void {
  for (const menu of menus()) {
    // "Off" choices (fingering, chords, repeat signs) and the instrument view aren't toggles that are on.
    const toggle = ":not(.instrument-btn):not([data-fingering=\"off\"]):not([data-chords=\"off\"]):not([data-repeat-signs=\"off\"])";
    const on = menu.querySelector(
      `.menu-panel button.active${toggle}, .menu-panel button[aria-pressed="true"]${toggle}, .menu-panel input[type="checkbox"]:checked`,
    );
    menu.classList.toggle("has-active", on !== null);
  }
}

/** One menu open at a time; a click elsewhere closes it; picking an item of
 * an action menu (`.menu-item`) closes it, toggles keep it open. */
export function initMenus(): void {
  for (const menu of menus()) {
    menu.addEventListener("toggle", () => {
      if (menu.open) closeMenus(menu);
    });
    menu.addEventListener("click", (event) => {
      const target = event.target as HTMLElement | null;
      if (target?.closest(".menu-item")) {
        // After the item's own handler (a download link must still fire).
        setTimeout(() => {
          menu.open = false;
        }, 0);
      }
      // Toggles flip their state in their own handlers: look afterwards.
      setTimeout(refreshMenuBadges, 0);
    });
  }
  document.addEventListener("mousedown", (event) => {
    const target = event.target as Node | null;
    for (const menu of menus()) {
      if (menu.open && target && !menu.contains(target)) menu.open = false;
    }
  });
}

// ── Group sections (grouped search results and favorites) ────────────────────

export interface GroupSection {
  element: HTMLElement;
  /** Where the group's rows go. */
  body: HTMLElement;
}

/** A foldable group: a header ("▾ Metallica  12") over its rows. `folded`
 * holds the keys of the folded groups of that list, kept as they toggle.
 * `extra` (a 📌 toggle) goes at the header's end, outside its button. */
export function buildGroupSection(
  key: string,
  label: string,
  count: number,
  folded: Set<string>,
  extra?: HTMLElement,
): GroupSection {
  const element = document.createElement("section");
  element.className = "result-group";
  const header = document.createElement("button");
  header.type = "button";
  header.className = "group-header";
  const caret = document.createElement("span");
  caret.className = "group-caret";
  caret.setAttribute("aria-hidden", "true");
  const name = document.createElement("span");
  name.className = "group-label";
  name.textContent = label;
  const total = document.createElement("span");
  total.className = "group-count";
  total.textContent = String(count);
  header.append(caret, name, total);
  const body = document.createElement("div");
  body.className = "group-body";
  const show = (open: boolean): void => {
    header.setAttribute("aria-expanded", String(open));
    caret.textContent = open ? "▾" : "▸";
    body.hidden = !open;
  };
  show(!folded.has(key));
  header.addEventListener("click", () => {
    const open = folded.has(key);
    if (open) folded.delete(key);
    else folded.add(key);
    show(open);
  });
  if (extra) {
    const head = document.createElement("div");
    head.className = "group-head";
    head.append(header, extra);
    element.append(head, body);
  } else {
    element.append(header, body);
  }
  return { element, body };
}
