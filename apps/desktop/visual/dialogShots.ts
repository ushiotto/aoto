// 保存の競合と、前の起動が残した作業のダイアログと、進んでいる仕事と、音の書き出しと、プリセットの、撮る状態。台本は visual/scripts/dialogs.ts。
import { EXPORT_SHOTS } from "./exportShots";
import { MIDI_SHOTS } from "./midiShots";
import { PRESET_SHOTS } from "./presetShots";
import type { Shot } from "./shots";

export const DIALOG_SHOTS: Shot[] = [
  {
    name: "conflict",
    shows: "保存しようとしたら、ファイルがほかで書き換えられていた。見つかった版と、選べること",
    script: "demo",
    dialogs: { script: "conflict", presses: ["Save"], shows: "ファイルが、ほかで書き換えられています" },
  },
  {
    name: "conflict-again",
    shows: "見た版を置き換えようとしたら、ファイルがまた変わっていた。新しい版を見せて、尋ね直す",
    script: "demo",
    dialogs: {
      script: "conflict",
      presses: ["Save", "この版を置き換える"],
      shows: "確かめているあいだに、ファイルがまた変わりました",
    },
  },
  {
    name: "conflict-replace",
    shows: "また変わった版を置き換える前に、その版を見せて、別に確かめる",
    script: "demo",
    dialogs: {
      script: "conflict",
      presses: ["Save", "この版を置き換える", "この版を置き換える…"],
      shows: "新しい版を置き換えますか?",
    },
  },
  {
    name: "conflict-reopen",
    shows: "ディスクの版を開き直すと、保存していない編集が失われる。確かめる",
    script: "demo",
    dialogs: {
      script: "conflict",
      presses: ["Save", "ディスクの版を開き直す"],
      shows: "保存していない編集を捨てて、開き直しますか?",
    },
  },
  {
    name: "recovery",
    shows: "起動したとき、前の起動の作業が 3 つ残っていた (1 つは、まだ保存していなかったもの。1 つは、読めない)",
    script: "demo",
    dialogs: { script: "recovery", presses: [], shows: "前の起動の、保存していない作業があります" },
  },
  {
    name: "recovery-mismatch",
    shows: "取り戻そうとしたら、ファイルの中身が作業を始めたときと違った。何が違うかを言って、確かめる",
    script: "demo",
    dialogs: {
      script: "recovery",
      presses: ["night drive.aoto の作業を取り戻す"],
      shows: "ファイルの中身が、作業を始めたときと違います",
    },
  },
  {
    name: "recovery-discard",
    shows: "作業を捨てる前に確かめる",
    script: "demo",
    dialogs: { script: "recovery", presses: ["night drive.aoto の作業を捨てる"], shows: "この作業を捨てますか?" },
  },
  {
    name: "recovery-done",
    shows: "取り戻した。まだ保存していない",
    script: "demo",
    dialogs: {
      script: "recovery",
      presses: ["night drive.aoto の作業を取り戻す", "それでも取り戻す"],
      shows: "作業を取り戻しました",
    },
  },
  {
    name: "recovery-later",
    shows: "「あとで」を選んだ。下の帯に、残っている作業のしるしだけが出る",
    script: "demo",
    dialogs: { script: "recovery", presses: ["あとで"], shows: null },
  },
  {
    name: "protection-degraded",
    shows: "保存していない編集を記録できていない。下の帯に、理由と、残っている作業のしるしが出る",
    script: "demo",
    dialogs: { script: "degraded", presses: ["あとで"], shows: null },
  },
  {
    name: "job-running",
    shows: "大きな音声ファイルを取り込んでいる。下の帯に、進み具合と「やめる」が出る",
    script: "demo",
    dialogs: { script: "job", presses: [], shows: null },
  },
  {
    name: "job-cancelling",
    shows: "取り込みをやめた。片づくまで、下の帯に「やめています」と出る",
    script: "demo",
    dialogs: { script: "job", presses: ["やめる"], shows: null },
  },
  ...EXPORT_SHOTS,
  ...MIDI_SHOTS,
  ...PRESET_SHOTS,
];
