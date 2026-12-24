import { expect, test } from "vitest";
import { commandVariants } from "../test/sources";
import type { Command, ParamId, ParamValue } from "../types";
import { GESTURE_WINDOW_MS, gestureTarget, nextGesture, STEPPED } from "./gesture";

const tempo = (bpm: number): Command => ({ type: "tempo_set", bpm });
const param = (track: number, device: number, name: ParamId, value: ParamValue): Command => ({
  type: "device_set_param",
  track,
  device,
  param: name,
  value,
});
const gain = (track: number, db: number): Command => param(track, 5, "gain_db", db);

test("stepped values have a target, everything else has none", () => {
  expect(gestureTarget(tempo(120))).toBe("tempo");
  // 数のパラメータは、トラック・デバイス・パラメータごとに別の対象。
  expect(gestureTarget(gain(2, -3))).toBe("param:2:5:gain_db");
  expect(gestureTarget(param(2, 2, "drive_db", 6))).toBe("param:2:2:drive_db");
  expect(gestureTarget(param(1, 3, "crush_bits", 8))).toBe("param:1:3:crush_bits");
  expect(gestureTarget(param(1, 3, "crush_rate_hz", 8000))).toBe("param:1:3:crush_rate_hz");
  expect(gestureTarget(param(1, 4, "cutoff_hz", 800))).toBe("param:1:4:cutoff_hz");
  expect(gestureTarget(param(1, 4, "resonance", 0.5))).toBe("param:1:4:resonance");
  // 同じパラメータでも、別のデバイスなら別の対象 (アプリも、デバイスが違えばまとめない)。
  expect(gestureTarget(param(1, 6, "cutoff_hz", 800))).toBe("param:1:6:cutoff_hz");
  expect(gestureTarget({ type: "track_add", name: "Bass" })).toBeNull();
  // 種類を選ぶパラメータは、1 回が 1 段。
  expect(gestureTarget(param(1, 4, "filter", "lowpass"))).toBeNull();
  expect(gestureTarget(param(1, 1, "instrument", "kick"))).toBeNull();
  expect(gestureTarget({ type: "device_set_bypass", track: 1, device: 4, bypassed: true })).toBeNull();
  // 番号ではなく ID で指した依頼 (CLI から来る) には、画面は合言葉を付けない。
  expect(
    gestureTarget({ type: "device_set_param", track: { id: 7 }, device: 5, param: "gain_db", value: 1 }),
  ).toBeNull();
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
  expect(nextGesture(first, gain(2, 3), 6, 10)?.key).toBe("param:2:5:gain_db:6");
  expect(nextGesture(first, param(1, 2, "drive_db", 3), 6, 10)?.key).toBe("param:1:2:drive_db:6");
  expect(nextGesture(first, tempo(100), 6, 10)?.key).toBe("tempo:6");
  expect(nextGesture(first, { type: "undo" }, 6, 10)).toBeNull();
  // Undo のあとは、同じつまみでも新しいジェスチャー。
  expect(nextGesture(null, gain(1, 6), 7, 20)?.key).toBe("param:1:5:gain_db:7");
});

test("a key fits what the app accepts", () => {
  const key = nextGesture(null, param(64, 16, "crush_rate_hz", 1), 9_007_199_254_740_991, 0)?.key;
  expect(key).toBe("param:64:16:crush_rate_hz:9007199254740991");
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
