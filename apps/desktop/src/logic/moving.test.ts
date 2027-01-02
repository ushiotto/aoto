import { describe, expect, it } from "vitest";
import type { MovingChange } from "../types";
import { nameOf } from "./driven";
import { view } from "../test/fixtures";
import { createMovingFeed, movedValue, received } from "./moving";
import { macroKey, sendKey } from "./owner";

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

  it("つまみは、持ち主で引ける: デバイスの値、マクロの位置、センドの量", () => {
    const feed = createMovingFeed();
    const seen = view();
    const targets = [
      { track: 7, target: { type: "device_param", device: 30, param: "drive_db" } as const },
      { track: 7, target: { type: "macro", macro: 40 } as const },
      { track: 7, target: { type: "send_level", to: 9 } as const },
    ];
    feed.put({ document: seen.document, list: 1, targets, values: [3, 0.5, -12] });
    const under = feed.under(seen);
    const found = [
      under(30, "drive_db"),
      under(macroKey(40), "share"),
      under(sendKey(7, 9), "level_db"),
      under(30, "gain_db"),
      under(macroKey(41), "share"),
      under(sendKey(9, 7), "level_db"),
    ];
    expect(found).toMatchObject([{ value: 3 }, { value: 0.5 }, { value: -12 }, null, null, null]);
    expect(found[1]?.resume).toEqual({
      type: "envelope_resume",
      scope: { type: "value", track: { id: 7 }, target: { type: "macro", macro: { id: 40 } } },
    });
  });

  it("選ぶパラメータは、種類で引ける。数と、手が上書きしたものは、引けない", () => {
    const feed = createMovingFeed();
    const seen = view();
    const on = { type: "device_param", device: 30, param: "eq_bell1" } as const;
    const hz = { ...on, param: "eq_bell1_hz" } as const;
    const targets = [on, hz].map((target) => ({ track: 7, target }));
    feed.put({ document: seen.document, list: 1, targets, values: ["disabled", 500] });
    const kindAt = feed.kindAt(seen);
    expect([kindAt(30, "eq_bell1"), kindAt(30, "eq_bell1_hz"), kindAt(31, "eq_bell1")]).toEqual([
      "disabled",
      null,
      null,
    ]);
    const overrides = [{ track: 7, target: on, launch: 1 }];
    const held = { ...seen, playhead: { ...seen.playhead, overrides } };
    expect(feed.kindAt(held)(30, "eq_bell1")).toBeNull();
  });
});
