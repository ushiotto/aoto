// 音を探す欄: 見つけた音を選ぶ・波形を見る・取り込む。キーだけでもできて、フォーカスは一覧に残る。
import { act, fireEvent, screen, within } from "@testing-library/react";
import { beforeEach, expect, test, vi } from "vitest";
import { answering, endJob, external, renderApp, requests, serve } from "./appHarness";
import { settled } from "./chainHarness";
import { view } from "./fixtures";
import { FOUND_SONG, foundApp, foundBut } from "./foundScene";
import { press } from "./screenSteps";
import {
  DRUMS,
  indexedShelf,
  listed,
  openSounds,
  searchBox,
  shelfBecomes,
  sound,
  soundRequests,
  typeWords,
} from "./soundScene";

vi.mock(import("../api"));

const NAMES = ["Kick.wav", "Snare.wav", "Tom.wav"];

beforeEach(() => {
  serve(view({ project: FOUND_SONG }));
  shelfBecomes(indexedShelf({ [DRUMS]: NAMES.map((name) => sound(name)) }));
  answering(foundApp);
});

const list = () => screen.getByRole("listbox", { name: "見つけた音" });
const chosen = () =>
  within(list())
    .getAllByRole("option")
    .filter((row) => row.getAttribute("aria-selected") === "true")
    .map((row) => row.getAttribute("title")?.split("\n")[0]);
const key = async (name: string) => {
  fireEvent.keyDown(document.activeElement ?? document.body, { key: name });
  await settled();
};
const imports = () => requests().filter(({ op }) => op === "asset_import");
const targets = () => within(screen.getByRole("group", { name: "取り込む行き先" }));
/** 空のスロットを選ぶ。フォーカスは一覧に戻す。 */
const chooseSlot = async () => {
  act(() => {
    screen.getByRole("main").focus();
  });
  // はじめの 1 度は、左上のスロットを選ぶ。
  await key("ArrowDown");
  expect(screen.getByRole("region", { name: "Voice シーン1 に置く音" })).toBeTruthy();
  act(() => {
    list().focus();
  });
};

test("a sound is found, chosen and read with the keys alone", async () => {
  await renderApp();
  await openSounds();
  expect(document.activeElement).toBe(searchBox());
  await key("ArrowDown");
  expect(document.activeElement).toBe(list());
  expect(chosen()).toEqual([`${DRUMS}/Kick.wav`]);
  await key("ArrowDown");
  await key("PageDown");
  await key("ArrowDown");
  expect(chosen(), "読んであるところの端で止まる").toEqual([`${DRUMS}/Tom.wav`]);
  expect(list().getAttribute("aria-activedescendant")).toBe(within(list()).getAllByRole("option")[2]?.id);
  // 選んだ行が見えるところまで、一覧が送られる。
  expect(list().scrollTop).toBeGreaterThan(0);
  await key("PageUp");
  await key("ArrowUp");
  expect(chosen()).toEqual([`${DRUMS}/Kick.wav`]);
  const kick = { path: `${DRUMS}/Kick.wav`, seen: "seen Kick.wav" };
  expect(soundRequests().at(-2)).toEqual({ op: "sound_outline", ...kick });
  expect(soundRequests().at(-1)).toEqual({ op: "sound_tempo", ...kick });
  expect(screen.getByText("名前 174、聞こえた 87 BPM (半分)")).toBeTruthy();
  expect(document.querySelector(".found-wave .wave-shape")?.getAttribute("d")).toContain("V25");
});

test("a pointer chooses too, and leaves the focus with the list", async () => {
  await renderApp();
  await openSounds();
  fireEvent.click(screen.getByRole("option", { name: /Snare/u }));
  await settled();
  expect(chosen()).toEqual([`${DRUMS}/Snare.wav`]);
  expect(document.activeElement).toBe(list());
});

test("each button names its target, and sends the file that was seen as one request", async () => {
  await renderApp();
  await openSounds();
  await key("Enter");
  expect(
    targets()
      .getAllByRole("button")
      .map(({ textContent }) => textContent),
  ).toEqual(["新しいトラック › シーン 1", "切り分ける › シーン 1", "取り込むだけ"]);
  await press("取り込むだけ");
  await settled();
  expect(imports()).toEqual([
    expect.objectContaining({ op: "asset_import", path: `${DRUMS}/Kick.wav`, seen: "seen Kick.wav" }),
  ]);
  expect(imports()[0]).not.toHaveProperty("into");
  expect(document.querySelector(".found-sound output")?.textContent).toBe("取り込みました");
});

