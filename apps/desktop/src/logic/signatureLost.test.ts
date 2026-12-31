import { expect, test } from "vitest";
import { project, track, transport } from "../test/fixtures";
import { change, changingSong } from "../test/songSignature";
import { REMOVED_CHANGES } from "../test/rules/positions";
import { hasChangesFrom, lostChanges, sameSignatures } from "./signatureLost";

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

test("changes are looked for from a beat on, and compared as a whole", () => {
  const song = changingSong(change(8, 3));
  expect([hasChangesFrom(song, 8), hasChangesFrom(song, 8.5), hasChangesFrom(project(), 0)]).toEqual([
    true,
    false,
    false,
  ]);
  expect(
    [changingSong(change(8, 3)), changingSong(change(8, 5)), project()].map((own) => sameSignatures(song, own)),
  ).toEqual([true, false, false]);
});
