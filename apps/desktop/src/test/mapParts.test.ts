// 機能地図の調査を切り分けて組み立てるところ (visual/mapParts.ts) が、欠けた結果や古い結果から地図を作らないこと。
import { expect, test } from "vitest";
import type { Row } from "../../visual/featureMap";
import { assembleMap, MAX_GESTURES, SLICE, slicesOf, type Part, type Plan, type Slice } from "../../visual/mapParts";
import { cliOnly } from "../cliOnly";
import { commandVariants } from "./sources";

const REGIONS = [{ element: "main.session", component: "Session" }];
const row = (name: string, sends: string[] = []): Row => ({
  component: "Bar",
  role: "button",
  name,
  gesture: "クリック",
  sends,
});

/** 画面から送れる Command のすべて。 */
const SENDABLE = commandVariants().filter((variant) => !Object.hasOwn(cliOnly, variant));

const plan: Plan = {
  run: "now",
  slices: [...slicesOf({ id: "bar", size: 2 }, 5), ...slicesOf({ id: "roll", size: 2 }, 1)],
};
const partOf = (slice: Slice): Part => ({
  run: "now",
  slice,
  surveyed: slice.to - slice.from,
  rows: Array.from({ length: slice.to - slice.from }, (_, index) =>
    row(`${slice.survey}${slice.from + index + 1}`, slice.survey === "roll" ? SENDABLE : []),
  ),
});
const parts = plan.slices.map((slice) => partOf(slice));
const namesIn = (map: string) => Array.from(map.matchAll(/`((?:bar|roll)\d+)`/gu), (match) => match[1]);
/** `id` の組の結果だけを、`change` で変えたもの。 */
const altered = (id: string, change: Partial<Part>) =>
  parts.map((part) => (part.slice.id === id ? { ...part, ...change } : part));

test("slices cover every control once, and more controls make more slices, not larger ones", () => {
  for (const count of [1, SLICE - 1, SLICE, SLICE + 1, SLICE * 7 + 3]) {
    const slices = slicesOf({ id: "bar", size: SLICE }, count);
    const covered = slices.flatMap(({ from, to }) => Array.from({ length: to - from }, (_, index) => from + index));
    expect(covered).toEqual(Array.from({ length: count }, (_, index) => index));
    expect(slices).toHaveLength(Math.ceil(count / SLICE));
    expect(new Set(slices.map(({ id }) => id)).size).toBe(slices.length);
  }
  expect(() => slicesOf({ id: "bar", size: SLICE }, 0)).toThrow("bar に当たる部品が、画面に 1 つもありません");
});

test("the map lists the slices in the planned order, whatever order they are read in", () => {
  const expected = ["bar1", "bar2", "bar3", "bar4", "bar5", "roll1"];
  expect(namesIn(assembleMap(plan, REGIONS, parts))).toEqual(expected);
  expect(namesIn(assembleMap(plan, REGIONS, parts.toReversed()))).toEqual(expected);
});

test("the same gesture on the same control is one row that keeps everything it sent", () => {
  const rows = [row("bar5", ["play"]), row("bar5", ["stop", "play"])];
  expect(assembleMap(plan, REGIONS, altered("bar-5-5", { rows }))).toContain("| `bar5` | クリック | `play` `stop` |");
});

const slice = { id: "bar-3-4", survey: "bar", from: 2, to: 4, of: 5 };
const [sent = "", ...unsent] = SENDABLE;
test.each<[string, Part[], string]>([
  ["a lost slice", parts.filter((part) => part.slice.id !== slice.id), "bar-3-4: 結果がありません"],
  ["no slice at all", [], "bar-1-2: 結果がありません"],
  ["a slice that is there twice", [...parts, partOf(slice)], "bar-3-4: 結果が 2 つあります"],
  ["a slice of an earlier run", altered(slice.id, { run: "before" }), "bar-3-4: 別の実行の結果です"],
  ["a slice of another range", altered(slice.id, { slice: { ...slice, of: 6 } }), "bar-3-4: 計画と違う範囲"],
  ["a slice that stopped half way", altered(slice.id, { surveyed: 1 }), "bar-3-4: 計画と違う範囲"],
  ["a slice that nobody planned", [...parts, partOf({ ...slice, id: "bar-7-8" })], "bar-7-8: 計画に無い結果です"],
  [
    "a slice that grew too large",
    altered(slice.id, { rows: Array.from({ length: MAX_GESTURES + 1 }, (_, index) => row(`bar${index}`)) }),
    "size (visual/mapParts.ts の SLICE か、その調査の size) を小さくして",
  ],
  [
    "a command that no gesture sent",
    altered("roll-1-1", { rows: [row("roll1", unsent)] }),
    `送られなかったものがあります: ${sent}。`,
  ],
])("no map is made from %s", (_, found, message) => {
  expect(() => assembleMap(plan, REGIONS, found)).toThrow(message);
});

test("no map is made from an empty plan", () => {
  expect(() => assembleMap({ run: "now", slices: [] }, REGIONS, [])).toThrow("調べる組が 1 つもありません");
});
