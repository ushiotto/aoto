// デバイスチェーンの欄: 開く、足す、消す、バイパス、並べ替え、値を打つ・選ぶ・既定値に戻す。
import { act, fireEvent, screen, waitFor, within } from "@testing-library/react";
import { expect, test, vi } from "vitest";
import * as api from "../api";
import type { Device, Meter } from "../types";
import { answering, audioBecomes, external, lastRequest, requests, sent, tellMeters } from "./appHarness";
import { CHAIN, dial, down, move, openChain, order, panel, press, up } from "./chainHarness";
import { audioLost, audioReport, audioStatus, project, stream, track } from "./fixtures";

vi.mock(import("../api"));

const BASS = { track: { id: 10 } };
const [source, drive, crush, filter, gain, eq, saturator] = CHAIN;
if (!source || !drive || !crush || !filter || !gain || !eq || !saturator) throw new Error("the chain has 7 devices");
const bassWith = (devices: Device[]) => ({
  project: project({ tracks: [track({ devices }), track({ id: 11, name: "Drums" })] }),
  revision: 5,
});

test("the panel lists every device in the order of the signal, and only the source is fixed", async () => {
  await openChain();
  expect(order()).toEqual(["1 Source", "2 Drive", "3 Crush", "4 Filter", "5 Gain", "6 EQ", "7 Saturator"]);
  for (const what of ["を消す", "をバイパスする", "を並べ替える"]) {
    expect(panel().queryByRole("button", { name: `Bass 1 Source ${what}` })).toBeNull();
    expect(panel().getByRole("button", { name: `Bass 6 EQ ${what}` })).toBeDefined();
  }
});

test("the panel follows the selected track, goes away with its track, and closes", async () => {
  const user = await openChain();
  await user.click(screen.getByRole("button", { name: "Drums シーン1 空" }));
  expect(panel().getByText("Drums")).toBeDefined();
  act(() => {
    external({ project: project({ tracks: [track()] }), revision: 9 }, { op: "show" });
  });
  expect(screen.queryByRole("region", { name: "デバイスチェーン" })).toBeNull();
  await user.click(screen.getByRole("button", { name: "Bass のデバイスチェーン" }));
  await user.click(screen.getByRole("button", { name: "デバイスチェーンを閉じる" }));
  expect(screen.queryByRole("region", { name: "デバイスチェーン" })).toBeNull();
});

test("adding a device puts it at the end and opens it", async () => {
  const user = await openChain();
  await user.selectOptions(panel().getByRole("combobox", { name: "デバイスを足す" }), "saturator");
  expect(sent()).toEqual({ type: "device_insert", ...BASS, position: 8, kind: "saturator" });
  await waitFor(() => {
    expect(dial("Bass 8 Saturator Drive")).toBeDefined();
  });
});

test("removing asks first, with the focus on No", async () => {
  await openChain();
  press("Bass 6 EQ を消す");
  const question = within(panel().getByRole("alertdialog", { name: "Bass 6 EQ を消しますか" }));
  expect(document.activeElement).toBe(question.getByRole("button", { name: "No" }));
  fireEvent.click(question.getByRole("button", { name: "No" }));
  expect(requests()).toEqual([]);
  press("Bass 6 EQ を消す");
  fireEvent.click(panel().getByRole("button", { name: "Yes" }));
  expect(sent()).toEqual({ type: "device_remove", ...BASS, device: { id: eq.id } });
  await waitFor(() => {
    expect(order()).not.toContain("6 EQ");
  });
});

test("bypass flips, and shows on the device", async () => {
  await openChain();
  press("Bass 6 EQ をバイパスする");
  expect(sent()).toEqual({ type: "device_set_bypass", ...BASS, device: { id: eq.id }, bypassed: true });
  await waitFor(() => {
    expect(panel().getByRole("button", { name: "Bass 6 EQ をバイパスする" }).getAttribute("aria-pressed")).toBe("true");
  });
  press("Bass 6 EQ");
  expect(panel().getByText("バイパス中")).toBeDefined();
});

test("a value can be typed; the number goes out as typed and the focus comes back to the dial", async () => {
  const user = await openChain();
  press("Bass 6 EQ");
  dial("Bass 6 EQ Bell 1 freq").focus();
  await user.keyboard("{Enter}");
  const input = panel().getByRole("textbox", { name: "Bass 6 EQ Bell 1 freq の新しい値" });
  expect(document.activeElement).toBe(input);
  await user.keyboard("1.25k{Enter}");
  expect(sent()).toMatchObject({ device: { id: eq.id }, param: "eq_bell1_hz", value: 1250 });
  expect(document.activeElement).toBe(dial("Bass 6 EQ Bell 1 freq"));
  await waitFor(() => {
    expect(dial("Bass 6 EQ Bell 1 freq").getAttribute("aria-valuetext")).toBe("1250 Hz");
  });
});

test("text that is not a number, and Escape, send nothing", async () => {
  const user = await openChain();
  press("Bass 5 Gain");
  await user.dblClick(dial("Bass 5 Gain Gain"));
  await user.keyboard("loud{Enter}");
  await user.dblClick(dial("Bass 5 Gain Gain"));
  await user.keyboard("3{Escape}");
  expect(requests()).toEqual([]);
});

