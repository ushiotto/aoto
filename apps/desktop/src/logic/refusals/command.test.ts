// コマンドが断られたときの、画面の文。見本は Rust が書き出したもので、どの理由も 1 つはある。
import { describe, expect, test } from "vitest";
import { project, track } from "../../test/fixtures";
import { NOTHING, REFUSALS, SOMETHING } from "../../test/refusals";
import type { CommandError } from "../../types";
import { explained, reasonText } from "./command";

const KANA = /[\p{Script=Hiragana}\p{Script=Katakana}]/u;
const say = (why: CommandError, there = SOMETHING) => reasonText(why, there);

const loop = (of: number): CommandError => ({ name: "routing", of: { name: "loop", of } });
const cutoff = (found: number | "NaN" | "inf"): CommandError => ({
  name: "invalid_param",
  of: { name: "out_of_range", of: { param: "cutoff_hz", allowed: "", found } },
});

describe("every reason the app can give", () => {
  test.each([
    ["with the things it names", SOMETHING],
    ["with nothing of what it names", NOTHING],
  ])("has a text in Japanese, %s on the screen", (_, there) => {
    expect(REFUSALS.length).toBeGreaterThan(150);
    for (const { why } of REFUSALS) {
      const text = say(why, there);
      const what = JSON.stringify(why);
      expect(text, what).toMatch(KANA);
      // 組み立て損ねた値と、二重の言い方と、空白の抜けと余り。
      expect(text, what).not.toMatch(
        /undefined|null|NaN|\[object|そのその|もうもう| {2}|[ぁ-んァ-ヶ][A-Za-z]|[A-Za-z%][ぁ-ん]|「」/u,
      );
      expect(text, what).not.toMatch(/もう.*もうありません/u);
      expect(text.trim(), what).toBe(text);
    }
  });

  test("is not the English sentence of the CLI", () => {
    const english = REFUSALS.filter(({ why, message }) => say(why).includes(message));
    expect(english).toEqual([]);
  });
});

describe("what a text calls things", () => {
  test("by the name on the screen, by number, and by neither when it is not there", () => {
    expect(say(loop(1))).toMatch(/^「Bass」の音が、/u);
    expect(say(loop(9))).toMatch(/^そのトラックの音が、/u);
    expect(say({ name: "no_such_track", of: 7 })).toBe("トラック 7 はありません");
    expect(say({ name: "no_such_track", of: { id: 7 } })).toBe("そのトラックは、もうありません");
    expect(say({ name: "no_such_track", of: { id: 1 } })).toBe("「Bass」は、もうありません");
    expect(say({ name: "no_such_pad", of: { track: 1, pad: 4 } })).toBe("「Bass」に、パッド 4 はありません");
    expect(say({ name: "no_such_mapping", of: { id: 3 } })).toBe("その MIDI の割り当ては、もうありません");
  });

  test("devices as the screen reads them out, and values by their labels", () => {
    const line: CommandError = {
      name: "envelope",
      of: { name: "no_envelope", of: { target: { type: "device_param", device: 104, param: "cutoff_hz" } } },
    };
    expect(say(line)).toBe("「Bass 4 Filter」の「Cutoff」のエンベロープはありません");
    expect(say(line, NOTHING)).toBe("そのデバイスの「Cutoff」のエンベロープはありません");
  });

  test("without letters that change how the rest of the line reads", () => {
    const there = project({ tracks: [track({ id: 1, name: "a\u202Eb" })] });
    expect(say({ name: "no_such_track", of: { id: 1 } }, there)).toBe("「a⟨U+202E⟩b」は、もうありません");
  });
});

describe("the values in a text", () => {
  test("are the range of the table and what was found, as the screen writes numbers", () => {
    expect(say(cutoff(30_000))).toBe("「Cutoff」は 20 から 20000 Hz です。30000 Hz にはできません");
    expect(say(cutoff(Math.fround(0.7)))).toContain("。0.7 Hz にはできません");
    expect(say(cutoff("NaN"))).toContain("。数ではない値にはできません");
    expect(say(cutoff("inf"))).toContain("。大きすぎる値にはできません");
  });
  test("are percent where the screen shows percent", () => {
    expect(say({ name: "lfo", of: { name: "depth", of: { found: 1.5 } } })).toBe(
      "LFO の量は -100 から 100 % です。150 % にはできません",
    );
  });
});

test("an LFO from the head of each note says what it cannot do", () => {
  const target = { type: "track_mix", param: "pan" } as const;
  expect(say({ name: "lfo", of: { name: "not_of_notes", of: { target } } })).toMatch(
    /は、ノートの頭から始まる LFO では動かせません。/u,
  );
  expect(say({ name: "lfo", of: { name: "no_notes" } })).toMatch(/^マスターにはノートがないので/u);
});

test("a step of a batch says which one, and why", () => {
  expect(say({ name: "in_batch", of: { position: 3, source: { name: "chain", of: { name: "full" } } } })).toMatch(
    /^まとめて実行した 3 番目: デバイスは、.*消してください。何も変えていません$/u,
  );
});

test("a refusal keeps its English, and has no text without a reason or before anything is shown", () => {
  const refusal = { kind: "rejected", message: "nothing to undo", why: { name: "nothing_to_undo" } } as const;
  expect(explained(refusal, SOMETHING)).toEqual({ ...refusal, said: "取り消すものがありません" });
  expect(explained(refusal)).toBe(refusal);
  const bare = { kind: "rejected", message: "m" } as const;
  expect(explained(bare, SOMETHING)).toBe(bare);
});
