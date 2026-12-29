// 曲の線の欄から、行の無いマスターとリターンの欄 (デバイスチェーンか、行き先) も開くこと。
import { screen } from "@testing-library/react";
import { expect, test, vi } from "vitest";
import { requests } from "./appHarness";
import { limiterDevice } from "./deviceFixtures";
import { inPanel, openLine, picked, pressRow } from "./songLineHarness";
import { linedMaster } from "./songLineRole";

vi.mock(import("../api"));

const button = () => inPanel().getByRole("button", { name: "線のトラックの欄" });
const list = () => inPanel().getByRole("combobox", { name: "線のトラック" });
const isPressed = () => button().getAttribute("aria-pressed");
/** 開いている欄の、面と持ち主。 */
const shown = () => {
  const panel = document.querySelector("section.chain");
  return panel && [panel.getAttribute("aria-label"), panel.querySelector("strong")?.textContent];
};
const open = () => openLine(linedMaster([], [limiterDevice()]));

test("the button opens the panel of what the line is shown for, also of the master and a return", async () => {
  const user = await open();
  const asked = requests().length;
  await user.selectOptions(list(), "Master");
  expect([shown(), isPressed()]).toEqual([null, "false"]);
  await user.click(button());
  expect([shown(), isPressed()]).toEqual([["デバイスチェーン", "Master"], "true"]);
  expect(screen.getByRole("button", { name: "Master 1 Limiter をバイパスする" })).toBeTruthy();
  // 線だけを替えても、欄は替わらない。押せば、替わる。
  await user.selectOptions(list(), "Room");
  expect([shown(), isPressed()]).toEqual([["デバイスチェーン", "Master"], "false"]);
  await user.click(button());
  expect([shown(), isPressed()]).toEqual([["デバイスチェーン", "Room"], "true"]);
  await user.click(button());
  expect([shown(), isPressed()]).toEqual([null, "false"]);
  // 画面だけのこと。文書は変えない。
  expect(
    requests()
      .slice(asked)
      .filter(({ op }) => ["dispatch", "batch"].includes(op)),
  ).toEqual([]);
});

test("the button is next to the list of tracks for Tab, and Enter and Space press it", async () => {
  const user = await open();
  await user.selectOptions(list(), "Master");
  list().focus();
  await user.tab();
  expect(document.activeElement).toBe(button());
  await user.keyboard("{Enter}");
  expect(shown()?.[1]).toBe("Master");
  expect(document.activeElement).toBe(button());
  await user.keyboard(" ");
  expect(shown()).toBeNull();
  expect(document.activeElement).toBe(button());
  expect(picked("線のトラック")).toBe("Master");
});

test("a placement takes the line to its track and leaves the panel of the master open", async () => {
  const user = await open();
  await user.selectOptions(list(), "Master");
  await user.click(button());
  await pressRow("Lead", 300);
  expect([picked("線のトラック"), shown()?.[1], isPressed()]).toEqual(["Lead", "Master", "false"]);
});
