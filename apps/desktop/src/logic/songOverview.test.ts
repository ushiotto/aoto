import { expect, test } from "vitest";
import { dice } from "../test/dice";
import { placement } from "../test/songRoll";
import {
  centred,
  frameOf,
  halfOn,
  LEAST_FRAME,
  OUTLINE_HEIGHT,
  outlineOf,
  partAt,
  pulled,
  type Part,
  sightWords,
} from "./songOverview";
import { meterOf } from "./timed";
import { project } from "../test/fixtures";
import { widthOf, type Sight } from "./window";

const CASES = 5_000;
const WIDTH = 700;
const PARTS: readonly Part[] = ["frame", "start", "end"];
type Roll = () => number;

/** でたらめな曲の長さ・いちばん拡大した幅・見ている範囲。 */
function anySight(roll: Roll): { seen: Sight; whole: number; closest: number } {
  const whole = 32 + Math.floor(roll() * 20_000);
  const closest = 1 + roll() * 6;
  const width = closest + roll() * (whole - closest);
  const start = roll() * (whole - width);
  return { seen: { start, end: start + width }, whole, closest };
}
const isInside = ({ start, end }: Sight, whole: number, closest: number) =>
  start >= 0 && end <= whole + 1e-6 && end - start >= closest - 1e-6;

test("wherever the frame is pulled it stays in the song, and back at the press it is the same sight", () => {
  const roll = dice(317);
  for (let at = 0; at < CASES; at += 1)
    for (const part of PARTS) {
      const { seen, whole, closest } = anySight(roll);
      const press = seen.start + roll() * widthOf(seen);
      const grab = { part, base: seen, at: press, point: { x: 0, y: 0 } };
      const limits = { whole, closest };
      const perPx = whole / WIDTH;
      const move = { across: (roll() - 0.5) * 3 * WIDTH, down: (roll() - 0.5) * 900 };
      expect(isInside(pulled(grab, move, perPx, limits), whole, closest), `${String(at)} 番め`).toBe(true);
      expect(pulled(grab, { across: 0, down: 0 }, perPx, limits)).toBe(seen);
    }
});

test("an end that is pulled moves alone, and never past the other", () => {
  const base = { start: 100, end: 200 };
  const limits = { whole: 1_000, closest: 4 };
  const pull = (part: Part, across: number) =>
    pulled({ part, base, at: 150, point: { x: 0, y: 0 } }, { across, down: 300 }, 1, limits);
  expect(pull("start", -30)).toEqual({ start: 70, end: 200 });
  expect(pull("start", 500)).toEqual({ start: 196, end: 200 });
  expect(pull("end", 30)).toEqual({ start: 100, end: 230 });
  expect(pull("end", -500)).toEqual({ start: 100, end: 104 });
});

test("down zooms in and up zooms out around the beat that was pressed; a slanting hand does neither", () => {
  const base = { start: 100, end: 300 };
  const pull = (across: number, down: number) =>
    pulled({ part: "frame", base, at: 150, point: { x: 0, y: 0 } }, { across, down }, 1, { whole: 1_000, closest: 4 });
  expect(pull(0, 66)).toEqual({ start: 125, end: 225 });
  expect(pull(0, -66)).toEqual({ start: 50, end: 450 });
  expect(pull(40, 6)).toEqual({ start: 140, end: 340 });
  expect(pull(40, 66)).toEqual({ start: 165, end: 265 });
});

test("the frame is always wide enough to take, and inside the strip", () => {
  const roll = dice(12);
  for (let at = 0; at < CASES; at += 1) {
    const { seen, whole } = anySight(roll);
    const { left, width } = frameOf(seen, whole, WIDTH);
    expect(width).toBeGreaterThanOrEqual(LEAST_FRAME);
    expect(left).toBeGreaterThanOrEqual(0);
    expect(left + width).toBeLessThanOrEqual(WIDTH + 1e-6);
    expect(partAt(left + width / 2, { left, width })).toBe("frame");
  }
  expect(frameOf({ start: 0, end: 64 }, 64, WIDTH)).toEqual({ left: 0, width: WIDTH });
});

