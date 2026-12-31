// テイクの一覧で、録った周を開いて選ぶ。
import { fireEvent, screen, within } from "@testing-library/react";
import { beforeEach, expect, test, vi } from "vitest";
import { renderApp, requests, seen, serve } from "./appHarness";
import { settled } from "./chainHarness";
import { view } from "./fixtures";
import { takesBecome } from "./recordingHarness";
import { lappedTake, openTakes, storedTake, studio, TAKE, takeList } from "./recordingScene";

vi.mock(import("../api"));

const dialog = () => within(screen.getByRole("alertdialog"));
const rows = () => dialog().queryAllByRole("listitem");
const opener = () => dialog().getByRole("button", { name: /の周$/u });
const press = async (name: RegExp) => {
  fireEvent.click(dialog().getByRole("button", { name }), { detail: 1 });
  await settled();
};
const RECOVER = { op: "take_recover", take: TAKE, slot: { track: { id: 12 }, scene: { id: 2 } } } as const;

beforeEach(() => {
  serve(view({ project: studio() }));
});

test("the laps that are not listed are told in the open row", async () => {
  await renderApp();
  const laps = Array.from({ length: 1001 }, (_, at) => ({
    number: at + 1,
    start: at,
    frames: 1,
    beats: 1,
    complete: true,
  }));
  await openTakes(takeList(lappedTake({ laps })));
  expect(opener().textContent).toContain("1001 周");
  expect(dialog().queryByText(/並べていません/u)).toBeNull();
  await press(/の周$/u);
  expect(dialog().getByText(/^1〜1 周めは、並べていません/u)).toBeDefined();
});

test("a take opens into its laps, any of which goes into the slot, and a take that is gone leaves no rows", async () => {
  await renderApp();
  await openTakes(takeList(lappedTake(), storedTake({ take: "b.1", scene_name: "Chorus" })));
  expect(rows()).toHaveLength(2);
  expect(opener().getAttribute("aria-expanded")).toBe("false");
  opener().focus();
  await press(/の周$/u);
  expect(opener().getAttribute("aria-expanded")).toBe("true");
  expect(document.activeElement).toBe(opener());
  expect(rows()).toHaveLength(5);
  await press(/の 1 周め をスロットに入れる$/u);
  expect(requests()).toEqual([{ ...RECOVER, lap: 1, ...seen(0) }]);
  // 読み直しても、開いたまま。
  expect(rows()).toHaveLength(5);
  await press(/の周$/u);
  expect(rows()).toHaveLength(2);
  await press(/の周$/u);
  takesBecome(takeList());
  await press(/の 3 周め をスロットに入れる$/u);
  expect(rows()).toEqual([]);
});
