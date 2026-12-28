// クリップの欄の操作が触るのは、押したときに描かれていたノートだけ (src/logic/editor.ts の `run`、src/logic/premiseParts.ts)。
import { expect, test } from "vitest";
import { dice } from "../test/dice";
import { keptWorld } from "../test/keptWorld";

const RUNS = 400;

test("whatever is sent refers only to notes that were drawn at the press, and nothing is lost without a word", async () => {
  const total = { sent: 0, kept: 0, stale: 0, unsent: 0, cleared: 0 };
  const broken: string[] = [];
  for (let seed = 1; seed <= RUNS; seed += 1) {
    const roll = dice(seed);
    const pick = (sides: number) => Math.floor(roll() * sides);
    const world = keptWorld();
    world.select(0);
    // oxlint-disable-next-line no-await-in-loop -- 出来事は順に起こす
    for (let step = 0; step < 60; step += 1) await world.happen(pick, seed % 2 === 0);
    broken.push(...world.problems.map((problem) => `seed ${seed}: ${problem}`));
    for (const name of ["sent", "kept", "stale", "unsent", "cleared"] as const) total[name] += world.counts[name];
  }
  expect(broken.slice(0, 5)).toEqual([]);
  // 確かめたい場面が、実際に起きている。
  for (const name of ["sent", "kept", "stale", "unsent", "cleared"] as const)
    expect(total[name], name).toBeGreaterThan(RUNS / 4);
}, 60_000);
