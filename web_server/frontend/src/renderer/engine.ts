// Which renderer draws the score (Settings › Score & tabs): alphaTab, or
// ours in its place. alphaTab always plays it.

/** localStorage key. */
export const PREF_SCORE_ENGINE = "scoreEngine";

export type ScoreEngineName = "alphatab" | "guitar-io";

/** The saved choice; alphaTab unless ours was picked. */
export function parseScoreEngine(value: string | null): ScoreEngineName {
  return value === "guitar-io" ? "guitar-io" : "alphatab";
}

/** The part of alphaTab's renderer wrapper that takes another renderer
 * (not in its typings): setting `instance` draws the open score with it. */
interface RendererSlot<Renderer> {
  instance: Renderer | undefined;
}

/** Swaps the renderer in an alphaTab API. */
export class EngineSwitch<Renderer> {
  private readonly own: Renderer | undefined;

  constructor(
    private readonly slot: RendererSlot<Renderer>,
    private readonly ours: Renderer & { destroy(): void },
  ) {
    this.own = slot.instance;
  }

  get current(): ScoreEngineName {
    return this.slot.instance === this.ours ? "guitar-io" : "alphatab";
  }

  /** Draw with `name` from now on. Whether that changed anything: the open
   * score is then being drawn again. */
  use(name: ScoreEngineName): boolean {
    if (name === this.current) return false;
    if (name === "guitar-io") {
      this.slot.instance = this.ours;
    } else {
      this.slot.instance = this.own;
      this.ours.destroy();
    }
    return true;
  }
}

/** What the page changed in the score it shows, which our renderer, drawing
 * the saved file, doesn't show. */
export type ViewChange =
  | "transpose" | "chords" | "chordShapes" | "bass" | "lyrics" | "fingerColors" | "scales" | "setups" | "pendingChords";

export function viewChanges(state: Record<ViewChange, boolean>): ViewChange[] {
  return (Object.keys(state) as ViewChange[]).filter((change) => state[change]);
}
