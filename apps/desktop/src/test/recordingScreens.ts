// 押して回るテスト (src/test/operationScreens.ts) の画面のうち、録音のものと、曲の画面、音の書き出し、バウンス。
import { act, fireEvent } from "@testing-library/react";
import { external, tellJob, tellMeters } from "./appHarness";
import { recordingBecomes } from "./recordingHarness";
import { kept, monitored, openEmptySlot, openTakes, recording, takeResult } from "./recordingScene";
import { view } from "./fixtures";
import { live, performingBecomes, recorded } from "./performingHarness";
import { button, dialog, press, shown } from "./screenSteps";
import { BOUNCE_SCREENS } from "./bounceScreens";
import { EXPORT_SCREENS } from "./exportScreens";
import { SONG_SCREENS } from "./songScreens";

export const RECORDING_SCREENS: Record<string, () => Promise<unknown>> = {
  ...SONG_SCREENS,
  ...EXPORT_SCREENS,
  ...BOUNCE_SCREENS,
  "the input for recording": async () => {
    await press("音声の設定");
    await press("Input");
    await button("テイク…");
  },
  "a job that runs, and the loudness of the master": async () => {
    tellJob({ id: "00000000000000b1.3", kind: "import", state: "running", done_bytes: 1, total_bytes: 4 });
    const silent = { peak_db: [null, null], rms_db: [null, null], samples_over_0db: 0, samples_not_finite: 0 } as const;
    const loudness = { momentary_lufs: -9, short_term_lufs: -10, integrated_lufs: -11, true_peak_db: 0, missing_ms: 0 };
    await tellMeters({
      tracks: [],
      master: { ...silent, peak_db: [null, null], rms_db: [null, null] },
      reductions: [],
      loudness,
    });
    await button("マスターの大きさを測り直す");
  },
  "the punch range": async () => {
    await press("パンチの範囲");
    await button("Punch");
  },
  "a song that wants to hear the input": async () => {
    act(() => {
      external({ project: monitored("in") }, { op: "show" });
    });
    await button("入力を聞く");
  },
  "a recording that runs": async () => {
    recordingBecomes({ recording: recording() });
    await button("録音を終える");
  },
  "a recording that left a take": async () => {
    recordingBecomes({ take: takeResult({ fate: kept() }) });
    await button("録音の結果を片づける");
  },
  "a performance that runs": async () => {
    performingBecomes(live());
    await button("捨てる");
  },
  "a performance that was laid": async () => {
    const sources = [{ track: 10, source: "session" as const, next: null, target: null }];
    const playhead = { ...view().playhead, sources };
    performingBecomes(null, { playhead, revision: 5, song_recorded: recorded({ revision: 5 }) });
    await button("曲を聞く");
  },
  "an empty slot of an audio track that is armed": async () => {
    await openEmptySlot();
    await button("録音");
  },
  "an empty slot of an audio track that is not armed": async () => {
    await openEmptySlot(false);
    await button("録音の対象にする");
  },
  "the takes": async () => {
    await openTakes();
  },
  "the question before discarding a take": async () => {
    await openTakes();
    await shown("button", "捨てる…", (element) => element.textContent === "捨てる…").then((row) =>
      fireEvent.click(row),
    );
    await dialog("このテイクを捨てますか?");
  },
};
