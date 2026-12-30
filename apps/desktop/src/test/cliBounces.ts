// トラックのバウンスと、クリップを切る依頼の例 (src/test/cliExamples.ts の続き)。
import type { Request, SliceBy } from "../types";

const SEEN = { expected_document: "9f3c2a1b00e4d571.0", expected_revision: 12 } as const;

const PLACE = { track: { id: 7 }, scene: { id: 3 } } as const;

const slice = (by: SliceBy) => ({ op: "clip_slice", order: { ...PLACE, by }, ...SEEN }) as const;

export const BOUNCES: Request[] = [
  { op: "bounce", order: { track: { id: 7 }, what: { type: "song" }, replace: false }, ...SEEN },
  {
    op: "bounce",
    order: {
      track: { id: 7 },
      what: { type: "clip", scene: { id: 3 }, turns: 4, settled: true },
      replace: true,
      sample_rate: 44100,
    },
    ...SEEN,
  },
  slice({ type: "hits" }),
  { op: "clip_slice", order: { ...PLACE, by: { type: "grid", beats: 0.5 }, dry_run: true }, ...SEEN },
  slice({ type: "at", frames: [24000, 48000] }),
  { op: "clip_hear", track: { id: 7 }, scene: { id: 3 }, start: 0, end: 6000, over: false, ...SEEN },
  { op: "clip_hear", track: 2, scene: 1, start: 48_000, end: 96_001, over: true },
];
