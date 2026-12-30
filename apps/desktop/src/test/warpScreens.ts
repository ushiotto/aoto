// ワープを入れたオーディオクリップを開いた画面: 途中のもの (unfinished.test.tsx) と、押して回る画面 (operationPresses.ts)。LFO の段の分も、ここから渡す。
import { act, fireEvent, screen } from "@testing-library/react";
import { vi } from "vitest";
import { external, holdNextAnswer } from "./appHarness";
import { down, move, settled, up } from "./chainHarness";
import { audioClip } from "./clipFixtures";
import { song, warped } from "./clipHarness";
import { LFO_CASES, LFO_SCREENS } from "./lfoScreens";
import { press } from "./screenSteps";
import { SLICE_CASES, SLICE_SCREENS } from "./sliceScreens";
import type { Unfinished } from "./unfinishedCases";

const WARPED = song({ warp: warped() });
/** 帯。480 px。 */
function strip() {
  const found = screen.getByRole("listbox", { name: "ワープのマーカー" });
  vi.spyOn(found, "getBoundingClientRect").mockReturnValue(new DOMRect(0, 0, 480, 16));
  return found;
}

/** クリップを開き、真ん中のマーカーを選ぶ。 */
async function choose() {
  await press("Loops シーン1 Break");
  await settled();
  strip().focus();
  for (const _ of [1, 2]) fireEvent.keyDown(strip(), { key: "ArrowRight", metaKey: true });
}

const without = { ...warped(), markers: warped().markers.toSpliced(1, 1) };

export const WARP_CASES: Unfinished[] = [
  ...LFO_CASES,
  ...SLICE_CASES,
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
  {
    what: "a warp marker being dragged",
    owner: "hooks/useLineDrag.ts",
    begin: async () => {
      await press("Loops シーン1 Break");
      await settled();
      down(strip(), 240);
      move(strip(), 280);
      return () => {
        move(strip(), 280);
        up(strip(), 280);
      };
    },
    trace: ".marker-strip.dragging",
    from: WARPED,
    gone: song({ warp: without }),
  },
  {
    what: "a warp marker let go, with its answer still to come",
    owner: "hooks/useOnWay.ts",
    begin: async () => {
      await press("Loops シーン1 Break");
      await settled();
      const deliver = holdNextAnswer();
      down(strip(), 240);
      up(strip(), 280);
      await settled();
      return deliver;
    },
    trace: '.marker[aria-label="1 拍目、583.3 ms"]',
    from: WARPED,
    gone: song({ warp: without }),
  },
  {
    what: "a wave that is zoomed into",
    owner: "hooks/useWaveWindow.ts",
    begin: async () => {
      await press("Loops シーン1 Break");
      await press("波形を拡大");
      return () => {
        fireEvent.click(screen.getByRole("button", { name: "波形を縮小" }));
      };
    },
    trace: ".wave-sight",
    from: WARPED,
    gone: song({}, audioClip({ id: 51, asset: 72 })),
  },
  {
    what: "the bars being typed for a region",
    owner: "hooks/useDrafts.ts",
    begin: async () => {
      await press("Loops シーン1 Break");
      await settled();
      const field = screen.getByRole("textbox", { name: "鳴らす区間の小節の数" });
      field.focus();
      fireEvent.change(field, { target: { value: "1" } });
      return () => {
        fireEvent.keyDown(document.activeElement ?? document.body, { key: "Enter" });
      };
    },
    trace: 'input[value="1"]',
    // もとのテンポが無い: 区間や拍子が変わっても、欄は空のまま。
    from: song(),
    gone: song({ region: { start: 0, end: 24_000 } }),
  },
];

export const WARP_SCREENS: Record<string, () => Promise<unknown>> = {
  ...LFO_SCREENS,
  ...SLICE_SCREENS,
  "an audio clip with warp on and a marker chosen": async () => {
    act(() => {
      external({ project: WARPED }, { op: "show" });
    });
    await choose();
    await settled();
  },
};
