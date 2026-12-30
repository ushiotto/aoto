import { expect, it } from "vitest";
import { clip, project, track } from "../test/fixtures";
import { aimedTrack, aimOptions, firstBlank } from "./midiAim";

const [ONE, TWO] = project().scenes;
const BASS = track({ id: 10, name: "Bass", clips: [clip({ id: 50 }), null] });
const LEAD = track({ id: 11, name: "Lead", clips: [null, null] });
const VOICE = track({ id: 12, name: "Voice", role: "audio", clips: [null, null] });
const FULL = track({ id: 13, name: "Full", clips: [clip({ id: 60 }), clip({ id: 61 })] });
const SONG = project({ tracks: [FULL, VOICE, BASS, LEAD] });
const at = (id: number, scene = 1) => ({ track: id, scene });

const labels = (own: number, scene: number) => {
  const { tracks, scenes } = aimOptions(SONG, at(own, scene));
  return [tracks.map(({ label }) => label), scenes.map(({ value }) => Number(value))];
};

it("選んでいるスロットが空なら、そこから始める", () => {
  expect(firstBlank(SONG, at(11, 2))).toEqual(at(11, 2));
});

it("空でなければ、選んでいるトラックの、いちばん上の空のスロット", () => {
  // 先に並ぶ Lead にも空きがあるが、選んでいる Bass が先。
  expect(firstBlank(project({ tracks: [LEAD, BASS] }), at(10, 1))).toEqual(at(10, 2));
});

it("選んでいるトラックに置けなければ、並びではじめの、置けるトラック", () => {
  const starts = [null, at(13), at(12)].map((selected) => firstBlank(SONG, selected));
  expect(starts).toEqual([at(10, 2), at(10, 2), at(10, 2)]);
  expect(firstBlank(project({ tracks: [FULL, VOICE] }), at(12))).toBeNull();
});

it("並ぶのは空のスロットだけ。いまの行き先は、埋まっていても並ぶ", () => {
  expect(labels(10, 2)).toEqual([["Bass", "Lead"], [2]]);
  expect(labels(10, 1)).toEqual([
    ["Bass", "Lead"],
    [1, 2],
  ]);
  expect(labels(13, 1)).toEqual([["Full", "Bass", "Lead"], [1]]);
  expect([ONE, TWO].map((scene) => scene?.id)).toEqual([1, 2]);
});

it("トラックを替えても、空ならシーンはそのまま。埋まっていれば、いちばん上の空のスロット", () => {
  expect(aimedTrack(SONG, at(11, 1), 10)).toEqual(at(10, 2));
  expect(aimedTrack(SONG, at(10, 2), 11)).toEqual(at(11, 2));
  expect(aimedTrack(SONG, at(11, 1), 13)).toEqual(at(11, 1));
});
