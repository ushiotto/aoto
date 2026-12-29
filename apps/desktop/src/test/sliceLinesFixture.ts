// 切れ目の線の、単体テストの見本: 1 秒の音のクリップ (ID 51) の線。
import { contentOf, type SoundClip } from "../logic/clips";
import { grabLine, type LineGrab, type SliceRow } from "../logic/sliceStrip";
import { slicedIn, type Sliced } from "../logic/sliceWords";
import { linesOf, type SliceLines } from "../logic/sliceLines";
import type { ClipId, SliceBy, SliceReport, Track, View } from "../types";
import { song } from "./clipHarness";
import { view } from "./fixtures";
import { opening } from "./summary";

/** クリップの音を `change` に替えた表示。`open` は、中身の届いているクリップ。 */
export const changedIn = (change: Partial<SoundClip["audio"]>, open: ClipId | null = 51): View => {
  const seen = view({ project: song(change) });
  return { ...seen, project: opening(seen.project, open) };
};

/** クリップを `beats` 拍だけ伸ばした表示。 */
export function longer(beats: number): View {
  const seen = changedIn({});
  const clip = contentOf(seen.project, 51);
  if (clip === null) throw new Error("見本のクリップがありません");
  const open = { ...clip, length_beats: clip.length_beats + beats };
  return { ...seen, project: { ...seen.project, open } };
}

export const sliced = (frames: readonly number[], track?: number): SliceReport => ({
  ...(track === undefined ? {} : { track }),
  scene: 1,
  start: 0,
  end: 48_000,
  cuts: frames.map((frame, index) => ({ frame, note: 36 + index, fixed: index === 0 })),
  doubled: true,
});

const HITS: SliceBy = { type: "hits" };
export function heldLines(frames: readonly number[], by: SliceBy = HITS): SliceLines {
  const held = linesOf(sliced(frames), changedIn({}), 51, by);
  if (held === null) throw new Error("見本のクリップがありません");
  return held;
}

/** `row` の線 `index` を `x` で掴んだところ。 */
export function grabbed(row: SliceRow, index: number, x: number): LineGrab {
  const grab = grabLine(row, index, x);
  if (grab === null) throw new Error("掴めない線です");
  return grab;
}

export function madeIn(seen: View, from: Track): Sliced {
  const made = slicedIn(seen, from);
  if (made === null) throw new Error("トラックができていません");
  return made;
}
