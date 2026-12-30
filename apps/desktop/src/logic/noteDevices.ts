// ノートを加工するデバイス (スケールとコード) の、読める書き方。DOM に依存しない。
import { SCALES } from "../parameters";
import type { Placed } from "./chain";
import { exact } from "./paramValue";

const PITCHES = ["C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B"] as const;

/** 鍵盤の 1 オクターブのうちの、鍵 1 つ。 */
export interface ScaleKey {
  name: string;
  /** 主音か、スケールの中の音か、外の音か。 */
  place: "root" | "in" | "out";
}

/** C からの 12 個の鍵と、読み上げにも使う 1 行 (`F# minor: F# G# A B C# D E`)。 */
export function scaleReading(device: Placed<"scale">): { keys: readonly ScaleKey[]; text: string } {
  const root = PITCHES.findIndex((name) => name.toLowerCase() === device.scale_root);
  const own: readonly string[] = SCALES[device.scale_type].map((degree) => PITCHES[(root + degree) % 12] ?? "?");
  const placeOf = (name: string, at: number): ScaleKey["place"] => {
    if (at === root) return "root";
    return own.includes(name) ? "in" : "out";
  };
  const keys = PITCHES.map((name, at) => ({ name, place: placeOf(name, at) }));
  const shift = device.scale_transpose;
  const moved = shift === 0 ? "" : `、移調 ${signed(shift)}`;
  return { keys, text: `${PITCHES[root] ?? "?"} ${device.scale_type.replaceAll("_", " ")}: ${own.join(" ")}${moved}` };
}

/** よく使う和音の、いちばん低い音からの半音。 */
const CHORDS: Readonly<Record<string, string>> = {
  "0": "",
  "0 7": "5",
  "0 4 7": "major",
  "0 3 7": "minor",
  "0 3 6": "dim",
  "0 4 8": "aug",
  "0 2 7": "sus2",
  "0 5 7": "sus4",
  "0 4 7 9": "6",
  "0 3 7 9": "m6",
  "0 4 7 10": "7",
  "0 4 7 11": "maj7",
  "0 3 7 10": "m7",
  "0 3 6 9": "dim7",
  "0 3 6 10": "m7b5",
};

const signed = (semitones: number): string => (semitones > 0 ? `+${semitones}` : String(semitones));

/**
 * 足す音を低い順に (`弾いた音 +4 +7 (60%)  major`)。強さ 0 の音は鳴らないので、数えない (エンジンと同じ条件。エンジンの側を確かめるのは crates/aoto-engine/tests/notes.rs)。強さは、弾いた音と違うものだけに付ける。元の音がいちばん低い、よく使う和音なら、
 * 名前も付ける。
 */
export function chordReading(device: Placed<"chord">): string {
  const added = [
    [device.chord1, device.chord1_vel],
    [device.chord2, device.chord2_vel],
    [device.chord3, device.chord3_vel],
    [device.chord4, device.chord4_vel],
    [device.chord5, device.chord5_vel],
    [device.chord6, device.chord6_vel],
  ] as const;
  const used = added.filter(([semitones, velocity]) => semitones !== 0 && velocity > 0).toSorted(([a], [b]) => a - b);
  if (used.length === 0) return "足す音なし";
  const notes = used.map(([semitones, velocity]) =>
    velocity === 1 ? signed(semitones) : `${signed(semitones)} (${Math.round(exact(velocity) * 100)}%)`,
  );
  const steps = used.map(([semitones]) => semitones);
  const lowest = steps.every((semitones) => semitones > 0);
  const degrees = Array.from(new Set([0, ...steps.map((semitones) => semitones % 12)])).toSorted((a, b) => a - b);
  const name = lowest ? CHORDS[degrees.join(" ")] : undefined;
  return `弾いた音 ${notes.join(" ")}${name === undefined || name === "" ? "" : ` = ${name}`}`;
}
