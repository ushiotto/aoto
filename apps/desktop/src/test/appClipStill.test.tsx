// 運んでいるあいだに、ポインターを止めたまま起きること (Option、スクロール) と、まだ動かしていない押しをやめること。
// 離して起きるのは、見せていたことだけ。
import { fireEvent, screen } from "@testing-library/react";
import { expect, test, vi } from "vitest";
import { down } from "./chainHarness";
import {
  carry,
  changed,
  commandsSent,
  marks,
  openSession,
  over,
  point,
  release,
  said,
  slot,
  song,
} from "./moveHarness";

vi.mock(import("../api"));

const FROM = { track: { id: 10 }, scene: { clip: 50 } };
const TO_DRUMS = { to_track: { id: 11 }, to_scene: { id: 1 } };

const option = (held: boolean) => fireEvent[held ? "keyDown" : "keyUp"](window, { key: "Alt", altKey: held });

test("Option copies, and pressing or letting go of it over a slot shows and does the other thing at once", async () => {
  await openSession();
  const grabbed = carry("Drums シーン1", { altKey: true });
  expect(marks("Bass シーン1")).toEqual(["lifted", "copying"]);
  expect(slot("Drums シーン1").textContent).toContain("＋ Riff");
  // ポインターは止めたまま、放す。
  option(false);
  expect(marks("Bass シーン1")).toEqual(["lifted", "carrying"]);
  expect(said()).toBe("「Riff」を Drums シーン1 へ移す");
  option(true);
  expect(said()).toBe("「Riff」を Drums シーン1 へ写す");
  release(grabbed, { altKey: true });
  expect(await commandsSent()).toEqual([{ type: "clip_copy", ...FROM, ...TO_DRUMS }]);
  expect(slot("Bass シーン1").textContent).toContain("Riff");
});

test("letting go of Option last moves", async () => {
  await openSession();
  const grabbed = carry("Drums シーン1", { altKey: true });
  option(false);
  release(grabbed);
  expect((await commandsSent()).map(({ type }) => type)).toEqual(["clip_move"]);
});

test("a release that is not what the screen shows does nothing: another slot, none, or the other way", async () => {
  await openSession();
  for (const [under, keys] of [
    [document.body, {}],
    [slot("Bass シーン2"), {}],
    [slot("Drums シーン1"), { altKey: true }],
  ] as const) {
    const grabbed = carry("Drums シーン1");
    point(under);
    release(grabbed, keys);
  }
  expect(await commandsSent()).toEqual([]);
});

test("scrolling under a still pointer moves the mark, and the release goes where the mark is", async () => {
  await openSession();
  const grabbed = carry("Drums シーン1", { altKey: true });
  point(slot("Bass シーン2"));
  fireEvent.scroll(screen.getByRole("main"));
  expect(marks("Drums シーン1")).toEqual([]);
  expect(slot("Bass シーン2").textContent).toContain("＋ Riff");
  point(document.body);
  fireEvent.scroll(screen.getByRole("main"));
  expect(marks("Bass シーン2")).toEqual([]);
  release(grabbed, { altKey: true });
  expect(await commandsSent()).toEqual([]);
});

const ENDINGS = [
  ["Escape", () => void fireEvent.keyDown(document.body, { key: "Escape" })],
  ["the window going to the back", () => void fireEvent.blur(window)],
  [
    "the clip going away and coming back",
    () => {
      changed(1, { project: song([null, null]) });
      changed(2, { project: song() });
    },
  ],
] as const;
test.each(ENDINGS)("%s ends a press that has not moved yet: moving on carries nothing", async (_, end) => {
  await openSession();
  const grabbed = slot("Bass シーン1");
  down(grabbed, 10, 10);
  end();
  over(grabbed, slot("Drums シーン1"));
  expect(marks("Drums シーン1")).toEqual([]);
  release(grabbed);
  expect(await commandsSent()).toEqual([]);
});
test.each(ENDINGS)("%s ends a press that has not moved yet: letting go launches nothing", async (_, end) => {
  await openSession();
  const grabbed = slot("Bass シーン1");
  down(grabbed, 10, 10);
  end();
  release(grabbed);
  expect(await commandsSent()).toEqual([]);
  // 次の押しは、いつもどおり。
  down(grabbed, 10, 10);
  release(grabbed);
  expect((await commandsSent()).map(({ type }) => type)).toEqual(["clip_launch"]);
});
