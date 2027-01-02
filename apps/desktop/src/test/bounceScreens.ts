// 押して回るテスト (src/test/operationScreens.ts) の画面のうち、トラックのバウンスと、MIDI ファイルのもの。
import type { BounceReport } from "../types";
import { answering } from "./appHarness";
import { MIDI_FILE_SCREENS } from "./midiFileScreens";
import { button, dialog, press } from "./screenSteps";

/** 新しいトラックは、いまある最初のトラックのつもり: 「見る」が出る。 */
const REPORT: BounceReport = {
  asset: 40,
  track: 10,
  scene: 1,
  sample_rate: 48000,
  frames: 96000,
  peak_db: -6,
  samples_over_0db: 0,
  follows_tempo: true,
  follow_left: false,
};

const open = async () => {
  await press("Bass のデバイスチェーン");
  await press("行き先の面");
  await press("Bass をバウンスする");
  await dialog("Bass をバウンス");
};

export const BOUNCE_SCREENS: Record<string, () => Promise<unknown>> = {
  ...MIDI_FILE_SCREENS,
  "the bounce of a clip": open,
  "a bounce that is done": async () => {
    await open();
    answering({ bounced: REPORT });
    await press("バウンス");
    await button("バウンスの結果を片づける");
    answering({});
  },
};
