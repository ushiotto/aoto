// チェーンの複製: 画面の断りは、モデルが断るときと、過不足なく同じか。
import { expect, test } from "vitest";
import { RACK_PLACES } from "../../visual/scripts/rack_places";
import { RACK_LIMITS } from "../parameters";
import { gainDevice } from "../test/deviceFixtures";
import { track } from "../test/fixtures";
import { chainOfRack, rackOf } from "../test/rackFixtures";
import { duplicateRefusal, stayedText } from "./rackEdit";
import { racksOf } from "./racks";

const hostOf = (at: number) => track({ devices: RACK_PLACES[at]?.devices ?? [], racks: RACK_PLACES[at]?.racks ?? [] });

test("the button works exactly where the app copies the chain", () => {
  const seen = RACK_PLACES.map((_, at) => {
    const host = hostOf(at);
    return racksOf(host).map((rack) => rack.chains.map((chain) => duplicateRefusal(host, rack, chain) === null));
  });
  expect(seen).toEqual(RACK_PLACES.map(({ copies }) => copies));
  expect(new Set(seen.flat(2))).toEqual(new Set([true, false]));
});

const devices = (count: number) => Array.from({ length: count }, (_, at) => gainDevice(at + 1));
const target = (device: number, param: "gain_db" | "pan" = "gain_db") => ({ device, param, from: 0, to: 1 }) as const;

test("each reason names its limit, and the macro that has no room", () => {
  const wide = chainOfRack(71, [1, 2, 3, 4, 5, 6, 7, 8]);
  const long = track({ devices: devices(8), racks: [rackOf(70, wide)] });
  expect(duplicateRefusal(long, rackOf(70, wide), wide)).toBe(
    `デバイスは、音源のほかに ${RACK_LIMITS.effects} 個までです。複製すると、8 個増えます`,
  );
  const half = chainOfRack(71, [1, 2, 3, 4]);
  const macro = (id: number, name: string, count: number) => ({
    id,
    name,
    value: 0,
    targets: devices(count).map(({ id: device }) => target(device)),
  });
  const host = track({ devices: devices(5) });
  const fits = { ...rackOf(70, half), macros: [macro(90, "Push", 4)] };
  expect(duplicateRefusal(host, fits, half)).toBeNull();
  // 5 つめの先は、ほかのチェーンのデバイス。写す 4 つと合わせて 9 つになる。
  const over = { ...rackOf(70, half, chainOfRack(72, [5])), macros: [macro(90, "Push", 4), macro(91, "", 5)] };
  expect(duplicateRefusal(host, over, half)).toMatch(/^M2 の先が.*8 個を超えます/u);
});

test("only the copy tells what stayed with the original, and only what there was", () => {
  const own = { track: 10, rack: 70, chain: 72, envelopes: 2, lfo_targets: 0, mappings: 1 } as const;
  expect(stayedText([own], chainOfRack(72, []))).toBe("もとのチェーンに残したもの: エンベロープ 2、MIDI の割り当て 1");
  expect(stayedText([own], chainOfRack(71, []))).toBe("");
  expect(stayedText([], chainOfRack(72, []))).toBe("");
});
