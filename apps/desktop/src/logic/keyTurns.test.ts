import { expect, test } from "vitest";
import type { Context, Produces } from "./keyPress";
import { turns } from "./keyTurns";

const nothing: Produces = { kind: "actions", commands: ["undo"], build: () => [] };

test("each direction is a row of its own, with its own name, its own arrow and what is held with it", () => {
  const rows = turns("walk", { areas: ["grid"], held: { alt: true } }, [
    { way: "left", label: "左へ", produces: nothing },
    { way: "up", label: "上へ", produces: nothing },
  ]);
  const common = { areas: ["grid"], repeat: true, produces: nothing };
  expect(rows).toEqual([
    { ...common, id: "walk_left", label: "左へ", chords: [{ key: "ArrowLeft", alt: true }] },
    { ...common, id: "walk_up", label: "上へ", chords: [{ key: "ArrowUp", alt: true }] },
  ]);
});

test("a row cannot ask which key was pressed, because a person may change it", () => {
  // @ts-expect-error -- 押されたキーは、Context に無い。向きごとに行を分ける (turns)
  const asked: keyof Context = "key";
  const known: readonly (keyof Context)[] = ["state", "focus"];
  expect(known).not.toContain(asked);
});
