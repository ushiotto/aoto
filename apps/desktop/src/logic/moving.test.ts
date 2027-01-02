import { describe, expect, it } from "vitest";
import type { MovingChange } from "../types";
import { nameOf } from "./driven";
import { movedValue, received } from "./moving";

const PAN = { type: "track_mix", param: "pan" } as const;
const VOLUME = { type: "track_mix", param: "volume_db" } as const;
const whole: MovingChange = {
  document: "a",
  list: 3,
  targets: [
    { track: 7, target: PAN },
    { track: "master", target: VOLUME },
  ],
  values: [0.25, -6],
};
const pan = nameOf(7, PAN);
const volume = nameOf("master", VOLUME);

describe("線が動かしている値の知らせ", () => {
  it("並びのとおりに、部品の名前で引ける", () => {
    const moved = received(null, whole);
    expect([pan, volume].map((name) => movedValue(moved, "a", name))).toEqual([0.25, -6]);
    expect(movedValue(moved, "a", nameOf(8, PAN))).toBeNull();
  });

  it("値だけの知らせは、手元の並びに当てる。手が持った値は、なくなる", () => {
    const moved = received(received(null, whole), { document: "a", list: 3, values: [null, 0] });
    expect([pan, volume].map((name) => movedValue(moved, "a", name))).toEqual([null, 0]);
  });

  it("別の並びか、別の文書への、遅れた知らせは捨てる", () => {
    const moved = received(null, whole);
    for (const late of [
      { document: "a", list: 2, values: [1, 1] },
      { document: "b", list: 3, values: [1, 1] },
    ])
      expect(received(moved, late)).toBe(moved);
    expect(received(null, { document: "a", list: 3, values: [1, 1] })).toBeNull();
  });

  it("別の文書の部品には、同じ名前でも出さない", () => {
    expect(movedValue(received(null, whole), "b", pan)).toBeNull();
  });
});
