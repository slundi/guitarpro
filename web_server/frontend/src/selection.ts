// Files checked in a list (Search, Favorites, Recent, Browse) for a batch
// edit. Each list has its own; "Select" turns its checkboxes on.

import { MAX_FILES } from "./metadataEdit";

export class Selection {
  private readonly chosen = new Set<string>();
  private selecting = false;
  private readonly listeners: Array<() => void> = [];

  /** Called after every change (count, mode). */
  onChange(listener: () => void): void {
    this.listeners.push(listener);
  }

  private changed(): void {
    for (const listener of this.listeners) listener();
  }

  /** The checkboxes are shown. */
  get active(): boolean {
    return this.selecting;
  }

  /** Show or hide the checkboxes; hiding them forgets the selection. */
  setActive(on: boolean): void {
    if (on === this.selecting) return;
    this.selecting = on;
    if (!on) this.chosen.clear();
    this.changed();
  }

  get size(): number {
    return this.chosen.size;
  }

  has(path: string): boolean {
    return this.chosen.has(path);
  }

  /** Check (or uncheck) one file. */
  set(path: string, on: boolean): void {
    if (on === this.chosen.has(path)) return;
    if (on) this.chosen.add(path);
    else this.chosen.delete(path);
    this.changed();
  }

  /** Check every one of `paths` (a song's versions, a whole search). */
  addAll(paths: readonly string[]): void {
    const before = this.chosen.size;
    for (const path of paths) this.chosen.add(path);
    if (this.chosen.size !== before) this.changed();
  }

  removeAll(paths: readonly string[]): void {
    const before = this.chosen.size;
    for (const path of paths) this.chosen.delete(path);
    if (this.chosen.size !== before) this.changed();
  }

  /** Whether all of `paths` are checked (none given: no). */
  hasAll(paths: readonly string[]): boolean {
    return paths.length > 0 && paths.every((path) => this.chosen.has(path));
  }

  clear(): void {
    if (this.chosen.size === 0) return;
    this.chosen.clear();
    this.changed();
  }

  /** The checked files, in the order they were checked. */
  paths(): string[] {
    return [...this.chosen];
  }

  /** A path that moved (renamed by a save) stays checked under its new name. */
  rename(from: string, to: string): void {
    if (!this.chosen.has(from)) return;
    this.chosen.delete(from);
    this.chosen.add(to);
    this.changed();
  }
}

/** At most the files one save can take, and whether some were left out. */
export function capFiles(paths: readonly string[]): { paths: string[]; capped: boolean } {
  const unique = [...new Set(paths)];
  return { paths: unique.slice(0, MAX_FILES), capped: unique.length > MAX_FILES };
}
