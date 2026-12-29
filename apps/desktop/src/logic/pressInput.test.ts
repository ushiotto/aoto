import { expect, test } from "vitest";
import { createPressInput } from "./pressInput";
import { createPressOwner } from "./pressOwner";

const [PAN, CUTOFF] = ["track_mix/id:10/pan", "device_param/id:10/id:1004/cutoff_hz"];
const KEY = { repeat: false, metaKey: false, ctrlKey: false, altKey: false };
function mapping() {
  const owner = createPressOwner();
  const chosen: string[] = [];
  const input = createPressInput(owner, (by, name) => {
    chosen.push(`${by} ${name}`);
  });
  const start = () => {
    owner.startMap({ kind: "lfo", lfo: 30 });
    owner.offer(new Set([PAN, CUTOFF]));
  };
  const key = (name: string, more: object = {}, on: "button" | "select" | null = null) =>
    input.keyDown({ key: name, ...KEY, ...more }, PAN, on);
  return { owner, input, chosen, start, key };
}

test("the whole of a press goes where it was pressed down", () => {
  const { owner, input, chosen, start } = mapping();
  // 編集で押し下げたら、途中で Map が始まっても、編集。
  expect(input.pointerDown(PAN)).toBe(false);
  start();
  expect([input.mouseDown(PAN), input.click(PAN, true)]).toEqual([false, false]);
  expect([input.pointerDown(PAN), input.mouseDown(PAN), input.click(PAN, true), input.doubleClick(PAN)]).toEqual([
    true,
    true,
    true,
    true,
  ]);
  expect(chosen).toEqual([`lfo ${PAN}`]);
  // Map で押し下げたら、途中で終わっても、部品には届かない。
  input.pointerDown(CUTOFF);
  owner.stop();
  expect([input.mouseDown(CUTOFF), input.click(CUTOFF, true)]).toEqual([true, true]);
  expect(chosen).toHaveLength(1);
  expect([input.pointerDown(CUTOFF), input.click(CUTOFF, true)]).toEqual([false, false]);
});

test("a click that no finger made is a press of its own, and one let go elsewhere chooses nothing", () => {
  const { input, chosen, start } = mapping();
  start();
  expect(input.click(PAN, false)).toBe(true);
  input.pointerDown(PAN);
  expect(input.click(null, true)).toBe(false);
  expect(chosen).toHaveLength(1);
});

test("Enter chooses once; the keys that change the part are guarded; the others work", () => {
  const { chosen, start, key } = mapping();
  expect([key("Enter"), key("ArrowUp")]).toEqual(["pass", "pass"]);
  start();
  expect([key("Enter"), key("Enter", { repeat: true })]).toEqual(["swallow", "swallow"]);
  expect(chosen).toEqual([`lfo ${PAN}`]);
  expect(["ArrowUp", "Delete", "a"].map((name) => key(name))).toEqual(["guarded", "guarded", "guarded"]);
  expect([key("Tab"), key("Escape"), key("z", { metaKey: true }), key(" ")]).toEqual(["pass", "pass", "pass", "pass"]);
  // 選択欄は、Space で一覧が開く。
  expect(key(" ", {}, "select")).toBe("swallow");
});

test("Space presses a button when it is let go, for the one that had it when it went down", () => {
  const { owner, input, chosen, start, key } = mapping();
  start();
  key(" ", {}, "button");
  input.keyUp(" ");
  expect(input.click(PAN, false)).toBe(true);
  key(" ", {}, "button");
  owner.stop();
  input.keyUp(" ");
  expect(input.click(PAN, false)).toBe(true);
  expect(chosen).toHaveLength(1);
  expect(input.click(PAN, false)).toBe(false);
});

test("a held key stops where its owner changes, or where the focus was handed on, until it is let go", () => {
  const { owner, input, start, key } = mapping();
  const again = () => key("ArrowUp", { repeat: true });
  key("ArrowUp");
  expect(again()).toBe("pass");
  start();
  expect(again()).toBe("swallow");
  key("ArrowUp");
  owner.stop();
  expect(again()).toBe("swallow");
  key("ArrowUp");
  input.handedOn();
  expect(again()).toBe("swallow");
  input.keyUp("ArrowUp");
  expect([key("ArrowUp"), again()]).toEqual(["pass", "pass"]);
});
