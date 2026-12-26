// オーディオクリップの欄と、マスターの欄を行き来する: どちらも、自分の相手のものを出し、自分の相手にだけ書く。
import { screen } from "@testing-library/react";
import { expect, test, vi } from "vitest";
import * as api from "../api";
import { chainApp, order, panel, settled } from "./chainHarness";
import { answering } from "./appHarness";
import { commandsSent, face, openClip, picker, slot, song } from "./clipHarness";
import { limiterDevice } from "./deviceFixtures";

vi.mock(import("../api"));

const MASTER = "Master のデバイスチェーン";
const LOOPS = "Loops のデバイスチェーン";
const LIMITED = { ...song(), master: { volume_db: 0, devices: [limiterDevice()] } };
const press = (name: string) => screen.getByRole("button", { name });
/** 右の欄が、どちらのものか (トラック, マスター)。 */
const beside = () => [LOOPS, MASTER].map((name) => press(name).getAttribute("aria-pressed"));

test("the panel of the clip stays with its clip while the panel beside it goes to the master", async () => {
  const user = await openClip({ project: LIMITED });
  await user.click(press(LOOPS));
  await user.click(press(MASTER));
  expect(beside()).toEqual(["false", "true"]);
  expect(order()).toEqual(["1 Limiter"]);
  expect(face().getByRole("figure")).toBeDefined();
  screen.getByRole("main").focus();
  await user.keyboard("{ArrowDown}");
  expect(picker().getByRole("textbox")).toBeDefined();
  expect(beside()).toEqual(["false", "true"]);
  await user.click(slot(1));
  expect(face().getByRole("figure")).toBeDefined();
  expect(order()).toEqual(["1 Limiter"]);
  await user.click(press(LOOPS));
  expect(beside()).toEqual(["true", "false"]);
  expect(face().getByRole("figure")).toBeDefined();
});

test("with both panels open, each key goes to the thing that has the focus", async () => {
  const user = await openClip({ project: LIMITED });
  await user.click(press(MASTER));
  await user.click(panel().getByRole("button", { name: "Master 1 Limiter" }));
  face().getByRole("slider", { name: "Loops Break Gain" }).focus();
  await user.keyboard("{ArrowUp}");
  await settled();
  answering(chainApp);
  panel().getByRole("slider", { name: "Master 1 Limiter Ceiling" }).focus();
  await user.keyboard("{ArrowDown}");
  await settled();
  expect(commandsSent()).toEqual([
    expect.objectContaining({ type: "clip_set_sound", scene: { clip: 51 }, param: "gain_db" }),
    expect.objectContaining({ type: "device_set_param", track: "master", device: { id: 1009 } }),
  ]);
  expect(vi.mocked(api.pickAudioFile)).not.toHaveBeenCalled();
});
