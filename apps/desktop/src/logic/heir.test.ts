import { expect, test } from "vitest";
import { heirIn } from "./heir";

const PARTS = ["a", "b", "c", "add"];

test("the next one that is left inherits, then the one before, then nobody", () => {
  expect(heirIn(PARTS, ["a", "c", "add"], "b")).toBe("c");
  // うしろの隣も一緒に消えたら、その次。
  expect(heirIn(PARTS, ["a", "add"], "b")).toBe("add");
  expect(heirIn(["a", "b", "c"], ["a", "b"], "c")).toBe("b");
  expect(heirIn(["a"], [], "a")).toBeNull();
});
