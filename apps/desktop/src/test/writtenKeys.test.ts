// 人が替えられるキーは、画面の文に直には書かない: 替えたあと、文がうそになる。文の中では `shortcutOf(id)` か、登録簿なら `{id}` で書く。
import { expect, test } from "vitest";
import { OPERATIONS } from "../logic/keymap";
import type { Operation } from "../logic/keyPress";
import { guiSources } from "./sources";

/** 替えられる操作のキーの、手で書いた形。「矢印で選ぶ」は、選択欄が自分で使うもの。Esc・Enter・⇧・⌥ だけのものは、替えられない行かポインターの話。 */
const BY_HAND =
  /[⌘⌥⇧] ?[A-Z0-9/,←→↑↓]|\([←→↑↓]|[←→↑↓] ?[←→↑↓/]|[←→↑↓] (で|と)|⌥ ?Enter|\bF2\b|Delete で|\(Delete\)|矢印で(動|も)|と矢印/u;

const isChord = (line: string) => /\b(key|cmd|shiftCmd|option)\(/u.test(line);
const handWritten = (line: string) => BY_HAND.test(line) && !isChord(line);
const isChangeable = (row: Operation) => row.chords.length > 0 && row.fixed === undefined;
const keysNamedBy = ({ produces }: Operation): string[] =>
  "how" in produces ? Array.from(produces.how.matchAll(/\{(\w+)\}/gu), (match) => match[1] ?? "") : [];

const withoutComments = (text: string) => text.replaceAll(/\/\*[\s\S]*?\*\/|(?<=^|\s)\/\/.*$/gmu, "");

test("no sentence on the screen names a key that a person can change", () => {
  const found = guiSources().flatMap(({ path, text }) =>
    withoutComments(text)
      .split("\n")
      .filter((line) => handWritten(line))
      .map((line) => `${path}: ${line.trim()}`),
  );
  expect(
    found,
    "キーを文に直に書いています。src/hooks/useKeys.ts の shortcutOf か、登録簿なら {id} で書いてください。",
  ).toEqual([]);
});

test("a key inside a sentence of the register belongs to an operation that a person can change", () => {
  const changeable = new Set(OPERATIONS.filter((row) => isChangeable(row)).map((row: Operation) => row.id));
  const named = OPERATIONS.flatMap((row) => keysNamedBy(row));
  expect(named.length).toBeGreaterThan(0);
  expect(named.filter((id) => !changeable.has(id))).toEqual([]);
});
