import { expect, test } from "vitest";
import { FILTER_NAMES, filterQuery, isFiltered, isOn, UNFILTERED } from "./soundFilter";

test("without a choice the request has no conditions, and each choice adds its own", () => {
  expect(filterQuery(UNFILTERED)).toEqual({});
  const filter = { length: "five", rate: "r48", channels: "stereo" };
  expect(filterQuery(filter)).toEqual({ min_seconds: 1, max_seconds: 5, sample_rate: 48_000, channels: 2 });
  expect(filterQuery({ ...filter, rate: "no such choice" })).toEqual({ min_seconds: 1, max_seconds: 5, channels: 2 });
});

test("one choice is enough to be filtered, and only that one is marked", () => {
  const filter = { ...UNFILTERED, rate: "r44" };
  expect([isFiltered(UNFILTERED), isFiltered(filter)]).toEqual([false, true]);
  expect(FILTER_NAMES.filter((name) => isOn(filter, name))).toEqual(["rate"]);
});
