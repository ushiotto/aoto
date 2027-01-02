import { expect, test } from "vitest";
import { view } from "../test/fixtures";
import { CUTOFF, lfo, lfoSong, lfoTrack } from "../test/lfoFixtures";
import type { Device, Instrument, Lfo } from "../types";
import { addTarget, loopNote } from "./lfo";
import { byNoteRefusal, noneByNote, setStart, startOf } from "./lfoStart";
import { targetGroups } from "./lfoTargets";

const INDEX = { type: "device_param", device: 1001, param: "fm_index" } as const;
const empty = lfo({ targets: [] });
const swaying = lfo({ start: "note", targets: [{ target: INDEX, depth: 0.1 }] });

/** 音源を `instrument` にしたトラック。 */
function played(instrument: Instrument, lfos: Lfo[]) {
  const devices = lfoTrack().devices.map((device): Device =>
    device.kind === "instrument" ? Object.assign({}, device, { instrument }) : device,
  );
  return { project: lfoSong(lfos, { devices }), track: lfoTrack(lfos, { devices }) };
}

test("an LFO that says nothing is one for the track", () => {
  expect([startOf(lfo()), startOf(swaying)]).toEqual(["track", "note"]);
  expect(setStart({ track: 10, lfo: 30 }, "note")).toEqual({
    type: "lfo_set_start",
    track: { id: 10 },
    lfo: { id: 30 },
    start: "note",
  });
});

test("an LFO by note is offered only what each note hears for itself", () => {
  const { project, track } = played("fm", [swaying]);
  const groups = targetGroups(project, track, swaying);
  const options = groups.flatMap((group) => group.options);
  expect(options.map(({ map, moved }) => [map.split("/").at(-1), moved])).toEqual([
    ["fm_ratio", false],
    ["fm_fine", false],
    ["fm_index", true],
  ]);
});

test("what stands in the way of going by note is said, and going back is always open", () => {
  const fm = played("fm", [empty]);
  expect(byNoteRefusal(fm.project, fm.track, empty)).toBeNull();
  expect(byNoteRefusal(fm.project, fm.track, lfo({ targets: [{ target: CUTOFF, depth: 0.1 }] }))).toBe(
    "Cutoff は、ノートごとには揺らせない (先から外すと、選べる)",
  );
  const kick = played("kick", [empty]);
  expect(noneByNote(kick.project, kick.track)).toBe("いまの音源には、ノートごとに揺らせる値がない");
  expect(byNoteRefusal(kick.project, kick.track, empty)).toBe(noneByNote(kick.project, kick.track));
  expect(byNoteRefusal(kick.project, kick.track, swaying)).toBeNull();
});

test("the loop of the song does not fold an LFO by note", () => {
  const { transport } = view().project;
  const short = { ...transport, loop: { ...transport.loop, enabled: true, start: 0, end: 1 } };
  expect(loopNote(lfo(), short)).not.toBeNull();
  expect(loopNote(lfo({ start: "note" }), short)).toBeNull();
  expect(addTarget({ track: 10, lfo: 30 }, INDEX)(lfoSong([swaying]))).toBeNull();
});
