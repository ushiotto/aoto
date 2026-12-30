// センドの量の、答え合わせ。答え (src/test/rules/) は、アプリのもの
// (crates/aoto-harness/tests/window_rules.rs)。落ちたら、アプリの決まりが正しい: src/logic/ の側を直す。
import { expect, it } from "vitest";
import { MIX_PARAMETERS } from "../parameters";
import { SEND_LEVELS } from "./rules/sendLevels";

const { min, max } = MIX_PARAMETERS.volume_db;

const isInRange = (level: number): boolean => level >= min && level <= max;

it.each(SEND_LEVELS)("a send of $level_db dB is in the range of the volume as the app takes it", (row) => {
  expect(isInRange(row.level_db)).toBe(row.refused === null);
});
