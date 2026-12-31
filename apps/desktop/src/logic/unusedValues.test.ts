// 音源の値は、その音源を選んでいるあいだだけ、動かす先に並ぶ。替えて残った線と LFO は、動かないわけと一緒に出す。
import { expect, test } from "vitest";
import { track } from "../test/fixtures";
import { drawn } from "../test/laneFixtures";
import { lfo, lfoSong, lfoTrack } from "../test/lfoFixtures";
import { present } from "../test/present";
import type { Instrument } from "../types";
import { groupsOf, laneKey } from "./laneValues";
import { chipsOf, targetGroups } from "./lfoTargets";

const INDEX = { type: "device_param", device: 1001, param: "fm_index" } as const;
const WHY = "いまの音源は使わない値なので、動かない";
const swayed = lfo({ targets: [{ target: INDEX, depth: 0.2 }] });

/** 音源だけを `instrument` にした、新しいチェーン。 */
const chainWith = (instrument: Instrument) => ({ devices: track({ instrument }).devices });

/** 音源が `instrument` のトラックで選べる、音源の値の名前。 */
function offered(instrument: Instrument, lined: boolean) {
  const song = drawn([], chainWith(instrument));
  const groups = groupsOf(song, present(song.tracks[0]), (key) => lined && key === laneKey(INDEX));
  return groups.filter(({ label }) => label.startsWith("1 ")).map(({ options }) => options.map(({ label }) => label));
}
const swayable = (instrument: Instrument, own = lfo()) =>
  targetGroups(lfoSong([own], chainWith(instrument)), lfoTrack([own], chainWith(instrument)), own)
    .filter(({ label }) => label.startsWith("1 "))
    .flatMap(({ options }) => options.map(({ target }) => laneKey(target).split("/").at(-1)));

test("the values of a synth are offered to lines and LFOs while it is the source", () => {
  expect(offered("fm", false)).toEqual([["Ratio", "Mod fine", "Index"]]);
  expect(swayable("fm")).toEqual(["fm_ratio", "fm_fine", "fm_index"]);
  expect(offered("wavetable", false)).toEqual([["Position", "Warp"]]);
  expect(swayable("wavetable")).toEqual(["wt_position", "wt_warp"]);
  expect(offered("analog", false)).toEqual([["Pulse width", "Cutoff", "Resonance"]]);
  expect(swayable("analog")).toEqual(["an_width", "an_cutoff_hz", "an_resonance"]);
  expect(offered("saw", false)).toEqual([]);
  expect(swayable("sampler")).toEqual([]);
});

test("a line or an LFO left on a value the source does not use stays, with the reason", () => {
  expect(offered("saw", true)).toEqual([[`Index (${WHY})`]]);
  expect(offered("fm", true)).toEqual([["Ratio", "Mod fine", "Index"]]);
  expect(swayable("saw", swayed)).toEqual(["fm_index"]);
  const idle = (instrument: Instrument) =>
    chipsOf(lfoSong([swayed], chainWith(instrument)), lfoTrack([swayed], chainWith(instrument)), swayed).map(
      (chip) => chip.idle,
    );
  expect([idle("saw"), idle("fm")]).toEqual([[WHY], [null]]);
});
