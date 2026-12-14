// A text field with suggestions under it (the library search's Artist and
// Album): typed text filters by itself, a picked suggestion filters
// exactly. Keyboard: ↑/↓ move, Enter picks (or searches), Escape closes.
//
// The DOM half; the pure helpers (moving the highlight, the matched part)
// are in `search.ts`.

import { type FacetCount, SUGGEST_DEBOUNCE_MS, debounce, formatCount, latestRequest, matchRange, moveActive } from "./search";

export interface SuggestOptions {
  input: HTMLInputElement;
  list: HTMLUListElement;
  /** The suggestions for the typed text ("" for the most used); `signal`
   * aborts when newer text is loaded or the list closes. */
  load: (text: string, signal: AbortSignal) => Promise<FacetCount[]>;
  /** The field changed: typed (`false`, wait for a pause) or picked /
   * Enter (`true`, search now). */
  onChange: (immediate: boolean) => void;
  /** What an empty list says ("No match" by default). */
  emptyText?: (typed: string) => string;
}

export interface Suggest {
  /** Whether the text is a picked suggestion (an exact value). */
  isPicked: () => boolean;
  /** Put `value` in the field, as a picked suggestion or typed text (no
   * change is reported). */
  set: (value: string, picked: boolean) => void;
}

export function attachSuggest({ input, list, load, onChange, emptyText }: SuggestOptions): Suggest {
  let picked = "";
  let items: FacetCount[] = [];
  let active = -1;
  /** Bumped by each load, so a slow answer to older text is dropped. */
  let seq = 0;
  /** The load in flight, aborted by the next one or by closing. */
  const requests = latestRequest();

  const close = (): void => {
    seq += 1;
    requests.cancel();
    list.hidden = true;
    input.setAttribute("aria-expanded", "false");
    input.removeAttribute("aria-activedescendant");
    active = -1;
  };

  const highlight = (index: number): void => {
    active = index;
    list.querySelectorAll<HTMLElement>("[role=option]").forEach((option, position) => {
      const on = position === index;
      option.setAttribute("aria-selected", String(on));
      if (on) {
        input.setAttribute("aria-activedescendant", option.id);
        option.scrollIntoView({ block: "nearest" });
      }
    });
    if (index < 0) input.removeAttribute("aria-activedescendant");
  };

  const pick = (value: string): void => {
    picked = value;
    input.value = value;
    close();
    onChange(true);
  };

  const render = (typed: string): void => {
    list.innerHTML = "";
    active = -1;
    if (items.length === 0) {
      const empty = document.createElement("li");
      empty.className = "suggest-empty";
      empty.textContent = emptyText?.(typed) ?? (typed.trim() ? "No match" : "Nothing indexed");
      list.append(empty);
    }
    items.forEach((item, index) => {
      const option = document.createElement("li");
      option.className = "suggest-option";
      option.id = `${list.id}-${index}`;
      option.setAttribute("role", "option");
      option.setAttribute("aria-selected", "false");
      const value = document.createElement("span");
      value.className = "suggest-value";
      const range = matchRange(item.value, typed);
      if (range) {
        const mark = document.createElement("mark");
        mark.textContent = item.value.slice(range[0], range[1]);
        value.append(item.value.slice(0, range[0]), mark, item.value.slice(range[1]));
      } else {
        value.textContent = item.value;
      }
      const count = document.createElement("span");
      count.className = "suggest-count";
      count.textContent = formatCount(item.count);
      option.append(value, count);
      // Keep the focus in the field (a blur would close the list first).
      option.addEventListener("mousedown", (event) => event.preventDefault());
      option.addEventListener("click", () => pick(item.value));
      list.append(option);
    });
    list.hidden = false;
    input.setAttribute("aria-expanded", "true");
  };

  const refresh = async (): Promise<void> => {
    const typed = input.value;
    const mine = ++seq;
    let found: FacetCount[];
    try {
      found = await load(typed, requests.next());
    } catch {
      found = [];
    }
    if (mine !== seq || document.activeElement !== input) return;
    items = found;
    render(typed);
  };
  const debouncedRefresh = debounce(() => void refresh(), SUGGEST_DEBOUNCE_MS);

  input.addEventListener("input", () => {
    debouncedRefresh.call();
    onChange(false);
  });
  input.addEventListener("focus", () => void refresh());
  input.addEventListener("blur", () => {
    debouncedRefresh.cancel();
    close();
  });
  input.addEventListener("keydown", (event) => {
    const open = !list.hidden && items.length > 0;
    if (event.key === "ArrowDown" || event.key === "ArrowUp") {
      event.preventDefault();
      if (!open) {
        void refresh();
        return;
      }
      highlight(moveActive(active, items.length, event.key === "ArrowDown" ? 1 : -1));
    } else if (event.key === "Enter") {
      event.preventDefault();
      if (open && active >= 0) {
        pick(items[active].value);
      } else {
        close();
        onChange(true);
      }
    } else if (event.key === "Escape" && !list.hidden) {
      event.preventDefault();
      event.stopPropagation();
      close();
    }
  });

  return {
    isPicked: () => picked !== "" && input.value === picked,
    set: (value, isPicked) => {
      input.value = value;
      picked = isPicked ? value : "";
    },
  };
}
