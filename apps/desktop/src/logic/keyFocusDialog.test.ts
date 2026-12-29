// ダイアログの中の部品と、うしろの部品のキー。
import { expect, test, vi } from "vitest";
import { createKeyTargets } from "./keyFocus";

test("a field inside the dialog takes its own keys first, and one behind the dialog takes none", () => {
  const targets = createKeyTargets();
  const [inside, behind, closed] = [vi.fn<() => void>(), vi.fn<() => void>(), vi.fn<() => void>()];
  targets.declare("field", () => ({ cancel: inside, commit: inside }));
  targets.declare("dialog", () => ({ cancel: closed }), "dialog");
  targets.declare("behind", () => ({ cancel: behind, commit: behind }));
  expect(targets.offered(["behind"], true)).toEqual(["cancel"]);
  expect(targets.handlerFor("commit", ["behind"], true)).toBeNull();
  targets.handlerFor("commit", ["field", "dialog"], true)?.();
  targets.handlerFor("cancel", ["field", "dialog"], true)?.();
  targets.handlerFor("cancel", ["behind"], true)?.();
  expect([inside, behind, closed].map((called) => called.mock.calls.length)).toEqual([2, 0, 1]);
});
