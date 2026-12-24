import { expect, test } from "vitest";
import { commandVariants } from "../test/sources";
import type { Command } from "../types";
import { GESTURE_WINDOW_MS, gestureTarget, nextGesture, STEPPED } from "./gesture";

const tempo = (bpm: number): Command => ({ type: "tempo_set", bpm });
const gain = (track: number, db: number): Command => ({ type: "track_set_gain", track, db });

test("stepped values have a target, everything else has none", () => {
  expect(gestureTarget(tempo(120))).toBe("tempo");
  expect(gestureTarget(gain(2, -3))).toBe("track_set_gain:2");
  expect(gestureTarget({ type: "track_set_drive", track: 2, db: 6 })).toBe("track_set_drive:2");
  expect(gestureTarget({ type: "track_set_crush_bits", track: 1, bits: 8 })).toBe("track_set_crush_bits:1");
  expect(gestureTarget({ type: "track_set_crush_rate", track: 1, hz: 8000 })).toBe("track_set_crush_rate:1");
  expect(gestureTarget({ type: "track_set_cutoff", track: 1, hz: 800 })).toBe("track_set_cutoff:1");
  expect(gestureTarget({ type: "track_set_resonance", track: 1, amount: 0.5 })).toBe("track_set_resonance:1");
  expect(gestureTarget({ type: "track_add", name: "Bass" })).toBeNull();
  expect(gestureTarget({ type: "track_set_filter", track: 1, filter: "lowpass" })).toBeNull();
  expect(gestureTarget({ type: "undo" })).toBeNull();
  expect(gestureTarget({ type: "clip_launch", track: 1, scene: 1 })).toBeNull();
});

test("only edits of a value are gestures: the app refuses a key on anything else", () => {
  // アプリは、編集でないコマンド (Undo / Redo、再生) に合言葉が付いていると断る。値の書き換えの名前は `_set_` を含む。
  const stepped = Object.entries(STEPPED)
    .filter(([, merges]) => merges)
    .map(([variant]) => variant);
  expect(stepped.length).toBeGreaterThan(0);
  for (const variant of stepped) expect(variant).toMatch(/_set(_|$)/u);
  expect(new Set(Object.keys(STEPPED))).toEqual(new Set(commandVariants()));
});

test("steps on the same control in quick succession share one key", () => {
  const first = nextGesture(null, tempo(121), 12, 1000);
  expect(first).toEqual({ key: "tempo:12", target: "tempo", at: 1000 });
  const second = nextGesture(first, tempo(122), 13, 1000 + GESTURE_WINDOW_MS);
  expect(second).toEqual({ key: "tempo:12", target: "tempo", at: 1000 + GESTURE_WINDOW_MS });
  // 間が空いたら、新しいジェスチャー。revision が進んでいるので、合言葉も変わる。
  const later = nextGesture(second, tempo(123), 14, 1000 + 2 * GESTURE_WINDOW_MS + 1);
  expect(later?.key).toBe("tempo:14");
});

test("another control, or any other command, ends the gesture", () => {
  const first = nextGesture(null, gain(1, 3), 5, 0);
  expect(nextGesture(first, gain(2, 3), 6, 10)?.key).toBe("track_set_gain:2:6");
  expect(nextGesture(first, tempo(100), 6, 10)?.key).toBe("tempo:6");
  expect(nextGesture(first, { type: "undo" }, 6, 10)).toBeNull();
  // Undo のあとは、同じつまみでも新しいジェスチャー。
  expect(nextGesture(null, gain(1, 6), 7, 20)?.key).toBe("track_set_gain:1:7");
});

test("a key fits what the app accepts", () => {
  const key = nextGesture(null, { type: "track_set_crush_rate", track: 64, hz: 1 }, 9_007_199_254_740_991, 0)?.key;
  expect(key?.length).toBeLessThanOrEqual(64);
});

test("a gesture that starts over after a save gets another key, although saving does not advance the revision", () => {
  // テンポ ＋ (revision 12 → 13)、保存 (13 のまま)、すぐにテンポ ＋。
  const before = nextGesture(null, tempo(121), 12, 1000);
  const continued = nextGesture(before, tempo(122), 13, 1100);
  expect(continued?.key).toBe(before?.key);
  // 保存が成功したら、呼ぶ側は続きを切る (previous を null にする)。合言葉は、保存の前のものと別になる。
  const afterSave = nextGesture(null, tempo(122), 13, 1100);
  expect(afterSave?.key).toBe("tempo:13");
  expect(afterSave?.key).not.toBe(before?.key);
});
