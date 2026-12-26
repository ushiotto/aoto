// 押して回るテスト (src/test/operationScreens.ts) の画面のうち、録音のもの。
import { fireEvent } from "@testing-library/react";
import { recordingBecomes } from "./recordingHarness";
import { openEmptySlot, openTakes, recording, takeResult } from "./recordingScene";
import { button, dialog, press, shown } from "./screenSteps";

export const RECORDING_SCREENS: Record<string, () => Promise<unknown>> = {
  "the input for recording": async () => {
    await press("音声の設定");
    await press("Input");
    await button("テイク…");
  },
  "the punch range": async () => {
    await press("パンチの範囲");
    await button("Punch");
  },
  "a recording that runs": async () => {
    recordingBecomes({ recording: recording() });
    await button("録音を終える");
  },
  "a recording that left a take": async () => {
    recordingBecomes({ take: takeResult({ fate: { state: "kept", why: "the slot is taken" } }) });
    await button("録音の結果を片づける");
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
