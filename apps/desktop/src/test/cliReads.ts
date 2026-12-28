// 画面の下に出る行の例のうち、1 つのものを読む依頼。
import type { ClipRequest, ReadRequest } from "../logic/request";

export const READS: (ClipRequest | ReadRequest)[] = [
  { op: "clip_detail", track: { id: 10 }, scene: { clip: 50 } },
  { op: "sample_outline", asset: 2 },
  { op: "sample_outline", asset: { id: 40 }, part: { start: 48_000, end: 96_000, points: 2048 } },
];
