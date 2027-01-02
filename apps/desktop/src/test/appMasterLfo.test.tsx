// マスターの LFO の段: トラックの段と同じ部品で、マスターを指す Command を送り、マスターのつまみだけを選ばせる。
import { fireEvent, screen, within } from "@testing-library/react";
import { expect, test, vi } from "vitest";
import type { Lfo } from "../types";
import type { LaneTarget } from "../logic/laneScale";
import { answering, renderApp, requests, serve } from "./appHarness";
import { chainApp, panel, settled } from "./chainHarness";
import { limiterDevice } from "./deviceFixtures";
import { playhead, project, track, view } from "./fixtures";
import { lfo } from "./lfoFixtures";
import { press } from "./screenSteps";

vi.mock(import("../api"));

const VOLUME = { type: "track_mix", param: "volume_db" } as const satisfies LaneTarget;
const CEILING = { type: "device_param", device: 1009, param: "lim_ceiling_db" } as const satisfies LaneTarget;
const SWAYING = lfo({
  targets: [
    { target: VOLUME, depth: 0.5 },
    { target: CEILING, depth: -0.5 },
  ],
});
const MAP = "LFO 1 の先を、つまみを押して選ぶ";
const LOUDER = "マスターの音量を上げる";
const dispatched = () => requests().flatMap((request) => (request.op === "dispatch" ? [request.command] : []));
const button = (name: string) => screen.getByRole<HTMLButtonElement>("button", { name });

async function opened(lfos: Lfo[]) {
  const master = { volume_db: -6, devices: [limiterDevice({ lim_ceiling_db: -3 })], lfos };
  serve(view({ project: project({ tracks: [track()], master }), playhead: playhead({ beats: 1.5 }) }));
  answering(chainApp);
  const user = await renderApp();
  await press("Master のデバイスチェーン");
  return user;
}

test("the first LFO of the master is added from its panel, with the line for the CLI", async () => {
  await opened([]);
  expect(panel().getByText("▾ LFO 0")).toBeTruthy();
  await press("＋ LFO");
  await settled();
  expect(dispatched()).toEqual([{ type: "lfo_add", track: "master", shape: "sine", rate: { beats: 4 } }]);
  expect(await screen.findByText(/^\$ aoto --live lfo-add master /u)).toBeTruthy();
});

test("with Map on, only knobs of the master can be chosen, its volume among them", async () => {
  await opened([lfo({ targets: [] })]);
  await press(MAP);
  await settled();
  const parts = Array.from(document.querySelectorAll<HTMLElement>("[data-map].pickable"));
  const names = parts.map((own) => own.dataset["map"]);
  expect(names).toContain("master_volume");
  expect(names).toContain("device_param/master/id:1009/lim_ceiling_db");
  expect(names.join(" ")).not.toContain("id:10/");
  fireEvent.click(button(LOUDER));
  await settled();
  expect(dispatched()).toEqual([
    { type: "lfo_set_depth", track: "master", lfo: { id: 30 }, target: VOLUME, depth: 0.1 },
  ]);
});

test("the list offers the values of the master alone", async () => {
  const user = await opened([lfo({ targets: [] })]);
  const list = screen.getByRole("combobox", { name: "LFO 1 の先を選ぶ" });
  const groups = Array.from(list.querySelectorAll("optgroup"), ({ label }) => label);
  expect(groups).toEqual(["Master", "1 Limiter"]);
  expect(within(list).queryByRole("option", { name: "パン" })).toBeNull();
  await user.selectOptions(list, within(list).getByRole("option", { name: "Ceiling" }));
  await settled();
  expect(dispatched()).toMatchObject([{ type: "lfo_set_depth", track: "master", target: { device: { id: 1009 } } }]);
});

// 揺れているのは音だけで、つまみは決めた値のまま。動かして送るのも、その値から。
test("a swaying master marks its volume and its knob, and both keep the values that were set", async () => {
  await opened([SWAYING]);
  expect(document.querySelector('[data-map="master_volume"] .swung')?.textContent).toBe("-6");
  const ceiling = panel().getByRole("slider", { name: "Master 1 Limiter Ceiling" });
  expect(document.querySelector('[data-map$="/lim_ceiling_db"] .swung')).not.toBeNull();
  expect(ceiling.getAttribute("aria-valuenow")).toBe("-3");
  await press(LOUDER);
  await settled();
  expect(dispatched()).toEqual([{ type: "master_set_volume", volume_db: -5 }]);
});

test("a depth of the master is stepped, taken off and its LFO removed, each naming the master", async () => {
  await opened([SWAYING]);
  const depth = screen.getByRole("slider", { name: "LFO 1 が 音量 を動かす量" });
  depth.focus();
  fireEvent.keyDown(depth, { key: "ArrowRight" });
  await settled();
  await press("LFO 1 から 1 Limiter Ceiling を外す");
  await press("LFO 1 を消す");
  await settled();
  expect(dispatched()).toMatchObject([
    { type: "lfo_set_depth", track: "master", target: VOLUME, depth: 0.55 },
    { type: "lfo_clear_target", track: "master", lfo: { id: 30 } },
    { type: "lfo_remove", track: "master", lfo: { id: 30 } },
  ]);
});

test("the ninth LFO of the master is not offered, and the reason names the master", async () => {
  await opened(Array.from({ length: 8 }, (_, index) => lfo({ id: 30 + index })));
  expect(button("＋ LFO").disabled).toBe(true);
  expect(button("＋ LFO").title).toBe("LFO は、マスターに 8 個まで");
});

test("the master has no notes, so its LFO has no choice of how to sway", async () => {
  await opened([SWAYING]);
  expect(panel().getByRole("slider", { name: "LFO 1 の始まり" })).toBeTruthy();
  expect(panel().queryByRole("combobox", { name: "LFO 1 の揺れ方" })).toBeNull();
});
