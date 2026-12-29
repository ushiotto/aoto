import { expect, test } from "vitest";
import { inRoll, type Area } from "./localOp";

test("only the parts of the open clip count as the roll", () => {
  const all: Area[] = [
    "global",
    "grid",
    "scene",
    "song",
    "roll",
    "clip",
    "lane",
    "line",
    "warp",
    "slice",
    "chain",
    "dialog",
  ];
  expect(all.filter((area) => inRoll(area))).toEqual(["roll", "clip", "lane", "warp", "slice"]);
});
