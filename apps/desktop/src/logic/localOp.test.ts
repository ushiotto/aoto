import { expect, test } from "vitest";
import { LOCAL_OPS } from "./localOp";

test("every local operation is named once", () => {
  expect(new Set(LOCAL_OPS).size).toBe(LOCAL_OPS.length);
});
