// 見つけた音を、ドラムのパッドに入れる: 運んで離すか、マスを選んでボタンを押す。どちらも、取り込みの依頼を 1 つだけ送る。
import { act, fireEvent, screen, within } from "@testing-library/react";
import { beforeEach, expect, test, vi } from "vitest";
import { answering, renderApp, requests, serve } from "./appHarness";
import { down, settled } from "./chainHarness";
import { project, track, view } from "./fixtures";
import { over, release } from "./moveHarness";
import { drumTrack, padOn } from "./padFixture";
import { DRUMS, indexedShelf, openSounds, shelfBecomes, sound, soundApp } from "./soundScene";

vi.mock(import("../api"));

const KIT = drumTrack([padOn(1, 36, null, { name: "Kick" })]);
const SONG = project({ tracks: [KIT, track({ id: 11, name: "Bass" })] });
const cell = (name: string) => screen.getByRole("option", { name });
const row = () => screen.getByRole("option", { name: /Kick\.wav/u });
const asked = () => requests();
const to = (name: string) => screen.getByRole("button", { name });
const kit = () => screen.queryByRole("listbox", { name: "Drums のパッド" });
const press = (key: string) => {
  fireEvent.keyDown(document.activeElement ?? document.body, { key });
};

/** ドラムのスロットを選んで、音を探す欄を開いたところ。 */
beforeEach(async () => {
  serve(view({ project: SONG }));
  shelfBecomes(indexedShelf({ [DRUMS]: [sound("Kick.wav")] }));
  answering((request, current) =>
    request.op === "asset_import" ? { revision: current.revision + 1 } : soundApp(request, current),
  );
  await renderApp();
  act(() => {
    screen.getByRole("main").focus();
  });
  press("ArrowDown");
  await openSounds();
});

/** 音を `under` の上まで運んで離す。 */
async function drop(under: Element) {
  const grabbed = row();
  down(grabbed, 10, 10);
  over(grabbed, under);
  const look = under.className;
  release(grabbed);
  await settled();
  return look;
}

test.each([
  ["C1 Kick、音なし", { type: "pad", track: { id: 10 }, pad: { id: 1 } }],
  ["C#1 空", { type: "new_pad", track: { id: 10 }, note: 37 }],
])("a sound dropped on %s is one import, and nothing is played", async (name, into) => {
  expect(await drop(cell(name))).toContain("landing");
  expect(asked()).toHaveLength(1);
  expect(asked()).toMatchObject([{ op: "asset_import", into }]);
});

test("a sound let go outside the cells goes nowhere", async () => {
  const grabbed = row();
  down(grabbed, 10, 10);
  over(grabbed, cell("C1 Kick、音なし"));
  over(grabbed, document.body);
  release(grabbed);
  await settled();
  expect(asked()).toEqual([]);
});

test("the button puts the chosen sound on the chosen cell, by keys alone", async () => {
  expect(to("Drums › C1 Kick")).toHaveProperty("disabled", true);
  fireEvent.click(row());
  await settled();
  act(() => kit()?.focus());
  press("ArrowRight");
  await settled();
  fireEvent.click(to("Drums › C#1 の新しいパッド"));
  await settled();
  expect(asked()).toMatchObject([{ op: "asset_import", into: { type: "new_pad", note: 37 } }]);
  expect(asked()).toHaveLength(1);
});

test("the pads are there only while a track of drums is chosen", async () => {
  expect(
    within(screen.getByRole("region", { name: "音を探す" })).getByRole("listbox", { name: "Drums のパッド" }),
  ).toBe(kit());
  act(() => {
    screen.getByRole("main").focus();
  });
  press("ArrowRight");
  await settled();
  expect(kit()).toBeNull();
});
