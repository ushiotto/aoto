// MIDI ファイルを空のスロットに置く・書き出すところを撮る状態 (visual/shots.ts の一覧に入る)。台本は visual/scripts/dialogs.ts。
import type { Shot } from "./shots";

/** Lead のシーン 1: 空のスロット。 */
const LEAD = { right: 2, down: 0 };
const REESE = { right: 1, down: 1 };

export const MIDI_SHOTS: Shot[] = [
  {
    name: "midi-slot",
    shows: "ノートのトラックの空のスロットを選んだところ: MIDI ファイルを選ぶボタン",
    script: "demo",
    dialogs: { script: "midi_placed", presses: [], slot: LEAD, shows: null },
  },
  {
    name: "midi-tracks",
    shows:
      "MIDI ファイルのトラックを選ぶダイアログ: 数と音域、チャンネル、入らないもの、ファイルのテンポと、途中の変化を曲に置くと変わること",
    script: "demo",
    dialogs: {
      script: "midi_placed",
      presses: ["MIDI ファイル…", { list: "途中のテンポの変化", option: "曲の頭から" }],
      slot: LEAD,
      shows: "MIDI ファイルのトラックを置く",
    },
  },
  {
    name: "midi-placed",
    shows: "選んだトラックを置いた: クリップが開き、帯に数が出る",
    script: "demo",
    dialogs: { script: "midi_placed", presses: ["MIDI ファイル…", "置く"], slot: LEAD, shows: null },
  },
  {
    name: "midi-written",
    shows: "開いているクリップのノートを書き出した。結果の帯に、ファイルの名前と数が出る",
    script: "demo",
    dialogs: {
      script: "midi_written",
      presses: ["音を書き出す", "開いているクリップのノート…"],
      slot: REESE,
      shows: null,
    },
  },
];
