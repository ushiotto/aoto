import { expect, test } from "vitest";
import { audioStatus, clip, project, track } from "../test/fixtures";
import { isCrowded } from "./crowded";

const RIFF = { track: 10, scene: 1 };
const song = project({ tracks: [track({ clips: [clip({ id: 50, name: "Riff" }), null] })] });
const silent = audioStatus({ long_sounds: { drive: "gave_up", troubles: [] } });

test("the strips are crowded by the panel below, and by settings that say why a long sound was silent", () => {
  expect(isCrowded(song, null, null)).toBe(false);
  expect(isCrowded(song, null, audioStatus({}))).toBe(false);
  expect(isCrowded(song, RIFF, null)).toBe(true);
  expect(isCrowded(song, null, silent)).toBe(true);
});
