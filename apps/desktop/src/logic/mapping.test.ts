import { expect, test } from "vitest";
import { bus, project, track, view } from "../test/fixtures";
import { midiStatus } from "../test/midiFixtures";
import { chainOfRack, macroOf, rackOf } from "../test/rackFixtures";
import type { Mapping, MapSource, Project } from "../types";
import type { SentCommand } from "./action";
import { learningLabel, mappingRows, removeMapping, sourceLabel } from "./mapping";
import { invertRange, rangeOf, typedRange } from "./mappingRange";
import { checkedRequest } from "./premise";

const CUTOFF: Mapping = {
  id: 90,
  source: { input: "101", channel: 1, control: { cc: 74 } },
  target: { type: "device_param", track: 10, device: 1004, param: "cutoff_hz" },
  range: { from: 100, to: 8000 },
};
const PAN: Mapping = {
  id: 91,
  source: { input: null, channel: 1, control: { cc: 74 } },
  target: { type: "track_mix", track: 11, param: "pan" },
  range: { from: 1, to: -1 },
};
const PAD: Mapping = {
  id: 92,
  source: { input: "-7", channel: 10, control: { note: 74 } },
  target: { type: "clip_launch", track: 10, scene: 2 },
  range: null,
};
const SONG = project({ mappings: [CUTOFF, PAN, PAD] });

/** 割り当てごとの、同じつまみが動かすほかの先。 */
const shared = (...mappings: Mapping[]) => mappingRows(project({ mappings }), null).map((row) => row.shared);

test("each mapping is a row with its control, its target and its range", () => {
  const rows = mappingRows(SONG, midiStatus({ waiting: [90] }));
  expect(rows).toMatchObject([
    { id: 90, source: "ch1 CC74 · Keys", target: "01 Bass · 4 Filter · Cutoff", waiting: true },
    { id: 91, source: "ch1 CC74", target: "02 Drums · パン", waiting: false, range: { from: 1, to: -1, unit: "" } },
    { id: 92, source: "ch10 D4 · -7", target: "01 Bass · Drop", range: null },
  ]);
  expect(rows[0]?.range).toMatchObject({ from: 100, to: 8000, unit: "Hz" });
  expect(mappingRows(project(), null)).toEqual([]);
});

test("a control that may move several targets says which others", () => {
  expect(shared(CUTOFF, PAN, PAD)).toEqual([["02 Drums · パン"], ["01 Bass · 4 Filter · Cutoff"], []]);
  // 決まった入力どうしが違う、チャンネルが違う、つまみとパッドで番号が同じ: 別のもの。
  expect(shared(CUTOFF, { ...PAN, source: { ...PAN.source, input: "-7" } })).toEqual([[], []]);
  expect(shared(CUTOFF, { ...PAN, source: { ...PAN.source, channel: 2 } })).toEqual([[], []]);
  expect(shared(PAN, { ...PAD, source: { ...PAN.source, control: { note: 74 } } })).toEqual([[], []]);
  expect(shared(PAD, { ...PAD, id: 93, source: { ...PAD.source, input: null } })).toEqual([
    ["01 Bass · Drop"],
    ["01 Bass · Drop"],
  ]);
});

test("a range of a choice explains its numbers", () => {
  const filter: Mapping = {
    ...CUTOFF,
    target: { type: "device_param", track: 10, device: 1004, param: "filter" },
    range: { from: 1, to: 4 },
  };
  expect(mappingRows(project({ mappings: [filter] }), null)[0]?.range?.hint).toContain("2 lowpass");
});

test("what is being learned is named, also once its target is gone", () => {
  const learning = CUTOFF.target;
  expect(learningLabel(SONG, null)).toBeNull();
  expect(learningLabel(SONG, midiStatus())).toBeNull();
  expect(learningLabel(SONG, midiStatus({ learning }))).toBe("01 Bass · 4 Filter · Cutoff");
  expect(learningLabel(project({ tracks: [] }), midiStatus({ learning }))).toBe("device_param/id:10/id:1004/cutoff_hz");
});

