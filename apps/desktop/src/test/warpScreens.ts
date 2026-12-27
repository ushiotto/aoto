// ワープを入れたオーディオクリップを開いた画面: 途中のもの (unfinished.test.tsx) と、押して回る画面 (operations.test.tsx)。
import { act, fireEvent, screen } from "@testing-library/react";
import { external } from "./appHarness";
import { settled } from "./chainHarness";
import { song, warped } from "./clipHarness";
import { press } from "./screenSteps";
import type { Unfinished } from "./unfinishedCases";

const WARPED = song({ warp: warped() });
/** クリップを開き、真ん中のマーカーを選ぶ。 */
async function choose() {
  await press("Loops シーン1 Break");
  const strip = screen.getByRole("listbox", { name: "ワープのマーカー" });
  strip.focus();
  for (const _ of [1, 2]) fireEvent.keyDown(strip, { key: "ArrowRight", metaKey: true });
}

const without = { ...warped(), markers: warped().markers.toSpliced(1, 1) };

export const WARP_CASES: Unfinished[] = [
  {
    what: "a beat being typed for a warp marker",
    owner: "hooks/useMarkers.ts",
    begin: async () => {
      await choose();
      await press("選んだマーカーの拍を打ち込む");
      const field = screen.getByRole("textbox", { name: "選んだマーカーの新しい拍" });
      field.focus();
      fireEvent.change(field, { target: { value: "0.5" } });
      return () => {
        fireEvent.keyDown(document.activeElement ?? document.body, { key: "Enter" });
      };
    },
    trace: "input.marker-beat",
    from: WARPED,
    gone: song({ warp: without }),
  },
];

export const WARP_SCREENS: Record<string, () => Promise<unknown>> = {
  "an audio clip with warp on and a marker chosen": async () => {
    act(() => {
      external({ project: WARPED }, { op: "show" });
    });
    await choose();
    await settled();
  },
};
