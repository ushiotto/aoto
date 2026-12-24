import { expect, test } from "vitest";
import { commandVariants } from "../test/sources";
import type { Command } from "../types";
import { GESTURE_WINDOW_MS, gestureTarget, nextGesture, STEPPED } from "./gesture";

const DOC = "00000000000000a1.0";
const tempo = (bpm: number): Command => ({ type: "tempo_set", bpm });
/** 画面が送る形: トラックは ID で指す。 */
const gain = (id: number, db: number): Command => ({ type: "track_set_gain", track: { id }, db });
const at = (revision: number, document = DOC) => ({ document, revision });

test("stepped values have a target, everything else has none", () => {
  expect(gestureTarget(tempo(120))).toBe("tempo");
  expect(gestureTarget(gain(7, -3))).toBe("track_set_gain:id:7");
  // CLI から番号で指された同じ操作は、番号のまま (別のトラックの ID と混ざらない)。
  expect(gestureTarget({ type: "track_set_gain", track: 7, db: -3 })).toBe("track_set_gain:7");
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
  const first = nextGesture(null, tempo(121), at(12), 1000);
  expect(first).toEqual({ key: "tempo:12", target: "tempo", document: DOC, at: 1000 });
  const second = nextGesture(first, tempo(122), at(13), 1000 + GESTURE_WINDOW_MS);
  expect(second).toEqual({ key: "tempo:12", target: "tempo", document: DOC, at: 1000 + GESTURE_WINDOW_MS });
  // 間が空いたら、新しいジェスチャー。revision が進んでいるので、合言葉も変わる。
  const later = nextGesture(second, tempo(123), at(14), 1000 + 2 * GESTURE_WINDOW_MS + 1);
  expect(later?.key).toBe("tempo:14");
});

test("another control, or any other command, ends the gesture", () => {
  const first = nextGesture(null, gain(1, 3), at(5), 0);
  expect(nextGesture(first, gain(2, 3), at(6), 10)?.key).toBe("track_set_gain:id:2:6");
  expect(nextGesture(first, tempo(100), at(6), 10)?.key).toBe("tempo:6");
  expect(nextGesture(first, { type: "undo" }, at(6), 10)).toBeNull();
  // Undo のあとは、同じつまみでも新しいジェスチャー。
  expect(nextGesture(null, gain(1, 6), at(7), 20)?.key).toBe("track_set_gain:id:1:7");
});

test("a key fits what the app accepts", () => {
  // いちばん長い名前のつまみ、いちばん大きい ID と revision でも、アプリが受け取る長さ (64 文字) に収まる。
  const widest: Command = { type: "track_set_crush_rate", track: { id: Number.MAX_SAFE_INTEGER }, hz: 1 };
  const key = nextGesture(null, widest, at(Number.MAX_SAFE_INTEGER), 0)?.key;
  expect(key?.length).toBeLessThanOrEqual(64);
});

test("a gesture that starts over after a save gets another key, although saving does not advance the revision", () => {
  // テンポ ＋ (revision 12 → 13)、保存 (13 のまま)、すぐにテンポ ＋。
  const before = nextGesture(null, tempo(121), at(12), 1000);
  const continued = nextGesture(before, tempo(122), at(13), 1100);
  expect(continued?.key).toBe(before?.key);
  // 保存が成功したら、呼ぶ側は続きを切る (previous を null にする)。合言葉は、保存の前のものと別になる。
  const afterSave = nextGesture(null, tempo(122), at(13), 1100);
  expect(afterSave?.key).toBe("tempo:13");
  expect(afterSave?.key).not.toBe(before?.key);
});

// レビュー (#82): 画面のジェスチャーは、画面自身のファイル操作でしか切れなかった。CLI が別の文書に替えると、
// 替わった先の revision がたまたま同じとき、前の文書で始めた合言葉のまま続いていた。
test("a gesture does not go on into another document, even at the same revision and within the window", () => {
  const before = nextGesture(null, tempo(121), at(12), 1000);
  const elsewhere = nextGesture(before, tempo(122), at(12, "00000000000000a1.1"), 1100);
  expect(elsewhere).toEqual({ key: "tempo:12", target: "tempo", document: "00000000000000a1.1", at: 1100 });
  // 合言葉の文字は同じでも、続きではない: 替わった先で始まった、別のジェスチャー。
  expect(elsewhere?.document).not.toBe(before?.document);
  // 続きにならないので、始めたときの revision が違えば、合言葉も違う。
  expect(nextGesture(before, tempo(122), at(40, "00000000000000a1.1"), 1100)?.key).toBe("tempo:40");
  // 同じ文書なら、revision が進んでいても続き (合言葉は、始めたときのまま)。
  expect(nextGesture(before, tempo(122), at(40), 1100)?.key).toBe("tempo:12");
});
