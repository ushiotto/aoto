import { expect, test } from "vitest";
import { MIDI_FILES } from "./keylessMidi";

test("only reading, placing and writing send something", () => {
  const sends = MIDI_FILES.filter(({ produces }) => produces.kind !== "ui").map(({ id }) => id);
  expect(sends).toEqual(["midi_file_open", "midi_place", "midi_export_clip", "midi_export_song"]);
});
