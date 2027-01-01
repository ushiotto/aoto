import { expect, test } from "vitest";
import type { Press } from "./chord";
import { pressRequest, refusalOf, resetRequest, typedKey } from "./keyChange";

const press = (key: string, held: Partial<Press> = {}): Press => ({
  key,
  metaKey: false,
  ctrlKey: false,
  altKey: false,
  shiftKey: false,
  isComposing: false,
  repeat: false,
  ...held,
});

test("a press is written as the app reads it, also when the app will refuse it", () => {
  expect(typedKey(press("S", { metaKey: true, shiftKey: true }))).toBe("cmd+shift+s");
  expect(typedKey(press("*", { shiftKey: true }))).toBe("*");
  expect(typedKey(press("ArrowUp", { altKey: true }))).toBe("alt+up");
  expect(typedKey(press("s", { ctrlKey: true }))).toBe("ctrl+s");
  expect(typedKey(press("å", { altKey: true }))).toBe("alt+å");
});

test("a modifier, a dead key, a composed key and the keys that leave the field choose nothing", () => {
  for (const key of ["Shift", "Meta", "Alt", "Control", "CapsLock", "Dead", "Escape", "Tab"])
    expect(typedKey(press(key))).toBeNull();
  expect(typedKey(press("k", { isComposing: true }))).toBeNull();
  expect(typedKey(press("Process", { keyCode: 229 }))).toBeNull();
});

test("a key that is added twice stays one key", () => {
  const row = { operation: "save", label: "保存", keys: ["cmd+s", "f5"], default: ["cmd+s"], areas: ["global"] };
  expect(pressRequest(row, "cmd+s", true)).toMatchObject({ keys: ["f5", "cmd+s"] });
  expect(pressRequest(row, "f6", false)).toMatchObject({ keys: ["f6"] });
});

test("the way out repeats the same request with the key taken, also for a reset", () => {
  const request = resetRequest("save");
  const holders = [
    { operation: "a", label: "甲", area: "global" },
    { operation: "b", label: "乙", area: "grid" },
  ];
  const refusal = {
    kind: "rejected" as const,
    message: "",
    app: { name: "key_taken" as const, of: { key: "cmd+s", holders } },
  };
  const { way } = refusalOf(request, { sent: true, request, outcome: { ok: false, refusal }, dropped: 0 });
  expect(way).toEqual({ label: "「甲」と「乙」から外して、ここに付ける", request: { ...request, take: true } });
});
