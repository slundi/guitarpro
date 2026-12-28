// The metronome and count-in over a recording: alphaTab's own are silent or
// broken there. Short Web Audio beeps.

const LENGTH_S = 0.04;

export function createClickTrack(volume: () => number) {
  let context: AudioContext | null = null;
  const pending = new Set<OscillatorNode>();

  return {
    /** A click `delay` seconds from now. */
    click(delay: number, accent: boolean): void {
      context ??= new AudioContext();
      // Only allowed once the user has acted: a later click resumes it.
      if (context.state === "suspended") void context.resume();
      const at = context.currentTime + Math.max(0, delay);
      const tone = context.createOscillator();
      const gain = context.createGain();
      tone.frequency.value = accent ? 1600 : 1000;
      gain.gain.setValueAtTime(Math.min(1, volume()) * (accent ? 0.6 : 0.4), at);
      gain.gain.exponentialRampToValueAtTime(0.001, at + LENGTH_S);
      tone.connect(gain).connect(context.destination);
      tone.onended = () => pending.delete(tone);
      pending.add(tone);
      tone.start(at);
      tone.stop(at + LENGTH_S);
    },
    /** Forget the clicks to come. */
    silence(): void {
      for (const tone of pending) tone.stop();
      pending.clear();
    },
  };
}
