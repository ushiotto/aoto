import { expect, test } from "vitest";
import { audioClip } from "../test/clipFixtures";
import { project, transport } from "../test/fixtures";
import { slotClipBeats, slotClipTime } from "./slotClipTime";
import { wholeOf } from "./waveWindow";

const waltz = project({ tempo: 97.5, transport: transport({ time_signature: { numerator: 3, denominator: 4 } }) });
const markers = [
  { frame: 0, beat: 0 },
  { frame: 6000, beat: 6 },
];

test("a clip in a slot is drawn with the tempo and the bars of the start of the song", () => {
  expect(slotClipTime(waltz, { length_beats: 8 })).toEqual({ length: 8, tempo: 97.5 });
  const own = audioClip({ id: 1 });
  const audio = { ...own.audio, warp: { enabled: true, mode: "beats" as const, markers } };
  const lines = slotClipBeats(waltz, { ...own, audio }, wholeOf(6000));
  expect(lines.map(({ bar }) => bar)).toEqual([true, false, false, true, false, false, true]);
});
