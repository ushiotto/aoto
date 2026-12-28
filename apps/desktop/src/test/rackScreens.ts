// 押して回る画面 (src/test/operationScreens.ts) のうち、ラックのあるチェーンの欄。
import { act } from "@testing-library/react";
import { external } from "./appHarness";
import { project, track } from "./fixtures";
import { chainOfRack, rackOf } from "./rackFixtures";
import { press } from "./screenSteps";

const [, drive = 0, crush = 0, filter = 0] = track().devices.map(({ id }) => id);
/** ほどけるラックと、チェーンを足せて消せるラック。 */
const RACKS = [rackOf(70, chainOfRack(71, [drive])), rackOf(75, chainOfRack(76, [crush]), chainOfRack(77, [filter]))];

export const RACK_SCREENS: Record<string, () => Promise<unknown>> = {
  "the device chain with racks": async () => {
    act(() => {
      external({ project: project({ tracks: [track({ racks: RACKS })] }) }, { op: "show" });
    });
    await press("Bass のデバイスチェーン");
    await press("Bass 5 Gain");
  },
};
