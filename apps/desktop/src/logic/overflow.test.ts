import { expect, test } from "vitest";
import { moreOf } from "./overflow";

const at = (scrollTop: number, scrollHeight = 300) => moreOf({ scrollTop, clientHeight: 100, scrollHeight });

test("a list says on which side it goes on", () => {
  expect([at(0), at(50), at(200)]).toEqual(["below", "both", "above"]);
  expect(at(0, 100)).toBe("none");
});

test("a fraction of a pixel at either end is not more of the list", () => {
  expect([at(0.5), at(199.5)]).toEqual(["below", "above"]);
});
