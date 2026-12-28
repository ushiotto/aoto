// オーディオクリップの見本。
import type { SoundClip } from "../logic/clips";
import type { Asset, Clip, Track } from "../types";
import { clip, track } from "./fixtures";

export { opening, withClips } from "./summary";

export const BREAK: Asset = {
  id: 70,
  source: {
    name: "break.wav",
    content: { bytes: 192_044, sha256: "a" },
    channels: 2,
    sample_rate: 48_000,
    frames: 48_000,
  },
};

export function audioClip({ id, asset = BREAK.id }: { id: number; asset?: number }): SoundClip {
  const { name, length_beats, launch } = clip({ id, name: "Break" });
  const whole = { start: 0, end: 48_000 };
  const flat = { gain_db: 0, transpose: 0, fine: 0, fade_in_ms: 0, fade_out_ms: 0, loop_fade_ms: 10 };
  return {
    id,
    name,
    length_beats,
    launch,
    audio: { asset, region: whole, start: 0, looping: false, loop_span: whole, ...flat },
  };
}

/** オーディオトラック (ID 90)。 */
export const loops = (clips: (Clip | null)[]): Track => track({ id: 90, name: "Loops", role: "audio", clips });
