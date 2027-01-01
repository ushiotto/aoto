import { expect, test } from "vitest";
import { project, track } from "../test/fixtures";
import { chainOfRack, macroOf, rackOf } from "../test/rackFixtures";
import type { DroppedEnvelope, DroppedMapping, Project } from "../types";
import { aftermathText } from "./aftermath";

const macros = [macroOf(90, [], { name: "Push" }), macroOf(91)];
const rack = { ...rackOf(70, chainOfRack(71, [], { name: "Dirt" })), macros };
const SONG: Project = project({
  tracks: [track({ id: 10, name: "Bass", racks: [rack] }), track({ id: 11, name: "Space" })],
});
const told = (after: Omit<Parameters<typeof aftermathText>[0], "project">) =>
  aftermathText({ project: SONG, ...after });

const line = (target: DroppedEnvelope["target"]): DroppedEnvelope => ({ clip: 5, track: 10, target });

test("an edit that left nothing behind says nothing", () => {
  expect(told({})).toBeNull();
  expect(told({ dropped_mappings: [], stayed_targets: [] })).toBeNull();
});

test("the lines a moved clip left are told by the track it came from", () => {
  const lost = [
    line({ type: "device_param", device: 3, param: "cutoff_hz" }),
    line({ type: "track_mix", param: "pan" }),
    line({ type: "send_level", to: 11 }),
  ];
  expect(told({ dropped_envelopes: lost })).toBe(
    "先のない線 3 本が外れた (Undo で戻る): Bass のクリップ: Filter Cutoff、パン、→ Space",
  );
});

test("a line of a macro is told by the name or the number of the macro", () => {
  const lost = [90, 91, 92].map((macro) => line({ type: "macro", macro }));
  expect(told({ dropped_envelopes: lost })).toMatch(/Push、M2、マクロ$/u);
});

test("the targets of each macro stand together, and only three are named", () => {
  const lost = { track: 10, rack: 70, macro: 90, device: 3, param: "cutoff_hz" } as const;
  const more = [lost, { ...lost, macro: 91, param: "drive_db" }, { ...lost, param: "resonance" }] as const;
  expect(told({ dropped_macro_targets: [...more] })).toBe(
    "マクロの先 3 個が外れた (Undo で戻る): Push: Filter Cutoff、Filter Resonance、M2: Drive Drive",
  );
  expect(told({ dropped_macro_targets: Array.from({ length: 5 }, () => lost) })).toBe(
    "マクロの先 5 個が外れた (Undo で戻る): Push: Filter Cutoff、Filter Cutoff、Filter Cutoff、ほか 2",
  );
});

test.each<[DroppedMapping["target"], string | null, string | null, string]>([
  [{ type: "device_param", track: 99, device: 3, param: "cutoff_hz" }, "Kick", null, "Kick · Filter Cutoff"],
  [{ type: "device_param", track: "master", device: 3, param: "gain_db" }, null, null, "Master · Gain Gain"],
  [{ type: "macro", track: 99, macro: 1 }, "Kick", "Push", "Kick · Push"],
  [{ type: "send_level", track: 99, to: 98 }, "Kick", "Echo", "Kick → Echo"],
  [{ type: "track_mix", track: 99, param: "volume_db" }, "Kick", null, "Kick · 音量"],
  [{ type: "clip_launch", track: 99, scene: 1 }, "Kick", null, "Kick · クリップ"],
  [{ type: "track_stop", track: 99 }, "Kick", null, "Kick · クリップを止める"],
  [{ type: "track_arm", track: 99 }, "Kick", null, "Kick · R"],
  [{ type: "track_mute", track: 99 }, "Kick", null, "Kick · ミュート"],
  [{ type: "track_solo", track: 99 }, "Kick", null, "Kick · ソロ"],
  [{ type: "track_off", track: 99 }, "Kick", null, "Kick · オフ"],
])("a mapping that went with %o is told with the names of what is gone", (target, on, name, text) => {
  const lost = { source: { input: null, channel: 1, control: { cc: 74 } }, target, track: on, name };
  expect(told({ dropped_mappings: [lost] })).toBe(`MIDI の割り当て 1 個が消えた (Undo で戻る): 1/cc/74 (${text})`);
});

test("hidden pads that went are lost, and pads that came back are not", () => {
  expect(told({ dropped_pads: [{ track: 10, pads: 12 }] })).toBe(
    "隠れていたドラムのパッド 12 枚が消えた (Undo で戻る): Bass",
  );
  expect(told({ unchained_pads: [{ track: 10, pads: 2 }] })).toBe(
    "出ていたチェーンがなくなり、パッド 2 枚が名指しなしに戻った (Undo で戻る): Bass",
  );
  expect(told({ returned_pads: [{ track: 10, pads: 3 }] })).toBe("前に作ったパッドも戻り、いま 3 枚: Bass");
});

test("what stayed with a copied chain is not lost, so nothing is promised to come back", () => {
  const stayed = { track: 10, rack: 70, chain: 71, envelopes: 2, lfo_targets: 0, mappings: 1 } as const;
  expect(told({ stayed_targets: [stayed] })).toBe(
    "もとのチェーンに 3 個を残した: Dirt の写し: エンベロープ 2、MIDI の割り当て 1",
  );
});

test("what went with a deleted range is counted, and only the kinds that went", () => {
  expect(told({ removed_time: [{ placements: 3, points: 2, tempos: 0, signatures: 0 }] })).toBe(
    "曲から配置 3 個と線の点 2 個が消えた (Undo で戻る)",
  );
  const several = [
    { placements: 0, points: 2, tempos: 0, signatures: 1 },
    { placements: 0, points: 5, tempos: 3, signatures: 1 },
  ];
  expect(told({ removed_time: several })).toBe(
    "曲から線の点 7 個とテンポの変化 3 個と拍子の変化 2 個が消えた (Undo で戻る)",
  );
});

test("everything one edit did comes before any name, and only what was lost comes back", () => {
  const target = { track: 10, rack: 70, macro: 90, device: 3, param: "cutoff_hz" } as const;
  const source = { input: null, channel: 1, control: { cc: 74 } } as const;
  const mapping = { source, target: { type: "track_mute", track: 99 }, track: "Kick", name: null } as const;
  const stayed = { track: 10, rack: 70, chain: 71, envelopes: 0, lfo_targets: 2, mappings: 0 } as const;
  expect(told({ stayed_targets: [stayed], dropped_mappings: [mapping], dropped_macro_targets: [target] })).toBe(
    "マクロの先 1 個が外れた、MIDI の割り当て 1 個が消えた (Undo で戻る)、もとのチェーンに 2 個を残した: " +
      "Push: Filter Cutoff、1/cc/74 (Kick · ミュート)、Dirt の写し: LFO 2",
  );
});

test("a chain that hears other pads now is told, by its name or its place", () => {
  const heard = { track: 10, rack: 70, chain: 71 };
  expect(told({ chain_hearing: [{ ...heard, pads: 1 }] })).toBe(
    "名指ししたパッドだけが入るようになったチェーンがある: Dirt",
  );
  expect(told({ chain_hearing: [{ ...heard, pads: 0 }] })).toBe(
    "名指しのないパッドがすべて入るようになったチェーンがある: Dirt",
  );
});

test("a bar that a change cuts short is named with what is left of it, and nothing is lost", () => {
  const signature = { numerator: 4, denominator: 4 };
  expect(told({ short_bars: [{ bar: 5, beats: 2.5, signature }] })).toBe(
    "途中で終わる小節が 1 つできた: 小節 5 (4/4) は 2.5 拍まで",
  );
});
