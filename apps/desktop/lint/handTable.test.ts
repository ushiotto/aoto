// aoto/no-hand-table: Rust の型を引く数の表は、生成する。
import { RuleTester } from "oxlint/plugins-dev";
import { describe, it } from "vitest";
import { noHandTable } from "./handTable";

RuleTester.describe = (name, run) => {
  describe(name, run);
};
RuleTester.it = (name, run) => {
  it(name, run);
};

const errors = [{ messageId: "table", data: { name: "Grid" } }];

new RuleTester({ languageOptions: { sourceType: "module", parserOptions: { lang: "ts" } } }).run(
  "no-hand-table",
  noHandTable(new Set(["Grid", "Command"])),
  {
    valid: [
      'const NAMES: Readonly<Record<Grid, string>> = { "1/1": "全", "1/2": "2" };',
      "const SIZES: Record<Side, number> = { left: 1, right: 2 };",
      'const MAKES: Record<Grid, () => number> = { "1/1": () => 4 };',
      "const counts: Record<Grid, number> = countsOf(notes);",
      "const one: Grid = 4;",
      "let later: Record<Grid, number>;",
    ],
    invalid: [
      { code: 'const STEPS: Readonly<Record<Grid, number>> = { "1/1": 4, "1/8t": 1 / 3 };', errors },
      { code: 'const LOW: Partial<Record<Grid, number>> = { "1/1": -70 };', errors },
      { code: 'const STEPS: { readonly [grid in Grid]: number } = { "1/1": 4 };', errors },
      { code: 'const STEPS = { "1/1": 4 } as const satisfies Record<Grid, number>;', errors },
      { code: 'const SCALES: Record<Grid, readonly number[]> = { "1/1": [0, 4, 7] };', errors },
      { code: 'const RANGES: Record<Grid, Range> = { "1/1": { min: 0, max: 4 } };', errors },
      { code: "const STEPS: Record<`clip_${Grid}`, number> = { clip_a: 4 };", errors },
      {
        code: 'const COSTS: Record<Command["type"], number> = { track_add: 4 };',
        errors: [{ messageId: "table", data: { name: "Command" } }],
      },
    ],
  },
);
