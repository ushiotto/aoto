import { expect, test } from "vitest";
import { project, track, transport } from "../test/fixtures";
import { REMOVED_CHANGES } from "../test/rules/positions";
import { lostChanges } from "./signatureLost";

test("a song without changes loses none", () => {
  expect(lostChanges(project(), { start: 0, end: 8 })).toBe(0);
});

test.each(REMOVED_CHANGES)("$start to $end loses $lost of the changes, as in the app", (own) => {
  const { signature, changes, start, end, lost } = own;
  const song = project({
    tracks: [track()],
    transport: transport({ time_signature: signature }),
    signatures: changes.map((one) => ({ at: one.start, signature: one.signature })),
  });
  expect(lostChanges(song, { start, end })).toBe(lost);
});
