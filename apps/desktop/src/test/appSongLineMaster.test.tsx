// マスターの曲の時間の線: 行が無いので、線の欄の一覧から開き、描き、手で触ったら線に戻す。
import { screen } from "@testing-library/react";
import { expect, test, vi } from "vitest";
import { yOf } from "../logic/laneDrawing";
import type { Override } from "../types";
import { sentAll } from "./clipHarness";
import { limiterDevice } from "./deviceFixtures";
import { playhead } from "./fixtures";
import { at, laneFor, VOLUME } from "./laneFixtures";
import { inPanel, measured, openLine, picked, pressRow, pull } from "./songLineHarness";
import { linedMaster } from "./songLineRole";

vi.mock(import("../api"));

const FADE = { target: VOLUME, points: [at(0, 0), at(16, -12)] };
const REFS = { track: "master", scene: "song", target: VOLUME };
const { scale } = laneFor(VOLUME);
const y = (db: number) => yOf(scale.heightOf(db));
const commands = () => sentAll().map(({ command }) => command);
const lists = () => inPanel().getAllByRole("combobox").slice(0, 2);

async function openMaster(overrides: Override[] = []) {
  const user = await openLine(linedMaster([FADE], [limiterDevice()]), { playhead: playhead({ overrides }) });
  await user.selectOptions(inPanel().getByRole("combobox", { name: "線のトラック" }), "Master");
  measured();
  return user;
}

test("the line of the master opens from the list, and is drawn on like any other", async () => {
  await openMaster();
  expect(screen.getByRole("region", { name: "Master の 音量 の、曲の線" })).toBeTruthy();
  expect(picked("線の値")).toBe("● 音量");
  expect(lists()[1]?.textContent).not.toMatch(/パン|センド/u);
  await pull([600, y(-6)], [600, y(-6)]);
  await pull([400, y(-12)], [500, y(-12)]);
  expect(commands()).toMatchObject([
    { type: "envelope_set_point", ...REFS, point: { beat: 24 } },
    { type: "envelope_move_point", ...REFS, point: 2, beat: 20 },
  ]);
});

test("a value of the master that is by hand goes back to its line from the panel", async () => {
  const user = await openMaster([{ track: "master", target: VOLUME, launch: 0 }]);
  await user.click(inPanel().getByRole("button", { name: "線に戻す" }));
  expect(commands()).toEqual([{ type: "envelope_resume", scope: { type: "value", track: "master", target: VOLUME } }]);
});

test("the master keeps its value while another line is looked at, and a placement takes the panel to its track", async () => {
  const user = await openMaster();
  await user.selectOptions(
    inPanel().getByRole("combobox", { name: "線の値" }),
    screen.getByRole("option", { name: /Ceiling/u }),
  );
  await pressRow("Lead", 300);
  expect(picked("線のトラック")).toBe("Lead");
  await user.selectOptions(inPanel().getByRole("combobox", { name: "線のトラック" }), "Master");
  expect(picked("線の値")).toMatch(/Ceiling/u);
});
