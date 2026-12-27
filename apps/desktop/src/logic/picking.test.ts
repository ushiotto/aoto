import { expect, test, vi } from "vitest";
import { createPicking, endedText } from "./picking";

const NAMES = new Set(["track_mix/id:10/pan"]);

test.each([
  ["midi", "lfo", "LFO の Map は終えた。"],
  ["lfo", "midi", "MIDI の割り当ては終えた。"],
] as const)("starting %s ends %s, and says so", (who, other, said) => {
  const store = createPicking();
  const stopped = vi.fn<() => void>();
  const over = store.begin(other, NAMES, stopped);
  expect(endedText(store.now(), other)).toBe("");
  const own = vi.fn<() => void>();
  store.begin(who, null, own);
  expect(stopped).toHaveBeenCalledOnce();
  expect(own).not.toHaveBeenCalled();
  expect(endedText(store.now(), who)).toBe(said);
  expect(endedText(store.now(), other)).toBe("");
  // 先に終わったほうの片づけは、いまのものに触らない。
  over();
  expect(store.now()?.who).toBe(who);
});

test("only the one that picks offers names, and listeners hear every change until they leave", () => {
  const store = createPicking();
  const heard = vi.fn<() => void>();
  const leave = store.subscribe(heard);
  const over = store.begin("lfo", new Set(), () => {});
  store.offer("midi", null);
  expect(store.now()?.names).toEqual(new Set());
  store.offer("lfo", NAMES);
  expect(store.now()?.names).toBe(NAMES);
  expect(heard).toHaveBeenCalledTimes(2);
  over();
  expect(store.now()).toBeNull();
  leave();
  store.begin("lfo", null, () => {});
  expect(heard).toHaveBeenCalledTimes(3);
});