test("the ends are taken from both sides of a roomy frame, only from outside of a narrow one", () => {
  const roomy = [94, 95, 104, 105, 195, 196, 205, 206].map((x) => partAt(x, { left: 100, width: 100 }));
  expect(roomy).toEqual([null, "start", "start", "frame", "frame", "end", "end", null]);
  const narrow = [95, 99, 100, 112, 113, 117].map((x) => partAt(x, { left: 100, width: 12 }));
  expect(narrow).toEqual(["start", "start", "frame", "frame", "end", "end"]);
});

test("a press outside centres there, half a view on stays in the song", () => {
  expect(centred({ start: 0, end: 20 }, 50, 100)).toEqual({ start: 40, end: 60 });
  expect(centred({ start: 0, end: 20 }, 99, 100)).toEqual({ start: 80, end: 100 });
  expect(halfOn({ start: 40, end: 60 }, 1, 100)).toEqual({ start: 50, end: 70 });
  expect(halfOn({ start: 5, end: 25 }, -1, 100)).toEqual({ start: 0, end: 20 });
});

/** 線画の箱 (左、上、右)。 */
const boxes = (path: string) =>
  Array.from(path.matchAll(/M(\d+) ([\d.]+)h(\d+)/gu), ([, x, y, w]) => ({
    from: Number(x),
    top: Number(y),
    to: Number(x) + Number(w),
  }));

interface Box {
  from: number;
  top: number;
  to: number;
}
/** 続けて並ぶ、でたらめな長さとすき間の配置。 */
function anySong(roll: Roll) {
  let beat = 0;
  return Array.from({ length: 4_096 }, () => {
    const start = beat + Math.floor(roll() * 3);
    beat = start + 0.25 + roll() * 2;
    return placement(1, start, beat);
  });
}
const lastOf = (song: ReturnType<typeof anySong>) => Math.max(...song.map(({ end }) => end));
/** 始まりの点が、どの箱にも入っていない配置。 */
const lostIn = (song: ReturnType<typeof anySong>, row: Box[] | undefined, whole: number) =>
  song.filter(({ start }) => {
    const x = Math.min(WIDTH - 1, Math.floor((start * WIDTH) / whole));
    return row?.some(({ from, to }) => x >= from && x < to) !== true;
  });

test("no placement is lost, and the drawing is bounded by the width, however many there are", () => {
  const roll = dice(64);
  const songs = Array.from({ length: 64 }, () => anySong(roll));
  const whole = Math.max(...songs.map((song) => lastOf(song)));
  const drawn = boxes(outlineOf(songs, whole, WIDTH));
  expect(drawn.length).toBeLessThanOrEqual((64 * WIDTH) / 2);
  const tops = [...new Set(drawn.map(({ top }) => top))];
  expect(tops).toHaveLength(64);
  const rows = tops.map((top) => drawn.filter((box) => box.top === top));
  expect(songs.flatMap((song, at) => lostIn(song, rows[at], whole))).toEqual([]);
});

test("rows share the height, and nothing is drawn without room", () => {
  const path = outlineOf([[placement(1, 0, 8), placement(1, 8, 16)], [placement(1, 24, 32)]], 32, 320);
  expect(boxes(path)).toEqual([
    { from: 0, top: 0, to: 160 },
    { from: 240, top: OUTLINE_HEIGHT / 2, to: 320 },
  ]);
  expect(outlineOf([[placement(1, 0, 8)]], 32, 0)).toBe("");
});

test("the bars in sight are told from 1, without the bar that only touches the end", () => {
  const meter = meterOf(project());
  expect(sightWords({ start: 32, end: 96 }, 256, meter)).toBe("小節 9〜24 / 全 64 小節");
  expect(sightWords({ start: 0, end: 4 }, 32, meter)).toBe("小節 1 / 全 8 小節");
});
