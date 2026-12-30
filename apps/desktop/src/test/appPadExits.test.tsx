// パッドの出口: 選ぶ欄、マス目の印、チェーンに入るパッドの言葉。
import { screen } from "@testing-library/react";
import { expect, test, vi } from "vitest";
import type { Device, Instrument, Pad, Track } from "../types";
import { answering, renderApp, sent, serve } from "./appHarness";
import { project, view } from "./fixtures";
import { drumTrack, padOn } from "./padFixture";
import { chainOfRack, rackOf } from "./rackFixtures";
import { samplerApp } from "./samplerHarness";

vi.mock(import("../api"));

const effect = (id: number): Device => ({ id, kind: "gain", bypassed: false, gain_db: 0 });
const RACK = rackOf(50, chainOfRack(51, [802]), chainOfRack(52, [803], { name: "Drive" }));
const EXIT = "Drums 1 Source C1 Kick の出口";

function kit(pads: Pad[], before: Device[] = [], instrument: Instrument = "drums"): Track {
  const own = drumTrack(pads, instrument);
  return { ...own, devices: [...own.devices, ...before, effect(802), effect(803)], racks: [RACK] };
}
async function openKit(track: Track) {
  serve(view({ project: project({ tracks: [track] }) }));
  answering(samplerApp);
  const user = await renderApp();
  await user.click(screen.getByRole("button", { name: "Drums のデバイスチェーン" }));
  await user.click(screen.getByRole("button", { name: "Drums 1 Source" }));
  return user;
}

test("the exit of the chosen pad is picked from the chains right behind the source", async () => {
  const user = await openKit(kit([padOn(1, 36, null, { name: "Kick" })]));
  expect(screen.getAllByText("名指しのないパッドが入る")).toHaveLength(2);
  await user.selectOptions(screen.getByRole("combobox", { name: EXIT }), "2 Drive");
  expect(sent()).toEqual({ type: "pad_set_chain", track: { id: 10 }, pad: { id: 1 }, chain: { id: 52 } });
});

test("a named chain says whom it hears, the pad says where it goes, and the exit can be left", async () => {
  const user = await openKit(kit([padOn(1, 36, null, { name: "Kick", chain: 52 })]));
  expect(screen.getByText("名指しした 1 枚だけが入る")).toBeDefined();
  expect(screen.getByRole("option", { name: /^C1 Kick、出口 2 Drive/u })).toBeDefined();
  await user.selectOptions(screen.getByRole("combobox", { name: EXIT }), "名指しなし");
  expect(sent()).toEqual({ type: "pad_set_chain", track: { id: 10 }, pad: { id: 1 }, chain: null });
});

test("a resting exit is said in words at the chain, on the pad and in its panel", async () => {
  await openKit(kit([padOn(1, 36, null, { name: "Kick", chain: 52 })], [effect(801)]));
  expect(screen.getByText(/^休み: 名指ししたパッド 1 枚/u)).toBeDefined();
  expect(screen.getByRole("option", { name: /出口 ラック 1 の 2 Drive は休み/u })).toBeDefined();
  expect(screen.getByText(/^休み: ラックが音源のすぐうしろにない/u)).toBeDefined();
});

test("pads hidden behind another source do not speak of exits", async () => {
  await openKit(kit([padOn(1, 36, null, { name: "Kick", chain: 52 })], [], "sampler"));
  expect(screen.getByRole("list", { name: "Drums ラック 1 のチェーン" })).toBeDefined();
  expect(document.querySelector(".chain-hears")).toBeNull();
  expect(screen.queryByRole("combobox", { name: EXIT })).toBeNull();
});
