// 途中のもの (src/test/unfinishedCases.ts) のうち、録音のものと、曲の画面のものと、シーンの行のもの。録音のものが付いているのは、文書ではなく、アプリのテイクと音声の設定。
import { act, fireEvent, screen } from "@testing-library/react";
import { audioBecomes } from "./appHarness";
import { settled } from "./chainHarness";
import { audioReport, audioStatus } from "./fixtures";
import { recordingBecomes, takesBecome } from "./recordingHarness";
import { openTakes, storedTake, studio, takeList, takeResult } from "./recordingScene";
import { press } from "./screenSteps";
import { SCENE_CASES } from "./sceneUnfinished";
import { SONG_CASES } from "./songScreens";
import type { Unfinished } from "./unfinishedCases";

const enter = () => {
  fireEvent.keyDown(document.activeElement ?? document.body, { key: "Enter" });
};
let endings = 0;

export const RECORDING_CASES: Unfinished[] = [
  ...SONG_CASES,
  ...SCENE_CASES,
  {
    what: "the question before discarding a take",
    owner: "components/TakesDialog.tsx",
    begin: async () => {
      await openTakes();
      const discard = screen.getByRole("button", { name: /Voice › Verse を捨てる$/u });
      fireEvent.click(discard);
      await settled();
      return () => {
        // 尋ねていた「捨てる」。もう出ていない。
        const yes = screen.queryByRole("button", { name: "捨てる" });
        if (yes !== null) fireEvent.click(yes);
      };
    },
    trace: "[data-operation=take_discard]:not([aria-label])",
    from: studio(),
    gone: studio(),
    outside: (there) => {
      takesBecome(there ? takeList(storedTake()) : takeList());
      // 録音が 1 つ終わると、開いている一覧は読み直される。
      endings += 1;
      recordingBecomes({ take: takeResult({ take: `00000000000000d1.${endings}` }) });
    },
  },
  {
    what: "a recording offset",
    owner: "hooks/useDrafts.ts",
    begin: async () => {
      await press("音声の設定");
      await press("Input");
      const field = screen.getByRole("textbox", { name: "録音のずらし (フレーム)" });
      field.focus();
      fireEvent.change(field, { target: { value: "77" } });
      return enter;
    },
    trace: 'input[value="77"]',
    from: studio(),
    gone: studio(),
    outside: (there) => {
      const { settings } = audioStatus();
      const input = { device: "default", channels: "1", offset_frames: there ? 0 : 12 } as const;
      act(() => {
        audioBecomes(audioReport(audioStatus({ serial: there ? 3 : 2, settings: { ...settings, input } })));
      });
    },
  },
];