test("enter on a sound does nothing without an empty slot, and fills the chosen one otherwise", async () => {
  await renderApp();
  await openSounds();
  await key("ArrowDown");
  await key("Enter");
  expect(imports()).toEqual([]);
  await chooseSlot();
  await key("Enter");
  expect(imports()).toEqual([expect.objectContaining({ into: { type: "slot", track: { id: 12 }, scene: { id: 1 } } })]);
  expect(document.activeElement, "続けて選べる").toBe(list());
  expect(targets().queryByRole("button", { name: /Voice/u }), "もう空ではない").toBeNull();
});

test("a refused import says why, until another sound is chosen", async () => {
  await renderApp();
  await openSounds();
  await key("ArrowDown");
  answering(foundBut("asset_import", { kind: "sound_changed", message: "the file changed" }));
  await press("取り込むだけ");
  await settled();
  expect(screen.getByRole("alert").textContent).toContain("音の中身が変わっています");
  expect(document.activeElement).toBe(list());
  await key("ArrowDown");
  expect(screen.queryByRole("alert")).toBeNull();
});

test("a disk that does not answer offers to read the outline again, and the line below stays", async () => {
  await renderApp();
  await openSounds();
  await typeWords("kick");
  const line = document.querySelector(".status .line")?.textContent;
  answering(foundBut("sound_outline", { kind: "not_answering", message: "no answer" }));
  await key("ArrowDown");
  expect(screen.getByRole("alert").textContent).toContain("ディスクが答えない");
  expect(targets().getByRole("button", { name: "取り込むだけ" })).toHaveProperty("disabled", false);
  expect(document.querySelector(".status .line")?.textContent).toBe(line);
  answering(foundApp);
  await press("もう 1 度");
  await settled();
  expect(document.querySelector(".found-wave .wave-shape")?.getAttribute("d")).not.toBe("");
  expect(screen.queryByRole("alert")).toBeNull();
});

test("one import at a time, and the focus goes back to the list", async () => {
  await renderApp();
  await openSounds();
  await chooseSlot();
  await key("ArrowDown");
  const id = "00000000000000a1.9";
  answering(foundBut("asset_import", { started: id }));
  const button = targets().getByRole("button", { name: "Voice › シーン 1" });
  act(() => {
    button.focus();
  });
  fireEvent.click(button);
  await settled();
  expect(document.activeElement).toBe(list());
  await key("Enter");
  await press("取り込むだけ");
  await settled();
  expect(imports()).toHaveLength(1);
});

test("a file that changed under the choice is said, and is not imported", async () => {
  await renderApp();
  await openSounds();
  await chooseSlot();
  await key("ArrowDown");
  shelfBecomes(indexedShelf({ [DRUMS]: [{ ...sound("Kick.wav"), seen: "another" }] }));
  external({}, { op: "sound_scan" });
  await settled();
  expect(document.querySelector(".found-sound output")?.textContent).toContain("変わっていました");
  await key("Enter");
  expect(imports()).toEqual([]);
  expect(chosen()).toEqual([]);
});

test("a broken sound says why it cannot be used, and its wave is not asked for", async () => {
  const { shape: _, ...broken } = sound("Broken.wav");
  shelfBecomes(indexedShelf({ [DRUMS]: [{ ...broken, problem: "broken" }] }));
  await renderApp();
  await openSounds();
  await chooseSlot();
  fireEvent.click(screen.getByRole("option", { name: /Broken/u }));
  await settled();
  await key("Enter");
  expect(document.querySelector(".found-sound output")?.textContent).toContain("壊れている");
  expect(imports()).toEqual([]);
  expect(soundRequests().map(({ op }) => op)).toEqual(["sound_search"]);
});

test("new words end the choice, and closing the panel stops the reading but keeps the choice", async () => {
  await renderApp();
  await openSounds();
  const id = "00000000000000a1.9";
  answering(foundBut("sound_outline", { started: id }));
  await key("ArrowDown");
  await press("音を探す欄を閉じる");
  await settled();
  expect(requests()).toContainEqual({ op: "job_cancel", job: id });
  endJob(id, { op: "sound_outline", path: "", seen: "" }, { kind: "cancelled", message: "stopped" });
  answering(foundApp);
  await openSounds();
  expect(chosen()).toEqual([`${DRUMS}/Kick.wav`]);
  await typeWords("snare");
  expect(listed()).toEqual(["Snare.wav"]);
  expect(chosen()).toEqual([]);
  expect(screen.queryByRole("region", { name: "選んだ音" })).toBeNull();
});
