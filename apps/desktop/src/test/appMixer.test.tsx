// ミキサーを画面から動かす: 送る依頼 (対象は ID、つまみにはジェスチャーの合言葉)、下の帯の CLI の行、メーターの表示。
import { fireEvent, screen } from "@testing-library/react";
import { beforeEach, expect, test, vi } from "vitest";
import type { Meter, Meters } from "../types";
import {
  answering,
  gestureKey,
  holdNextAnswer,
  live,
  own,
  renderApp,
  requests,
  sent,
  serve,
  tellMeters,
} from "./appHarness";
import { settled } from "./chainHarness";
import { bus, project, track, view } from "./fixtures";
import { gesturesOf, stepApp } from "./stepApp";

vi.mock("../api");

beforeEach(() => {
  serve();
});

const button = (name: string) => screen.getByRole("button", { name });

const bars = (name: string, kind: "peak" | "rms") =>
  Array.from(
    screen.getByRole("meter", { name }).querySelectorAll<HTMLElement>(`.meter-${kind}`),
    (bar) => bar.style.width,
  );

test("the strip steps volume and pan of its own track, by id", async () => {
  const user = await renderApp();
  await user.click(button("Drums の音量を下げる"));
  expect(sent()).toEqual({ type: "track_set_mix", track: { id: 11 }, param: "volume_db", value: -1 });
  expect(
    await screen.findByText(`${live("track-set-mix id:11 volume_db", 0, own("mix:11:volume_db:0"))} -- -1`),
  ).toBeDefined();
  await user.click(button("Bass のパンを上げる"));
  expect(sent()).toEqual({ type: "track_set_mix", track: { id: 10 }, param: "pan", value: 0.1 });
});

test("the switches flip, show their state, and are one undo step each", async () => {
  const soloed = track({ strip: { ...track().strip, soloed: true } });
  serve(view({ project: project({ tracks: [soloed] }) }));
  const user = await renderApp();
  expect(button("Bass のソロ").getAttribute("aria-pressed")).toBe("true");
  expect(button("Bass のミュート").getAttribute("aria-pressed")).toBe("false");
  await user.click(button("Bass のソロ"));
  expect(sent()).toEqual({ type: "track_set_solo", track: { id: 10 }, soloed: false });
  await user.click(button("Bass のミュート"));
  expect(sent()).toEqual({ type: "track_set_mute", track: { id: 10 }, muted: true });
  await user.click(button("Bass の録音と MIDI の対象"));
  expect(sent()).toEqual({ type: "track_set_arm", track: { id: 10 }, armed: true });
  expect(gestureKey()).toBeUndefined();
  expect(await screen.findByText(live("track-set-arm id:10 true"))).toBeDefined();
});

test("a return and a group are shown as strips: name, role, level, mute, solo, meter and chain, but no slots and no arm", async () => {
  const room = bus("return", { id: 20, name: "Room" });
  const drums = bus("group", { id: 21, name: "Kit" });
  serve(view({ project: project({ tracks: [track(), room, drums] }) }));
  const user = await renderApp();
  for (const [name, role] of [
    ["Room", "Return"],
    ["Kit", "Group"],
  ] as const) {
    expect(screen.getByText(role)).toBeDefined();
    expect(screen.queryAllByRole("button", { name: new RegExp(`^${name} シーン`, "u") })).toEqual([]);
    expect(screen.queryByRole("button", { name: `${name} の録音と MIDI の対象` })).toBeNull();
    expect(screen.getByRole("meter", { name: `${name} のメーター` })).toBeDefined();
    expect(button(`${name} のデバイスチェーン`)).toBeDefined();
  }
  await user.click(button("Room の音量を下げる"));
  expect(sent()).toMatchObject({ type: "track_set_mix", track: { id: 20 }, value: -1 });
  await user.click(button("Kit のミュート"));
  expect(sent()).toEqual({ type: "track_set_mute", track: { id: 21 }, muted: true });
  await user.click(button("Kit のソロ"));
  expect(sent()).toEqual({ type: "track_set_solo", track: { id: 21 }, soloed: true });
});

test("the master steps its volume", async () => {
  const user = await renderApp();
  await user.click(button("マスターの音量を下げる"));
  expect(sent()).toEqual({ type: "master_set_volume", volume_db: -1 });
  expect(await screen.findByText(`${live("master-set-volume", 0, own("master:0"))} -- -1`)).toBeDefined();
});

