// Files the user's data is on that are no longer there: "Find" lists where
// each may be now (same notes in the index), to move its data to. Shared by
// the lists of track setups, tags and band songs.

import { element } from "./domKit";
import { t } from "./i18n";
import { baseName, displayPath } from "./paths";

interface Candidate {
  path: string;
  title: string;
  similarity: number;
}

export interface FindDeps {
  toast(kind: "success" | "error" | "info", title: string, detail?: string): void;
  apiError(res: Response): Promise<{ error: string; detail: string }>;
}

/** The file's title, else its name. */
export function shownTitle(title: string, path: string): string {
  return title || baseName(path);
}

/** Fill `box` with the candidates of `GET url?path=`, each with a button
 * `moveLabel` that moves the data to it. */
export async function showCandidates(
  deps: FindDeps,
  box: HTMLElement,
  url: string,
  path: string,
  moveLabel: string,
  move: (to: string) => void,
): Promise<void> {
  box.textContent = t("setupFiles.searching");
  try {
    const res = await fetch(`${url}?${new URLSearchParams({ path })}`);
    box.textContent = "";
    if (!res.ok) {
      const err = await deps.apiError(res);
      deps.toast("error", t("setupFiles.findFailed"), err.detail || err.error);
      return;
    }
    const { candidates } = await res.json() as { candidates: Candidate[] };
    if (candidates.length === 0) box.append(element("p", "settings-hint", t("setupFiles.noCandidate")));
    for (const candidate of candidates) {
      const line = element("div", "setup-file-candidate");
      const percent = Math.round(candidate.similarity * 100);
      line.append(
        element("span", undefined, `${shownTitle(candidate.title, candidate.path)} (${percent} %)`),
        element("span", "saved-sub", displayPath(candidate.path)),
      );
      const button = element("button", "link-button", moveLabel);
      button.type = "button";
      button.addEventListener("click", () => move(candidate.path));
      line.append(button);
      box.append(line);
    }
  } catch (error) {
    box.textContent = "";
    deps.toast("error", t("setupFiles.findFailed"), error instanceof Error ? error.message : String(error));
  }
}
