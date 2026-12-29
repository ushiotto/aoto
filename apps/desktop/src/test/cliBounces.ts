// トラックのバウンスの依頼の例 (src/test/cliExamples.ts の続き)。
import type { Request } from "../types";

const SEEN = { expected_document: "9f3c2a1b00e4d571.0", expected_revision: 12 } as const;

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
];
