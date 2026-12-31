// 画面の下に出る行の例のうち、いくつものノートをまとめて直すもの (src/logic/cli.test.ts)。
import type { Command, NoteTransform, QuantizeGrid } from "../types";

/** クオンタイズの格子のすべて。 */
const GRIDS: QuantizeGrid[] = ["1/1", "1/2", "1/4", "1/8", "1/16", "1/32", "1/2t", "1/4t", "1/8t", "1/16t", "1/32t"];

const HOW: NoteTransform[] = ["double", "halve", "reverse", "invert"];

/** いくつものノートをまとめて直す。 */
export const NOTES_EXAMPLES: Command[] = [
  { type: "notes_move", track: 1, scene: 2, notes: [1, { id: 9 }, 3], beats: -0.5, pitch: 12 },
  { type: "notes_move", track: { id: 7 }, scene: { clip: 8 }, notes: "all", beats: 0, pitch: -12 },
  { type: "notes_stretch", track: 1, scene: 2, notes: [{ id: 9 }], beats: -0.25 },
  { type: "notes_velocity", track: 1, scene: 2, notes: "all", by: -10 },
  { type: "notes_remove", track: 1, scene: { clip: 8 }, notes: [{ id: 9 }, { id: 10 }] },
  { type: "notes_copy", track: 1, scene: { clip: 8 }, notes: "all", beats: 4, pitch: -12 },
  {
    type: "notes_add",
    track: 1,
    scene: 2,
    notes: [
      { pitch: 60, start: 0, length: 0.5, velocity: 100 },
      { pitch: 62, start: 0.5, length: 0.25, velocity: 1 },
    ],
  },
  ...GRIDS.map((grid): Command => ({
    type: "notes_quantize",
    track: 1,
    scene: 2,
    notes: "all",
    grid,
    amount: 1,
    ends: false,
  })),
  ...HOW.map((how): Command => ({ type: "notes_transform", track: 1, scene: { clip: 8 }, notes: [{ id: 9 }, 3], how })),
  { type: "notes_quantize", track: 1, scene: 2, notes: [{ id: 9 }], grid: "1/8t", amount: 0.5, ends: true },
];
