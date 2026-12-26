import { expect, test } from "vitest";
import { chordDevice, scaleDevice } from "../test/deviceFixtures";
import { chordReading, scaleReading } from "./noteDevices";

const placed = (place: string, device: Parameters<typeof scaleReading>[0]) =>
  scaleReading(device)
    .keys.filter((key) => key.place === place)
    .map(({ name }) => name);

test("a scale is read as its root and its notes, from the root up", () => {
  const minor = scaleDevice({ scale_root: "f#", scale_type: "minor" });
  expect(scaleReading(minor).text).toBe("F# minor: F# G# A B C# D E");
  expect(placed("root", minor)).toEqual(["F#"]);
  expect(placed("in", minor)).toEqual(["C#", "D", "E", "G#", "A", "B"]);
  expect(placed("out", minor)).toEqual(["C", "D#", "F", "G", "A#"]);
});

test("the names of the scales are words, and a transposition is shown", () => {
  expect(scaleReading(scaleDevice({ scale_type: "major_pentatonic", scale_transpose: 5 })).text).toBe(
    "C major pentatonic: C D E G A、移調 +5",
  );
  expect(scaleReading(scaleDevice({ scale_transpose: -12 })).text).toContain("、移調 -12");
});

test("a chord is read from the lowest added note up, with the velocities that differ and a common name", () => {
  expect(chordReading(chordDevice())).toBe("足す音なし");
  expect(chordReading(chordDevice({ chord1: 7, chord2: 4, chord1_vel: Math.fround(0.6) }))).toBe(
    "弾いた音 +4 +7 (60%) = major",
  );
  expect(chordReading(chordDevice({ chord3: 3, chord5: 7, chord6: 22 }))).toBe("弾いた音 +3 +7 +22 = m7");
  // オクターブだけ・弾いた音より下の音・よく使う形でないものに、名前は付けない。
  expect(chordReading(chordDevice({ chord1: 12 }))).toBe("弾いた音 +12");
  // 強さ 0 の音は、鳴らない。
  expect(chordReading(chordDevice({ chord1: 4, chord2: 7, chord3: 10, chord3_vel: 0 }))).toBe("弾いた音 +4 +7 = major");
  expect(chordReading(chordDevice({ chord1: 4, chord1_vel: 0 }))).toBe("足す音なし");
  expect(chordReading(chordDevice({ chord1: -5, chord2: 4 }))).toBe("弾いた音 -5 +4");
  expect(chordReading(chordDevice({ chord1: 1 }))).toBe("弾いた音 +1");
});
