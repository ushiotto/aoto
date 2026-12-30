import { expect, expectTypeOf, test } from "vitest";
import type { CLI_ORDER } from "../parameters";
import { commandVariants } from "../test/sources";
import type { Command } from "../types";
import { flagWords, hasCliLine, wordsOf } from "./cliOrder";

test("every Command has a line, and nothing else has one", () => {
  expect(commandVariants().filter((variant) => !hasCliLine(variant))).toEqual([]);
  for (const other of ["show", "toString", ""]) expect(hasCliLine(other), other).toBe(false);
  expect(wordsOf("mapping_set_range")).toEqual(["mapping", "from", "to"]);
});

test("an option left out is not written, and a switch is written only when it is on", () => {
  const scene = { type: "arrange_scene", scene: { id: 1 }, start: { bar: 1, beat: 1, tick: 0 } } as const;
  expect(flagWords({ ...scene, length: null, rests: false })).toEqual([]);
  expect(flagWords({ ...scene, length: 4, rests: true })).toEqual(["--length=4", "--rests"]);
  const pad = { type: "pad_add", track: { id: 1 }, note: 36 } as const;
  expect(flagWords({ ...pad, low: 1, name: "-soft kick" })).toEqual(["--low=1", "--name='-soft kick'"]);
});

type Type = Command["type"];
type Fields<T extends Type> = Exclude<keyof Extract<Command, { type: T }>, "type">;
type Written<T extends Type> = (typeof CLI_ORDER)[T]["words" | "flags"][number];
/** 名前の付いたものだけを残す。 */
type Named<T> = { [K in keyof T as [T[K]] extends [never] ? never : K]: T[K] };

// 引数の名前が項目の名前と違うと、値が読めず、行から黙って消える。省ける項目では、見本の行を実行しても分からないので、型で、どの Command も見る。
test("every argument of the CLI is a field of its Command, and every field is an argument", () => {
  type Source = "name" | "content" | "channels" | "sample_rate" | "frames";
  // 1 つの項目を、いくつかの引数に分けて書くもの (src/logic/cli.ts の sourceWords と scopeWords)。
  expectTypeOf<Named<{ [T in Type]: Exclude<Written<T>, Fields<T>> }>>().toEqualTypeOf<{
    asset_add: Source;
    asset_replace: Source;
    envelope_resume: "track" | "target";
  }>();
  expectTypeOf<Named<{ [T in Type]: Exclude<Fields<T>, Written<T>> }>>().toEqualTypeOf<{
    asset_add: "source";
    asset_replace: "source";
    envelope_resume: "scope";
  }>();
});
