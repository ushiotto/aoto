// 押して回る画面 (src/test/operationScreens.ts) のうち、ラックのあるチェーンの欄。
import { act } from "@testing-library/react";
import { external } from "./appHarness";
import { project, track } from "./fixtures";
import { drumTrack, padOn } from "./padFixture";
import { chainOfRack, macroOf, rackOf } from "./rackFixtures";
import { press } from "./screenSteps";

const [, drive = 0, crush = 0, filter = 0] = track().devices.map(({ id }) => id);
const PUSH = macroOf(78, [{ device: drive, param: "drive_db", from: 0, to: 24 }]);
/** ほどけて、マクロのあるラックと、チェーンを足せて消せるラック。 */
const RACKS = [
  { ...rackOf(70, chainOfRack(71, [drive])), macros: [PUSH] },
  rackOf(75, chainOfRack(76, [crush]), chainOfRack(77, [filter])),
];

/** 名前のあるパッドを 1 枚持つ、ドラムのトラック。 */
export const KICK_TRACK = { ...drumTrack([padOn(601, 36, null, { name: "Kick" })]), id: 600 };

export const RACK_SCREENS: Record<string, () => Promise<unknown>> = {
  "the device chain with racks": async () => {
    act(() => {
      external({ project: project({ tracks: [track({ racks: RACKS })] }) }, { op: "show" });
    });
    await press("Bass のデバイスチェーン");
    await press("Bass 5 Gain");
    await press("Bass ラック 1 マクロ 1 の設定");
  },
};
