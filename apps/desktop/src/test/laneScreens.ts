// エンベロープの欄を開いた画面: 途中のもの (unfinished.test.tsx) と、押して回る画面 (operationPresses.ts)。
import { act, fireEvent, screen } from "@testing-library/react";
import { vi } from "vitest";
import { laneKey } from "../logic/laneValues";
import type { Project } from "../types";
import { external } from "./appHarness";
import { down, move, settled, up } from "./chainHarness";
import { at, drawn, PAN } from "./laneFixtures";
import { press } from "./screenSteps";
import { WARP_SCREENS } from "./warpScreens";
import type { Unfinished } from "./unfinishedCases";

const plot = () => screen.getByRole("listbox", { name: "エンベロープの点" });
/** パンの線を開いた画面。1 拍 = 100 px。 */
async function openLane() {
  await press("Bass シーン1 Clip 1");
  await settled();
  fireEvent.change(screen.getByRole("combobox", { name: "エンベロープ" }), { target: { value: laneKey(PAN) } });
}
const laidOut = () => vi.spyOn(Element.prototype, "getBoundingClientRect").mockReturnValue(new DOMRect(0, 0, 400, 80));
/** 拍 1 に点のある、パンの線。 */
const WITH: Project = drawn([{ target: PAN, points: [at(1, 0)] }]);
/** その点から先に、曲げられる線のある、パンの線。 */
const BENDABLE: Project = drawn([{ target: PAN, points: [at(1, 0), at(3, 0.5)] }]);
const ALT = { altKey: true };

export const LANE_CASES: Unfinished[] = [
  {
    what: "a point of an envelope being dragged",
    owner: "hooks/useLane.ts",
    begin: async () => {
      await openLane();
      laidOut();
      down(plot(), 100, 40);
      move(plot(), 200, 20);
      return () => {
        move(plot(), 200, 20);
        up(plot(), 200, 20);
      };
    },
    trace: ".lane-plot.dragging",
    from: WITH,
    gone: drawn([]),
  },
  {
    what: "a line of an envelope being bent",
    owner: "hooks/useLane.ts",
    begin: async () => {
      await openLane();
      laidOut();
      down(plot(), 200, 40, ALT);
      move(plot(), 200, 20, ALT);
      return () => {
        move(plot(), 200, 20, ALT);
        up(plot(), 200, 20, ALT);
      };
    },
    trace: ".lane-plot.dragging",
    from: BENDABLE,
    gone: drawn([]),
  },
  {
    what: "a bend being typed for a line of an envelope",
    owner: "hooks/useLaneTyping.ts",
    begin: async () => {
      await openLane();
      laidOut();
      down(plot(), 100, 40);
      up(plot(), 100, 40);
      await press("次の点までの曲がりを打ち込む");
      const field = screen.getByRole("textbox", { name: "次の点までの新しい曲がり" });
      field.focus();
      fireEvent.change(field, { target: { value: "50" } });
      return () => {
        fireEvent.keyDown(document.activeElement ?? document.body, { key: "Enter" });
      };
    },
    trace: "input.lane-value",
    from: BENDABLE,
    gone: drawn([]),
  },
  {
    what: "a value being typed for a point of an envelope",
    owner: "hooks/useLaneTyping.ts",
    begin: async () => {
      await openLane();
      laidOut();
      down(plot(), 100, 40);
      up(plot(), 100, 40);
      await press("選んだ点の値を打ち込む");
      const field = screen.getByRole("textbox", { name: "選んだ点の新しい値" });
      field.focus();
      fireEvent.change(field, { target: { value: "L20" } });
      return () => {
        fireEvent.keyDown(document.activeElement ?? document.body, { key: "Enter" });
      };
    },
    trace: "input.lane-value",
    from: WITH,
    gone: drawn([]),
  },
];

/** エンベロープの欄と、オーディオクリップのワープの段。 */
export const LANE_SCREENS: Record<string, () => Promise<unknown>> = {
  ...WARP_SCREENS,
  "the envelope of a clip, with a point chosen": async () => {
    act(() => {
      external({ project: drawn([{ target: PAN, points: [at(0, 0), at(1, 0.5)] }]) }, { op: "show" });
    });
    await openLane();
    fireEvent.keyDown(plot(), { key: "ArrowLeft", metaKey: true });
    await press("選んだ点の値を打ち込む");
    fireEvent.keyDown(document.activeElement ?? document.body, { key: "Escape" });
    await settled();
  },
};