test("a typed range is sent only when it is a number and something changed", () => {
  const row = { id: 90, range: { from: 100, to: 8000, unit: "Hz", percent: false, hint: "" } };
  const at = { type: "mapping_set_range", mapping: { id: 90 } };
  expect(typedRange(row, { from: "8000", to: " 100 " })?.(SONG)).toEqual({ ...at, from: 8000, to: 100 });
  for (const texts of [{ from: "100" }, { from: "" }, { to: "high" }, { from: "100", to: "Infinity" }])
    expect(typedRange(row, texts), JSON.stringify(texts)).toBeNull();
  // 打っていない側は、送る直前の値。
  const now = { ...SONG, mappings: [{ ...CUTOFF, range: { from: 100, to: 500 } }] };
  expect(typedRange(row, { from: "0" })?.(now)).toEqual({ ...at, from: 0, to: 500 });
  expect(typedRange(row, { from: "0" })?.(project())).toBeNull();
});

test("inverting swaps the range of the moment, and does nothing to an operation", () => {
  const range = { from: 8000, to: 100 };
  expect(invertRange(90)(SONG)).toEqual({ type: "mapping_set_range", mapping: { id: 90 }, ...range });
  expect(invertRange(92)(SONG)).toBeNull();
  expect(invertRange(1)(project())).toBeNull();
  expect(removeMapping(90)).toEqual({ type: "mapping_remove", mapping: { id: 90 } });
  expect(sourceLabel({ input: null, channel: 16, control: { note: 60 } }, null)).toBe("ch16 C3");
});

test("a mapping is changed or removed only while it is there, and added only while its target is", () => {
  const source: MapSource = { input: null, channel: 1, control: { cc: 1 } };
  const target = { type: "send_level", track: { id: 10 }, to: { id: 20 } } as const;
  const sending = [track({ id: 10, sends: [{ to: 20, level_db: 0, pre: false }] }), bus("return", { id: 20 })];
  const seen = project({
    tracks: sending,
    mappings: [{ id: 90, source, target: { type: "send_level", track: 10, to: 20 }, range: { from: -60, to: 0 } }],
  });
  const sent = (now: Project, command: SentCommand) =>
    checkedRequest([command], view({ project: seen }), view({ project: now })) !== null;
  const mapping = { id: 90 };
  for (const command of [
    { type: "mapping_set_source", mapping, source },
    { type: "mapping_set_range", mapping, from: 0, to: -60 },
    { type: "mapping_remove", mapping },
  ] as const) {
    expect(sent(seen, command), `${command.type} as seen`).toBe(true);
    expect(sent(project({ tracks: sending }), command), command.type).toBe(false);
  }
  const add: SentCommand = { type: "mapping_add", source, target };
  expect(sent(seen, add)).toBe(true);
  expect(sent(project({ tracks: [track({ id: 10 }), bus("return", { id: 20 })] }), add)).toBe(false);
});

test("the range of a macro is read and typed in percent", () => {
  const macros = [macroOf(90, [], { name: "Push" })];
  const racks = [{ ...rackOf(70, chainOfRack(71, [1004])), macros }];
  const target = { type: "macro", track: 10, macro: 90 } as const;
  const mapping = { ...CUTOFF, id: 93, target, range: { from: 1, to: 0.1 + 0.2 } };
  const song = project({ tracks: [track({ racks })], mappings: [mapping] });
  const range = rangeOf(mapping);
  expect(mappingRows(song, null)[0]).toMatchObject({
    target: "01 Bass ラック 1 マクロ 1 Push",
    range: { from: 100, to: 30, unit: "%" },
  });
  const typed = typedRange({ id: 93, range }, { from: "12.5" });
  expect(typed?.(song)).toEqual({ type: "mapping_set_range", mapping: { id: 93 }, from: 0.125, to: 0.1 + 0.2 });
  // 範囲の外も、直さずに送る (アプリが理由を言って断る)。
  const outside = typedRange({ id: 93, range }, { to: "150" });
  expect(outside?.(song)).toMatchObject({ from: 1, to: 1.5 });
});
