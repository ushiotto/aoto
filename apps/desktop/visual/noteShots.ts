// ピアノロールでいくつものノートを選んだところの画面。どれも、アプリには何も送らない。
import type { Shot } from "./shots";

/** 選んだ数は、最小の窓でも読める。 */
const COUNT = { ".roll-bar output": 1 };
const ROLL = { script: "demo_clip_launch", clicks: ["Bass シーン2 Reese A"] } as const;
const bass = { ...ROLL, clicks: [...ROLL.clicks] };

export const NOTE_SHOTS: Shot[] = [
  {
    name: "piano-roll",
    shows: "クリップを選び、ピアノロールにノートが出ている",
    script: "demo_clip_launch",
    clicks: ["Bass シーン2 Reese A"],
    seen: { ".roll-bar button": 8, ".roll-bar select": 3, ".roll-grid .note": 8 },
  },
  { name: "notes-chosen", shows: "ノートをすべて選んだ。帯に数が出ている", ...bass, notes: { all: true }, seen: COUNT },
  {
    name: "notes-frame",
    shows: "空いたところから囲んでいるところ。触れたノートに印が付いている",
    ...bass,
    notes: { frame: { from: [0.02, 0.03], to: [0.6, 0.97] } },
  },
  {
    name: "notes-pulled",
    shows: "選んだノートを、まとめて動かしているところ",
    ...bass,
    notes: { all: true, pull: { x: 24, y: -16 } },
  },
  {
    name: "notes-copied",
    shows: "Option を押して、選んだノートの写しを動かしているところ。もとのノートは動かない",
    ...bass,
    notes: { all: true, copy: { x: 24, y: -16 } },
  },
  {
    name: "notes-quantize",
    shows: "選んだノートを格子にそろえる・形を変える欄。帯の、うしろのボタンの場所を使う",
    ...bass,
    last: "ノートをそろえる",
    notes: { all: true },
    seen: { ...COUNT, ".quantize-panel": 1, ".quantize-panel button": 8 },
  },
  {
    name: "notes-louder",
    shows: "選んだノートの強さを、まとめて下げているところ",
    ...bass,
    notes: { all: true, louder: -10 },
  },
  {
    name: "notes-out-of-view",
    shows: "選んだノートの一部が、表示範囲の外にある",
    ...bass,
    notes: { all: true, higher: true },
    seen: COUNT,
  },
];
