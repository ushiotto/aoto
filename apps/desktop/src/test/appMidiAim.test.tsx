// MIDI ファイルのトラックを置くスロット: どこから始まり、ダイアログの中でどう替えられるか。マウスだけでも届くこと。
import { act, fireEvent, screen, within } from "@testing-library/react";
import { beforeEach, expect, test, vi } from "vitest";
import { external } from "./appHarness";
import { settled } from "./fileCarry";
import { project } from "./fixtures";
import { AT, begin, closed, dialog, drop, escape, press, said, sent, VOICE } from "./midiFileHarness";
import { slot } from "./moveHarness";

vi.mock(import("../api"));

beforeEach(begin);

const pick = (label: string) => dialog().getByRole<HTMLSelectElement>("combobox", { name: label });
const labels = (label: string) => Array.from(pick(label).options).map((option) => option.text);

test("with the mouse alone: the button among the sounds opens it on the first empty slot, and the place can be changed", async () => {
  await press("音を探す");
  await press("MIDI ファイル…");
  expect(labels("置くトラック")).toEqual(["Bass", "Lead"]);
  expect([pick("置くトラック").value, pick("シーン").value]).toEqual(["10", "2"]);
  expect(labels("シーン")).toHaveLength(1);
  fireEvent.change(pick("置くトラック"), { target: { value: "11" } });
  expect(labels("シーン")).toHaveLength(2);
  fireEvent.change(pick("シーン"), { target: { value: "1" } });
  await press("置く");
  expect(sent("midi_import")).toMatchObject([{ order: AT }]);
  expect(slot("Lead シーン1").className).toContain("selected");
});

test("the slot that is selected comes first, and where no slot is empty the button says why", async () => {
  await drop("Lead シーン2");
  expect([pick("置くトラック").value, pick("シーン").value]).toEqual(["11", "2"]);
  escape();
  await press("音を探す");
  const sounds = within(screen.getByRole("region", { name: "音を探す" })).getByRole("button", {
    name: "MIDI ファイル…",
  });
  fireEvent.click(sounds);
  await settled();
  expect([pick("置くトラック").value, pick("シーン").value]).toEqual(["11", "2"]);
  escape();
  act(() => {
    external({ project: project({ tracks: [VOICE] }) }, { op: "show" });
  });
  expect(sounds.getAttribute("aria-disabled")).toBe("true");
  fireEvent.click(sounds);
  await settled();
  expect(closed()).toBe(true);
  expect(said()).toContain("ノートを置ける空のスロットがありません");
});
