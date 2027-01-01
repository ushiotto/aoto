// 画面の下に出る行の例のうち、1 つのものを読む依頼。
import type { ClipRequest, LineRequest, ReadRequest } from "../logic/request";

export const READS: (ClipRequest | LineRequest | ReadRequest)[] = [
  { op: "clip_detail", track: { id: 10 }, scene: { clip: 50 } },
  { op: "line_detail", track: { id: 10 }, target: { type: "device_param", device: { id: 40 }, param: "cutoff_hz" } },
  { op: "clip_tempo", track: { id: 10 }, scene: { clip: 50 } },
  { op: "sample_outline", asset: 2 },
  { op: "table_outline", asset: { id: 40 } },
  { op: "sample_outline", asset: { id: 40 }, part: { start: 48_000, end: 96_000, points: 2048 } },
];
