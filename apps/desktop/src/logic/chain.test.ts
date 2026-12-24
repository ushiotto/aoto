import { expect, test } from "vitest";
import { PARAMETERS } from "../parameters";
import { devicesOf, track } from "../test/fixtures";
import { chainOf, clamp, descriptor, numberRange } from "./chain";

test("the strip sees the first device of each kind, with its number in the chain", () => {
  const chain = chainOf(track({ gain_db: -3, instrument: "kick" }));
  expect(chain.instrument).toMatchObject({ position: 1, instrument: "kick" });
  expect(chain.drive?.position).toBe(2);
  expect(chain.crush?.position).toBe(3);
  expect(chain.filter?.position).toBe(4);
  expect(chain.gain).toMatchObject({ position: 5, gain_db: -3, bypassed: false });
});

test("a chain edited from the CLI: moved, doubled and removed devices", () => {
  const { instrument, filter, gain } = devicesOf();
  const second = { ...gain, id: 99 };
  const chain = chainOf(track({ devices: [instrument, gain, second, filter] }));
  expect(chain.gain).toMatchObject({ position: 2, id: gain.id });
  expect(chain.filter?.position).toBe(4);
  expect(chain.drive).toBeUndefined();
  expect(chain.crush).toBeUndefined();
});

test("every parameter of the generated table has a descriptor", () => {
  expect(PARAMETERS.length).toBeGreaterThan(0);
  expect(PARAMETERS.map((parameter) => descriptor(parameter.id))).toEqual(PARAMETERS);
  // 数のパラメータには範囲があり、選択肢のパラメータにはない。
  const numbers = PARAMETERS.filter((parameter) => "min" in parameter.range).map((parameter) => parameter.id);
  const ranged = PARAMETERS.filter((parameter) => numberRange(parameter.id) !== null).map((parameter) => parameter.id);
  expect(ranged).toEqual(numbers);
  expect(numbers).toContain("gain_db");
  expect(numbers).not.toContain("instrument");
});

test("values are kept inside the range of the table, and off stays off", () => {
  const cutoff = numberRange("cutoff_hz");
  expect(cutoff).toMatchObject({ off: null });
  expect(clamp("cutoff_hz", 1)).toBe(cutoff?.min);
  expect(clamp("cutoff_hz", 1e9)).toBe(cutoff?.max);
  expect(clamp("cutoff_hz", 440)).toBe(440);
  expect(numberRange("crush_bits")?.off).toBe(0);
  expect(clamp("crush_bits", 0)).toBe(0);
  expect(clamp("crush_bits", 99)).toBe(numberRange("crush_bits")?.max);
  expect(clamp("instrument", 3)).toBe(3);
});
