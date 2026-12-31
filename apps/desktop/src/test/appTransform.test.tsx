// ノートの形を変えるボタン (Quant… の欄の中) とキー: 2 倍・半分・逆順・上下の反転。
import { fireEvent, screen } from "@testing-library/react";
import { expect, test, vi } from "vitest";
import { hold, settled } from "./chainHarness";
import { note } from "./fixtures";
import { AT, ids, tap } from "./noteCopyHarness";
import { commandsSent, open, theNote } from "./noteHarness";

vi.mock(import("../api"));

const A = note({ id: 100, pitch: 45, start: 0, length: 0.5 });
const B = note({ id: 101, pitch: 47, start: 1, length: 1 });
const button = (name: string) => screen.getByRole("button", { name });
const click = (name: string) => fireEvent.click(button(name));
const sent = (named: number[], how: string) => ({ type: "notes_transform", ...AT, notes: ids(...named), how });
const KINDS = [
  ["ノートの時間を 2 倍にする", "]", "double"],
  ["ノートの時間を半分にする", "[", "halve"],
  ["ノートの前後を逆にする", "r", "reverse"],
  ["ノートを上下に返す", "i", "invert"],
] as const;

test.each(KINDS)(
  "%s: the button and the key %s send the same one command for the chosen notes",
  async (name, key, how) => {
    await open([A, B]);
    click("ノートをそろえる");
    expect(button(name).hasAttribute("disabled")).toBe(true);
    tap(theNote(0));
    tap(theNote(1), { shiftKey: true });
    click(name);
    await settled();
    expect(commandsSent()).toEqual([sent([100, 101], how)]);
    fireEvent.keyDown(theNote(0), { key });
    await settled();
    expect(commandsSent()).toEqual([sent([100, 101], how), sent([100, 101], how)]);
  },
);

test("turning a single note around or upside down changes nothing, so nothing is sent; its time still doubles", async () => {
  await open([A, B]);
  click("ノートをそろえる");
  tap(theNote(0));
  click("ノートの前後を逆にする");
  click("ノートを上下に返す");
  click("ノートの時間を 2 倍にする");
  await settled();
  expect(commandsSent()).toEqual([sent([100], "double")]);
  expect(screen.queryByRole("alert")).toBeNull();
});

test("a key on a focused note that is not chosen takes that one", async () => {
  await open([A, B]);
  tap(theNote(0));
  fireEvent.keyDown(theNote(1), { key: "[" });
  await settled();
  expect(commandsSent()).toEqual([sent([101], "halve")]);
});

test("the button pressed before the answer to ⌘D takes the copies, not the old notes", async () => {
  await open([A, B]);
  click("ノートをそろえる");
  tap(theNote(0));
  const release = hold();
  fireEvent.keyDown(theNote(0), { key: "d", metaKey: true });
  click("ノートの時間を半分にする");
  await release();
  expect(commandsSent()).toHaveLength(2);
  expect(commandsSent()[1]).toMatchObject({ type: "notes_transform", how: "halve" });
  expect(commandsSent()[1]).not.toMatchObject({ notes: ids(100) });
});
