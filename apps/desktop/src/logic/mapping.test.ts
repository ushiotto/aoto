import { expect, test } from "vitest";
import { bus, project, track, view } from "../test/fixtures";
import { midiStatus } from "../test/midiFixtures";
import { chainOfRack, macroOf, rackOf } from "../test/rackFixtures";
import type { Mapping, MapSource, Project } from "../types";
import type { SentCommand } from "./action";
import { learningLabel, learningNote, mappingRows, removeMapping, sourceLabel } from "./mapping";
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
    {
      id: 92,
      source: "ch10 D4 · -7",
      target: "01 Bass · Drop",
      range: null,
    },
  ]);
  expect(rows[0]?.range).toMatchObject({ from: 100, to: 8000, unit: "Hz" });
  expect(rows[2]?.note).toContain("空ならトラックを止めます");
  expect(rows[0]?.note).toBeNull();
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
  expect(learningNote(midiStatus({ learning }))).toBeNull();
  expect(learningNote(midiStatus({ learning: { type: "clip_launch", track: 10, scene: 2 } }))).toContain("スロット");
  expect(learningLabel(SONG, midiStatus({ learning }))).toBe("01 Bass · 4 Filter · Cutoff");
  expect(learningLabel(project({ tracks: [] }), midiStatus({ learning }))).toBe("device_param/id:10/id:1004/cutoff_hz");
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

test("a mapping is removed by its id, and a control without an input is named by its number", () => {
  expect(removeMapping(90)).toEqual({ type: "mapping_remove", mapping: { id: 90 } });
  expect(sourceLabel({ input: null, channel: 16, control: { note: 60 } }, null)).toBe("ch16 C3");
});

test("a macro is named by its rack, its number and its name", () => {
  const racks = [{ ...rackOf(70, chainOfRack(71, [1004])), macros: [macroOf(90, [], { name: "Push" })] }];
  const own: Mapping = { ...CUTOFF, target: { type: "macro", track: 10, macro: 90 }, range: { from: 0, to: 1 } };
  const rows = mappingRows(project({ tracks: [track({ racks })], mappings: [own] }), null);
  expect(rows[0]?.target).toBe("01 Bass ラック 1 マクロ 1 Push");
});
