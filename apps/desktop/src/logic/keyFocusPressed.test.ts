import { expect, test } from "vitest";
import { createKeyTargets } from "./keyFocus";

test("a key is told only to the parts the focus is in, and whether it is held", () => {
  const targets = createKeyTargets();
  const heard: string[] = [];
  const say = (id: string) => (key: string, held: boolean) => {
    heard.push(`${id} ${key} ${String(held)}`);
  };
  for (const id of ["field", "elsewhere"]) targets.declare(id, () => ({ pressed: say(id) }));
  targets.pressed("Escape", ["field", "gone"]);
  targets.pressed("a", ["field"], true);
  expect(heard).toEqual(["field Escape false", "field a true"]);
});
