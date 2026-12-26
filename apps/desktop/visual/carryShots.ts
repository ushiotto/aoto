// クリップをドラッグで運んでいる途中を撮る状態 (visual/shots.ts の一覧に入る)。
import type { Shot } from "./shots";

export const CARRY_SHOTS: Shot[] = [
  {
    name: "clip-carried",
    shows: "Bass のクリップを、Lead の空のスロットの上まで運んでいる。元は薄く、行き先に名前が出る",
    script: "demo",
    carries: { from: "Bass シーン2 Reese A", to: "Lead シーン1 空" },
  },
  {
    name: "clip-refused",
    shows: "Bass のクリップを、クリップのあるスロットの上へ運んでいる。置けないと分かる",
    script: "demo",
    carries: { from: "Bass シーン2 Reese A", to: "Kick シーン3 Kick Dist" },
  },
];
