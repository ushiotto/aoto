import { expect, test } from "vitest";
import { LIMIT_S, tooSlow } from "./slowFiles";

test("a test file over the limit is named with its seconds, the slowest first", () => {
  const limit = LIMIT_S * 1000;
  expect(tooSlow([{ name: "a.test.ts", ms: limit }])).toBeNull();
  const said = tooSlow([
    { name: "a.test.ts", ms: limit + 1000 },
    { name: "b.test.ts", ms: 10 },
    { name: "c.test.ts", ms: limit + 9000 },
  ]);
  expect(said?.split("\n").slice(1, -1)).toEqual([
    `  - ${LIMIT_S + 9} 秒: c.test.ts`,
    `  - ${LIMIT_S + 1} 秒: a.test.ts`,
  ]);
});
