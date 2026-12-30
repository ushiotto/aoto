// 演奏のあいだのつまみ: 書けなかった値は、名前と、わけと、どうすればよいかを言う。
import { expect, test } from "vitest";
import { project, track } from "../test/fixtures";
import { recorded } from "../test/performingHarness";
import type { KnobLeftOut } from "../types";
import { knobsText, leftOutNotes } from "./performedKnobs";

const SONG = project({ tracks: [track({ id: 10, name: "Bass" }), track({ id: 11, name: "Lead" })] });
const PAN = { type: "track_mix", param: "pan" } as const;
const CUTOFF = { type: "device_param", device: 12, param: "cutoff_hz" } as const;
const told = (...left: Omit<KnobLeftOut, "message">[]) =>
  leftOutNotes(
    SONG,
    recorded({
      knobs_left_out: left.map(({ track: at, target, reason }) => ({ track: at, target, reason, message: "" })),
    }),
  );

test("values are named by reason, and a clip's own line says how to write into it", () => {
  const notes = told(
    { track: 10, target: PAN, reason: "clip_line" },
    { track: 11, target: PAN, reason: "too_many_lines" },
    { track: 11, target: CUTOFF, reason: "clip_line" },
  );
  expect(notes).toHaveLength(2);
  expect(notes[0]).toMatch(/^「Bass · パン」「Lead · Filter Cutoff」は、.*WRITE を入れて/u);
  expect(notes[1]).toMatch(/^「Lead · パン」は、トラックの線/u);
});

test("the names beyond the first four are counted, and a track that is gone leaves the value alone", () => {
  const gone = { track: 99, target: PAN, reason: "gone" } as const;
  expect(told(gone, gone, gone, gone, gone, gone)[0]).toMatch(/^「パン」「パン」「パン」「パン」、ほか 2 つは、/u);
});

test("nothing is said when all was written", () => {
  expect(told()).toEqual([]);
  expect([knobsText(0), knobsText(3)]).toEqual(["", " · つまみ 3 つ"]);
});
