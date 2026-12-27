import { expect, test } from "vitest";
import { LOCAL_OPS } from "./localOp";
import { local } from "./localOps";

const focus = { area: "lane", field: null, note: null, local: ["next", "cancel"] } as const;

test("a key goes to the first operation the part takes, or to nothing", () => {
  expect(local("commit", "cancel", "next")({ focus })).toEqual({ type: "local", op: "cancel" });
  expect(local("edit")({ focus })).toBeNull();
  expect(LOCAL_OPS).toContain("select_all");
});
