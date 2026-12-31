// クリップかシーンかトラックをドラッグで運んでいる途中と、シーンを消す前の問いを撮る状態 (visual/shots.ts の一覧に入る)。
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
  {
    name: "scene-carried",
    shows: "シーン Drop を、上へ運んでいる。元の行は薄く、入る場所に線が出る",
    script: "demo",
    carries: { from: "シーン 3 Drop の名前を変える・動かす", to: "シーン 1 Intro の名前を変える・動かす" },
  },
  {
    name: "track-carried",
    shows: "Lead の列を、左へ運んでいる。元の列は薄く、入る場所に線が出る",
    script: "demo",
    carries: { from: "Lead の名前を変える", to: "Kick の名前を変える" },
  },
  {
    name: "scene-asking",
    shows: "シーン Drop を消してよいか、一緒に消えるクリップの数を言って尋ねている",
    script: "demo",
    opens: "シーン Drop を消す",
  },
  {
    name: "file-over-slot",
    shows: "Finder から音声ファイルを、空のスロットの上まで運んだ: スロットの印と、落とすと何が起きるかの 1 行",
    script: "demo",
    dialogs: { script: "clips", presses: [], slot: { right: 6, down: 3 }, shows: null },
    files: { names: ["Amen.wav"], to: "Loops シーン4 空" },
    seen: { ".clip.landing": 1, ".drop-note": 1 },
  },
  {
    name: "files-over-slots",
    shows:
      "Finder から 3 つ運んできた: 入る空のスロットすべてに、入る音の名前。いくつがどこから入り、何を飛ばすかの 1 行",
    script: "demo",
    dialogs: { script: "clips", presses: [], slot: { right: 6, down: 3 }, shows: null },
    files: { names: ["Break 10.wav", "Break 2.wav", "Amen.wav"], to: "Loops シーン4 空" },
    seen: { ".clip.landing": 3, ".drop-note": 1 },
  },
  {
    name: "files-refused",
    shows: "Finder から、空きより多く運んできた: 入らないことと、シーンがあといくつ要るかを、落とす前に言う",
    script: "demo",
    dialogs: { script: "clips", presses: [], slot: { right: 6, down: 3 }, shows: null },
    files: { names: Array.from({ length: 12 }, (_, at) => `Break ${String(at + 1)}.wav`), to: "Loops シーン4 空" },
    seen: { ".clip.refused": 1, ".drop-note": 1, ".sample-search": 1, "[data-operation=asset_import]": 1 },
  },
];
