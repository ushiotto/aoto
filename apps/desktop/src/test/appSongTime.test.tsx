// 曲の時間を、ループの範囲で入れる・抜く: キーと、曲の上のボタン。
import { act, fireEvent, screen } from "@testing-library/react";
import { expect, test, vi } from "vitest";
import type { Project } from "../types";
import { external } from "./appHarness";
import { settled } from "./chainHarness";
import { transport } from "./fixtures";
import { boxes, FIRST, focusSong, live, openSong, SECOND, sent } from "./songEditor";
import { songProject } from "./songTracks";

vi.mock(import("../api"));

// 1 拍 25 px。範囲は 4 拍めから 12 拍め: 1 行めの 2 つと、2 行めの 1 つに掛かる。
const songOf = (start: number, end: number): Project => ({
  ...songProject(FIRST, SECOND),
  transport: transport({ loop: { enabled: false, start, end } }),
});
const OVER = songOf(4, 12);
const REMOVE = "{Meta>}{Shift>}{Backspace}{/Shift}{/Meta}";
const ASKS = "範囲を抜く・3 つを切る・もう 1 度押すと決まる";
const DELETED = { type: "arrange_delete_time", start: 4, end: 12 };
const button = (name: string) => screen.getByRole("button", { name });

async function song(project: Project) {
  const user = await openSong(project);
  focusSong();
  return {
    user,
    press: async (keys: string) => {
      await user.keyboard(keys);
      await settled();
    },
  };
}

test("time is inserted at once, by the key and by the button", async () => {
  const { user, press } = await song(OVER);
  await press("{Meta>}i{/Meta}");
  await user.click(button("ループの範囲の時間を入れる"));
  await settled();
  const inserted = { type: "arrange_insert_time", at: 4, length: 8 };
  expect(sent()).toEqual([inserted, inserted]);
  expect(screen.getByText(/aoto --live arrange-insert-time 4 8/u)).toBeDefined();
});

test("the first press shows what goes, the second sends it", async () => {
  const { press } = await song(OVER);
  await press(REMOVE);
  expect([sent(), live()]).toEqual([[], ASKS]);
  expect(boxes(".song-lost").length).toBeGreaterThan(1);
  await press(REMOVE);
  expect(sent()).toEqual([DELETED]);
  expect(boxes(".song-lost")).toEqual([]);
});

test("the button asks the same way, and a press elsewhere forgets", async () => {
  const { user } = await song(OVER);
  const remove = button("ループの範囲の時間を抜く");
  await user.click(remove);
  expect([sent(), live()]).toEqual([[], ASKS]);
  await user.click(button("曲を拡大"));
  expect(live()).toBe("");
  await user.click(remove);
  expect(sent()).toEqual([]);
  await user.click(remove);
  await settled();
  expect(sent()).toEqual([DELETED]);
});

test("Escape, a moved focus and a changed range forget what was shown; an empty range needs no second press", async () => {
  const { press } = await song(OVER);
  await press(REMOVE);
  await press("{Escape}");
  expect(live()).toBe("");
  await press(REMOVE);
  expect(live()).toBe(ASKS);
  act(() => {
    button("曲を拡大").focus();
  });
  expect(live()).toBe("");
  focusSong();
  await press(REMOVE);
  await act(async () => {
    external({ project: songOf(4, 11), revision: 9 }, { op: "show" });
    await settled();
  });
  expect(live()).toBe("");
  await press(REMOVE);
  expect(sent()).toEqual([]);
  await act(async () => {
    external({ project: songOf(18, 22), revision: 10 }, { op: "show" });
    await settled();
  });
  fireEvent.click(button("ループの範囲の時間を抜く"));
  await settled();
  expect(sent()).toEqual([{ type: "arrange_delete_time", start: 18, end: 22 }]);
});
