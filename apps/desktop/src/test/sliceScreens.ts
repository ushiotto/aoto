// オーディオクリップを切り分ける段: 途中のもの (unfinished.test.tsx) と、押して回る画面 (operations.test.tsx)。
import { act, fireEvent } from "@testing-library/react";
import { answering, external } from "./appHarness";
import { settled } from "./chainHarness";
import { song, states } from "./clipHarness";
import { press } from "./screenSteps";
import { click, cutButton, pressAt, sliceApp, strip } from "./sliceScene";
import type { Unfinished } from "./unfinishedCases";

const SOUND = song();

/** クリップを開き、切り分ける段を開いて、線を 1 本足す。 */
async function cutting() {
  answering(sliceApp());
  await press("Loops シーン1 Break");
  await settled();
  await click("スライス");
  await pressAt(200);
}

export const SLICE_CASES: Unfinished[] = [
  {
    what: "lines drawn before a clip is cut",
    owner: "hooks/useSlices.ts",
    begin: async () => {
      await cutting();
      return () => {
        fireEvent.click(cutButton());
      };
    },
    trace: ".slice-cuts",
    from: SOUND,
    gone: song({ region: { start: 0, end: 24_000 } }),
  },
  {
    what: "a line that is chosen",
    owner: "hooks/useSliceHand.ts",
    begin: async () => {
      await cutting();
      const own = strip();
      own.focus();
      return () => {
        fireEvent.keyDown(own, { key: "Delete" });
      };
    },
    trace: ".marker-strip .marker.chosen",
    from: SOUND,
    gone: song({}, null),
  },
];

export const SLICE_SCREENS: Record<string, () => Promise<unknown>> = {
  "an audio clip being sliced": async () => {
    act(() => {
      external({ project: SOUND, samples: states() }, { op: "show" });
    });
    await cutting();
  },
  "an audio clip that was sliced": async () => {
    act(() => {
      external({ project: SOUND, samples: states() }, { op: "show" });
    });
    await cutting();
    await click("切り分ける");
  },
};