test("arrows step, with shift finer, and delete or alt-click goes back to the default", async () => {
  const user = await openChain();
  press("Bass 7 Saturator");
  const knob = dial("Bass 7 Saturator Drive");
  knob.focus();
  await user.keyboard("{ArrowUp}{ArrowRight}{Shift>}{ArrowUp}{/Shift}");
  await waitFor(() => {
    expect(knob.getAttribute("aria-valuetext")).toBe("2.1 dB");
  });
  await user.keyboard("{Delete}");
  expect(sent()).toMatchObject({ param: "sat_drive_db", value: 0 });
  const mix = dial("Bass 7 Saturator Mix");
  down(mix, 10, 0, { altKey: true });
  move(mix, 90);
  expect(sent()).toMatchObject({ param: "sat_mix", value: 1 });
  expect(requests()).toHaveLength(5);
});

test("a curve is chosen from a list, a band is a switch", async () => {
  const user = await openChain();
  press("Bass 7 Saturator");
  await user.selectOptions(panel().getByRole("combobox", { name: "Bass 7 Saturator Shape" }), "diode");
  expect(sent()).toMatchObject({ device: { id: saturator.id }, param: "sat_shape", value: "diode" });
  press("Bass 6 EQ");
  press("Bass 6 EQ Low cut");
  expect(sent()).toMatchObject({ device: { id: eq.id }, param: "eq_low_cut", value: "enabled" });
});

test("command and an arrow move the focused device, and the line at the bottom is that request", async () => {
  const user = await openChain();
  panel().getByRole("button", { name: "Bass 6 EQ" }).focus();
  await user.keyboard("{Meta>}{ArrowUp}{/Meta}");
  expect(sent()).toEqual({ type: "device_move", ...BASS, device: { id: eq.id }, position: 5 });
  await waitFor(() => {
    expect(order().slice(4)).toEqual(["5 EQ", "6 Gain", "7 Saturator"]);
  });
  expect(screen.getByText(/^\$ aoto --live device-move id:10 id:1006 5 /u)).toBeDefined();
});

/** 並べ替えのつまみ。jsdom には配置が無いので、見出しの高さ 20 px が並んでいることにする。 */
function gripOf(name: string) {
  for (const [at, item] of panel().getAllByRole("listitem").entries()) {
    vi.spyOn(item, "getBoundingClientRect").mockReturnValue(new DOMRect(0, at * 20, 300, 20));
  }
  return panel().getByRole("button", { name: `${name} を並べ替える` });
}

test("dragging a device sends one move by id when it is dropped", async () => {
  await openChain();
  const grip = gripOf("Bass 6 EQ");
  down(grip, 0, 110);
  move(grip, 0, 60);
  move(grip, 0, 25);
  expect(requests()).toEqual([]);
  up(grip, 0, 25);
  expect(sent()).toEqual({ type: "device_move", ...BASS, device: { id: eq.id }, position: 2 });
});

test("a reorder ends without a request when the chain changes under it, and on Escape", async () => {
  const user = await openChain();
  let grip = gripOf("Bass 6 EQ");
  down(grip, 0, 110);
  move(grip, 0, 25);
  act(() => {
    external(bassWith([source, crush, drive, filter, gain, eq, saturator]), { op: "show" });
  });
  move(grip, 0, 45);
  up(grip, 0, 45);
  grip = gripOf("Bass 6 EQ");
  down(grip, 0, 110);
  move(grip, 0, 25);
  await user.keyboard("{Escape}");
  up(grip, 0, 25);
  expect(requests()).toEqual([]);
});

/** メーターの読み。ピークが `peak`、0 dB を超えたサンプルが `over` 個。 */
const meter = (peak: number, over: number): Meter => ({
  peak_db: [peak, peak],
  rms_db: [-9, -9],
  samples_over_0db: over,
  samples_not_finite: 0,
});

test("the delay of the saturator and the samples over 0 dB are on the screen", async () => {
  await openChain();
  expect(panel().getByText("遅れ 38 フレーム (0.79 ms)")).toBeDefined();
  expect(panel().getByText("0 dB 超え 0")).toBeDefined();
  await tellMeters({ tracks: [{ id: 10, meter: meter(7, 1234) }], master: meter(-9, 0) });
  expect(panel().getByText("0 dB 超え 1234").className).toContain("hot");
});

test("the curve is computed at the rate of the running stream, and says when there is none", async () => {
  await openChain();
  press("Bass 6 EQ");
  await waitFor(() => {
    expect(panel().getByText("48000 Hz で計算")).toBeDefined();
  });
  act(() => {
    audioBecomes(audioReport(audioStatus({ serial: 2, stream: stream(96_000) })));
  });
  expect(panel().getByText("96000 Hz で計算")).toBeDefined();
  expect(panel().getByText("遅れ 38 フレーム (0.40 ms)")).toBeDefined();
  act(() => {
    audioBecomes(audioReport(audioLost(3)));
  });
  expect(panel().getByText("48000 Hz と仮定 (音が出ていない)")).toBeDefined();
});

test("a refused edit leaves the chain as it was and says why", async () => {
  const user = await openChain();
  answering({ kind: "rejected", message: "the track already has 16 devices" });
  await user.selectOptions(panel().getByRole("combobox", { name: "デバイスを足す" }), "eq");
  expect(lastRequest()).toMatchObject({ op: "dispatch", command: { type: "device_insert", kind: "eq" } });
  await screen.findByText("the track already has 16 devices");
  expect(order()).toHaveLength(7);
  expect(api.execute).toHaveBeenCalled();
});
