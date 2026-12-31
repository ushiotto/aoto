// でたらめな曲と、見ている範囲 (曲の画面の、計算のテストのため)。
import type { PlacementSummary } from "../types";
import type { Stretch } from "../logic/songBlocks";
import type { Sight } from "../logic/window";
import { dice } from "./dice";

export const placement = (id: number, start: number, end: number, changed_at = 1): PlacementSummary => ({
  start,
  end,
  offset: 0,
  fade_in: 0,
  fade_out: 0,
  clip: { id, changed_at, name: `C${id}`, length_beats: 4, notes: 1 },
});

/** 音の配置。両端のフェード (拍) つき。 */
export const sound = (id: number, start: number, end: number, [fade_in, fade_out] = [0, 0]): PlacementSummary => ({
  ...placement(id, start, end),
  fade_in,
  fade_out,
  clip: { id, changed_at: 1, name: `S${id}`, length_beats: 4, audio: { asset: 1, region: { start: 0, end: 9 } } },
});

interface Rolled {
  song: PlacementSummary[];
  seen: Sight;
  width: number;
  /** 見えている配置の、見えているところの真ん中 (px)。 */
  middles: number[];
}

/** 種で決まる曲。半分ほどの配置は、前とすき間なく並ぶ。 */
export function rolledSong(seed: number): Rolled {
  const roll = dice(seed);
  const song: PlacementSummary[] = [];
  let at = 0;
  for (let id = 0; id < 200; id += 1) {
    at += roll() < 0.5 ? 0 : roll() * 8;
    const end = at + 0.25 + roll() * 8;
    song.push(placement(id, at, end));
    at = end;
  }
  const start = roll() * at;
  const seen = { start, end: start + 1 + roll() * at };
  const width = 200 + roll() * 1200;
  const middles = song
    .filter((own) => own.end > seen.start && own.start < seen.end)
    .map((own) => (Math.max(own.start, seen.start) + Math.min(own.end, seen.end)) / 2)
    .map((beat) => ((beat - seen.start) * width) / (seen.end - seen.start));
  return { song, seen, width, middles };
}

/** `places` (px) のうち、どの区間にも入っていないもの。 */
export const uncoveredIn = (places: readonly number[], drawn: readonly Stretch[]): number[] =>
  places.filter((x) => !drawn.some((one) => x >= one.x - 1e-6 && x <= one.x + one.width + 1e-6));
