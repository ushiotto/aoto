// LFO を 2 つ持つトラック: 1 つめ (30) は 1 小節のサインで Cutoff とパン、2 つめ (31) はサンプル & ホールドで Cutoff を動かす。
import type { Lfo, Project, Track } from "../types";
import type { LaneTarget } from "../logic/laneScale";
import { bus, project, track } from "./fixtures";

export const CUTOFF = { type: "device_param", device: 1004, param: "cutoff_hz" } as const satisfies LaneTarget;
export const PAN = { type: "track_mix", param: "pan" } as const satisfies LaneTarget;

export const lfo = (change: Partial<Lfo> = {}): Lfo => ({
  id: 30,
  shape: "sine",
  rate: { beats: 4 },
  phase: 0,
  seed: 0,
  targets: [
    { target: CUTOFF, depth: 0.25 },
    { target: PAN, depth: -0.5 },
  ],
  ...change,
});
export const HOLD = lfo({
  id: 31,
  shape: "sample_hold",
  rate: { beats: 0.5 },
  seed: 7,
  targets: [{ target: CUTOFF, depth: 0.1 }],
});

export const lfoTrack = (lfos: Lfo[] = [lfo(), HOLD], change: Partial<Track> = {}): Track => ({
  ...track({ sends: [{ to: 20, level_db: -6, pre: false }], ...change }),
  lfos,
});
/** Bass (10) と、リターンの Room (20)。 */
export const lfoSong = (lfos?: Lfo[], change?: Partial<Track>): Project =>
  project({ tracks: [lfoTrack(lfos, change), bus("return")] });
/** Bass だけに `change` (曲の要約や、曲の線の要約) を足した {@link lfoSong}。 */
export function lfoAlong(lfos: Lfo[], change: Pick<Partial<Track>, "song" | "lines">): Project {
  const { tracks, ...rest } = lfoSong(lfos);
  const [bass, ...others] = tracks;
  return { ...rest, tracks: [Object.assign({}, bass, change), ...others] };
}
