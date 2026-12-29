// 画面が見せる先の値は、アプリが書く値とビットまで同じ: ずれの印が、丸めの差で付かない。
import { expect, test } from "vitest";
import { REACHES } from "./macroReaches";

test("the window reaches the same values as the app, for every parameter a macro can turn", () => {
  expect(REACHES.length).toBeGreaterThan(100);
  expect(REACHES.map((row) => row.window)).toEqual(REACHES.map((row) => row.app));
});

test("the table holds linear and logarithmic knobs, turned both ways", () => {
  const params = REACHES.map(({ target }) => target.param);
  expect(params).toEqual(expect.arrayContaining(["drive_db", "cutoff_hz"]));
  expect(REACHES.some(({ target }) => target.from < target.to)).toBe(true);
  expect(REACHES.some(({ target }) => target.from > target.to)).toBe(true);
});
