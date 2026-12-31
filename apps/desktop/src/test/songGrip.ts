// 曲の配置を掴んで引く計算の、テストの土台。
import { gripPlace, landingOf, pullPlace, type PlaceHold, type Pointed } from "../logic/songMove";
import type { PlacementSummary, Project } from "../types";
import { placement } from "./songRoll";
import { songProject } from "./songTracks";
import { steady } from "../logic/timed";

// 32 拍が 800 px: 1 拍 25 px、線は小節ごと (100 px)。
export const SCALE = { seen: { start: 0, end: 32 }, width: 800, meter: steady({ numerator: 4, denominator: 4 }) };
export const ONE: PlacementSummary[] = [placement(1, 0, 4), placement(2, 4.5, 8.5), placement(3, 12, 20)];
export const TWO: PlacementSummary[] = [placement(4, 0, 16)];
export const SONG = songProject(ONE, TWO);

export const gripAt = (x: number, song: Project): PlaceHold | null =>
  song.tracks.slice(0, 1).map((home) => gripPlace(song.tracks, home, { x, y: 10 }, SCALE))[0] ?? null;
export const grip = (x: number, song: Project = SONG): PlaceHold => {
  const hold = gripAt(x, song);
  if (hold === null) throw new Error("掴めませんでした");
  return hold;
};
export const pull = (hold: PlaceHold, to: Partial<Pointed>) =>
  pullPlace(hold, { x: hold.at.x, y: 10, track: 10, fine: false, low: false, ...to });
export const landing = (hold: PlaceHold, song: Project = SONG) => landingOf(hold, song.tracks, SCALE);