test("a step back up from below the top, pressed before the answer, is not lost at the top, and is the same undo step", async () => {
  serve(view({ project: project({ master: { volume_db: 6, devices: [] } }) }));
  answering(stepApp);
  await renderApp();
  const deliver = holdNextAnswer();
  fireEvent.click(button("マスターの音量を下げる"));
  // 画面は、まだ上の端 (6)。
  fireEvent.click(button("マスターの音量を上げる"));
  await settled();
  deliver();
  await settled();
  expect(requests()).toMatchObject([
    { command: { type: "master_set_volume", volume_db: 5 }, gesture: own("master:0") },
    { command: { type: "master_set_volume", volume_db: 6 }, gesture: own("master:0") },
  ]);
});

test("the same step after another operation is an undo step of its own", async () => {
  serve(view({ project: project({ master: { volume_db: 6, devices: [] } }) }));
  answering(stepApp);
  await renderApp();
  const deliver = holdNextAnswer();
  fireEvent.click(button("マスターの音量を下げる"));
  fireEvent.click(button("メトロノーム"));
  fireEvent.click(button("マスターの音量を上げる"));
  await settled();
  deliver();
  await settled();
  expect(gesturesOf(requests())).toEqual([own("master:0"), undefined, undefined]);
  expect(sent()).toEqual({ type: "master_set_volume", volume_db: 6 });
});

test("meters move without a request, and only the sounding side of the sounding track", async () => {
  await renderApp();
  const quiet: Meter = { peak_db: [null, null], rms_db: [null, null], samples_over_0db: 0, samples_not_finite: 0 };
  const loud: Meter = { peak_db: [-27, null], rms_db: [-43.5, null], samples_over_0db: 0, samples_not_finite: 0 };
  const meters: Meters = {
    tracks: [
      { id: 10, meter: loud },
      { id: 11, meter: quiet },
    ],
    master: { ...loud, peak_db: [3, null] },
    reductions: [],
  };
  await tellMeters(meters);
  expect(bars("Bass のメーター", "peak")).toEqual(["50%", "0%"]);
  expect(bars("Bass のメーター", "rms")).toEqual(["25%", "0%"]);
  expect(bars("Drums のメーター", "peak")).toEqual(["0%", "0%"]);
  expect(screen.getByRole("meter", { name: "マスターのメーター" }).className).toBe("meter over");
  expect(screen.getByRole("meter", { name: "Bass のメーター" }).className).toBe("meter");
  expect(requests()).toEqual([]);
});

test("the question before removing a group counts what is inside it", async () => {
  const kit = bus("group", { id: 21, name: "Kit" });
  const hats = bus("group", { id: 22, name: "Hats", output: 21 });
  const inside = [track({ id: 10, output: 22 }), track({ id: 11, name: "Drums", output: 21 })];
  serve(view({ project: project({ tracks: [...inside, hats, kit] }) }));
  const user = await renderApp();
  await user.click(button("Kit を消す"));
  expect(screen.getByRole("alertdialog", { name: "Kit と、中の 3 本を消しますか" })).toBeDefined();
  await user.click(button("Drums を消す"));
  expect(screen.getByRole("alertdialog", { name: "Drums を消しますか" })).toBeDefined();
});

test("a track is switched off from its strip, and what is inside a group that is off is shown so", async () => {
  const group = bus("group", { name: "Mix", strip: { ...track().strip, off: true } });
  const member = track({ output: group.id });
  serve(view({ project: project({ tracks: [member, group] }) }));
  const user = await renderApp();
  expect(button("Mix のオフ").getAttribute("aria-pressed")).toBe("true");
  // 中身は、自分ではオフでない。黙っているわけは、ボタンの説明にある。
  expect(button("Bass のオフ").getAttribute("aria-pressed")).toBe("false");
  expect(button("Bass のオフ").title).toContain("グループ Mix がオフ");
  expect(button("Bass のオフ").closest(".column")?.classList.contains("off")).toBe(true);
  await user.click(button("Bass のオフ"));
  expect(sent()).toEqual({ type: "track_set_off", track: { id: 10 }, off: true });
  expect(await screen.findByText(live("track-set-off id:10 true"))).toBeDefined();
});
