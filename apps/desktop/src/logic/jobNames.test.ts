import { expect, test } from "vitest";
import { JOB_NAMES } from "./jobNames";

test("every kind of job has a name of its own", () => {
  const names = Object.values(JOB_NAMES);
  expect(new Set(names).size).toBe(names.length);
});
