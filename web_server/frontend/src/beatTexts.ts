// The text alphaTab draws above a beat (`beat.text`), shared by the
// overlays that write there: Overlays › Scales and Overlays › Setups put
// their labels on one line ("A minor pentatonic · Clean"), before the
// file's own text ("… — Verse"), which comes back when they're gone.
//
// Pure (no DOM, no alphaTab runtime): only `text` is touched.

export type TextLayer = "scale" | "setup";

/** Left to right. */
const LAYERS: readonly TextLayer[] = ["scale", "setup"];

export interface TextBeat {
  text: string | null;
}

export class BeatTexts {
  /** The file's text of each beat written on. */
  private readonly own = new Map<TextBeat, string | null>();
  private readonly labels = new Map<TextBeat, Map<TextLayer, string>>();

  /** Put `layer`'s labels on these beats instead of its last ones.
   * Returns whether any beat's text changed. */
  set(layer: TextLayer, entries: Iterable<[TextBeat, string]>): boolean {
    const touched = new Set<TextBeat>();
    for (const [beat, layers] of this.labels) {
      if (layers.delete(layer)) touched.add(beat);
    }
    for (const [beat, label] of entries) {
      if (!this.own.has(beat)) this.own.set(beat, beat.text);
      let layers = this.labels.get(beat);
      if (!layers) {
        layers = new Map();
        this.labels.set(beat, layers);
      }
      layers.set(layer, label);
      touched.add(beat);
    }
    let changed = false;
    for (const beat of touched) {
      const before = beat.text;
      this.compose(beat);
      changed ||= beat.text !== before;
    }
    return changed;
  }

  /** Whether `layer` has a label on some beat. */
  has(layer: TextLayer): boolean {
    for (const layers of this.labels.values()) if (layers.has(layer)) return true;
    return false;
  }

  private compose(beat: TextBeat): void {
    const own = this.own.get(beat) ?? null;
    const layers = this.labels.get(beat);
    const joined = LAYERS.flatMap((layer) => layers?.get(layer) ?? []).join(" · ");
    if (joined === "") {
      beat.text = own;
      this.own.delete(beat);
      this.labels.delete(beat);
      return;
    }
    beat.text = own ? `${joined} — ${own}` : joined;
  }
}
