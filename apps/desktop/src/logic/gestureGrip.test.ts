// つまみを掴んで動かしているあいだのジェスチャー: ドラッグ 1 回が、ちょうど 1 つの合言葉になる。
import { expect, test } from "vitest";
import { PLAYBACK } from "../parameters";
import type { ParamId } from "../types";
import type { SentCommand } from "./action";
import { endGesture, GESTURE_WINDOW_MS, grippedGesture, nextGesture, stepOf } from "./gesture";

const at = (revision: number) => ({ document: "00000000000000a1.0", revision });
const set = (param: ParamId, value: number): SentCommand => ({
  type: "device_set_param",
  track: { id: 10 },
  device: { id: 1006 },
  param,
  value,
});
const drive = [set("sat_drive_db", 3)];
const bell = [set("eq_bell1_hz", 500), set("eq_bell1_db", 3)];

test("a held dial keeps one key however long it rests", () => {
  const first = grippedGesture(null, drive, at(4), 0, "g1");
  expect(first?.key).toBe("0a1:param:1006:sat_drive_db:4");
  const later = grippedGesture(first, drive, at(9), 100 * GESTURE_WINDOW_MS, "g1");
  expect(later?.key).toBe(first?.key);
});

test("two quick drags of one dial, or a drag and a key press, are two gestures", () => {
  const first = grippedGesture(null, drive, at(4), 0, "g1");
  expect(grippedGesture(first, drive, at(5), 10, "g2")?.key).not.toBe(first?.key);
  // 答えがまだ届かず、revision が同じでも、同じ合言葉にならない。
  expect(grippedGesture(first, drive, at(4), 10, "g2")?.key).not.toBe(first?.key);
  expect(nextGesture(first, set("sat_drive_db", 4), at(4), 10)?.key).not.toBe(first?.key);
});

test("playing and stopping do not split a drag, but saving, undo and another edit do", () => {
  const first = grippedGesture(null, drive, at(4), 0, "g1");
  const playing = nextGesture(first, { type: "transport_toggle" }, at(5), 10);
  expect(grippedGesture(playing, drive, at(5), 20, "g1")?.key).toBe(first?.key);
  const others = [endGesture(first), nextGesture(first, { type: "undo" }, at(5), 10)];
  for (const ended of others) expect(grippedGesture(ended, drive, at(5), 20, "g1")?.key).not.toBe(first?.key);
  // ボタンの連打は、これまでどおり、再生の操作で区切れる。
  const pressed = nextGesture(null, set("sat_drive_db", 4), at(4), 0);
  expect(nextGesture(pressed, { type: "transport_toggle" }, at(4), 10)?.open).toBe(false);
});

// #103 が足した track_stop_now が、別に持っていた再生の一覧から漏れていた。いまは、再生のコマンドの表も Rust から作る。
test("no playback command splits a drag, stopping a track at once included", () => {
  const first = grippedGesture(null, drive, at(4), 0, "g1");
  const track = { id: 1 };
  const playback: SentCommand[] = [
    { type: "transport_start" },
    { type: "transport_stop" },
    { type: "transport_toggle" },
    { type: "transport_seek", position: { bar: 1, beat: 1, tick: 0 } },
    { type: "track_stop", track },
    { type: "track_stop_now", track },
    { type: "arrange_return", track, now: true },
    { type: "envelope_arm", armed: true },
    { type: "envelope_resume", scope: { type: "all" } },
    { type: "scene_launch", scene: { id: 1 } },
    { type: "clip_launch", track, scene: { clip: 1 } },
    { type: "follow_set_seed", seed: 1 },
  ];
  const names = playback.map(({ type }) => type);
  expect(new Set(names)).toEqual(new Set(PLAYBACK));
  expect(new Set(names.map((name) => stepOf(name)))).toEqual(new Set(["playback"]));
  for (const command of playback)
    expect(grippedGesture(nextGesture(first, command, at(5), 10), drive, at(5), 20, "g1")?.key).toBe(first?.key);
});

test("a handle that moves two values has its own key, short enough for the app", () => {
  const both = grippedGesture(null, bell, at(4), 0, "g1");
  const one = grippedGesture(null, bell.slice(0, 1), at(4), 0, "g1");
  expect(both?.key).not.toBe(one?.key);
  // いちばん長い名前と、いちばん大きい番号でも、アプリの上限 (64 バイト) に収まる。
  const huge = { id: Number.MAX_SAFE_INTEGER };
  const long = grippedGesture(
    null,
    [
      { type: "device_set_param", track: huge, device: huge, param: "eq_high_shelf_hz", value: 1 },
      { type: "device_set_param", track: huge, device: huge, param: "eq_high_shelf_db", value: 1 },
    ],
    at(Number.MAX_SAFE_INTEGER),
    0,
    "g1",
  );
  expect(long?.key).toMatch(/^[\w:+]{1,64}$/u);
});

test("only edits of a value can be held", () => {
  expect(grippedGesture(null, [{ type: "undo" }], at(4), 0, "g1")).toBeNull();
  expect(grippedGesture(null, [], at(4), 0, "g1")).toBeNull();
});

const turned = (document: string) => grippedGesture(null, drive, { document, revision: 0 }, 0, "g1")?.key;

test("a key of the window meets neither one made by hand nor one of another launch", () => {
  // 手で付けるなら、対象と revision をそのまま書く (`param:1006:sat_drive_db:0`)。
  expect(turned("9f3c2a1b00e4d571.0")).toBe("571:param:1006:sat_drive_db:0");
  expect(turned("9f3c2a1b00e4d572.0")).toBe("572:param:1006:sat_drive_db:0");
});
