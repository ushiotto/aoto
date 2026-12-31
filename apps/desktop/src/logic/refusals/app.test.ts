// アプリ自身の断りの、画面の文。見本は Rust が書き出したもので、どの理由も 1 つはある。
import { expect, test } from "vitest";
import { APP_REASONS } from "../../test/refusals";
import type { AppReason } from "../../types";
import { appText } from "./app";

test("every reason has a text in Japanese, put together without gaps", () => {
  expect(APP_REASONS.length).toBeGreaterThan(90);
  for (const why of APP_REASONS) {
    const text = appText(why);
    const what = JSON.stringify(why);
    expect(text, what).toMatch(/[\p{Script=Hiragana}\p{Script=Katakana}]/u);
    expect(text, what).not.toMatch(
      /undefined|null|NaN|\[object| {2}|[ぁ-んァ-ヶ][A-Za-z]|[A-Za-z%][ぁ-ん]|「」|。。|。$/u,
    );
    expect(text.trim(), what).toBe(text);
  }
});

test("no two reasons read the same", () => {
  const texts = APP_REASONS.map((why) => appText(why));
  expect(texts.filter((text, at) => texts.indexOf(text) !== at)).toEqual([]);
});

test.each<[AppReason, string]>([
  [
    { name: "preset_misfit", of: { name: "Warm", why: "not_a_rack" } },
    "「Warm」は、ラックではないので、ラックとは替えられません。先にラックを消してから入れてください",
  ],
  [{ name: "unread_sounds", of: { names: "a.wav, b.wav" } }, "読めない音があるので、何も作っていません: a.wav, b.wav"],
  [
    { name: "short_cut", of: { frames: 300, needed: 2048 } },
    "切る範囲は 300 フレームで、1 周期 (2048 フレーム) に足りません。範囲を広げるか、1 周期を短くしてください",
  ],
  [{ name: "stopped", of: { why: "scene_lost" } }, "対象のシーンが、途中で消されたので、何も足していません"],
])("%o", (why, text) => {
  expect(appText(why)).toBe(text);
});
