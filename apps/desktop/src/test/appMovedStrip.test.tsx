// 線が動かしている、ストリップの − / ＋ と種類: 鳴っている値を見せ、そこから 1 刻み動く。
import { act, fireEvent, screen } from "@testing-library/react";
import { expect, test, vi } from "vitest";
import type { MovingChange, MovingTarget, Override, Playhead, Request, View } from "../types";
import { answering, DOC, external, renderApp, requests, serve } from "./appHarness";
import { chainApp, hold, settled } from "./chainHarness";
import { playhead, project, slotState, track, view } from "./fixtures";
import { tellMoving } from "./movingScreens";

vi.mock(import("../api"));

const rolling = (more: Partial<Playhead> = {}) =>
  playhead({ rolling: true, slots: [slotState(10, 50, "playing")], ...more });
const song = () => view({ project: project({ tracks: [track()] }), playhead: rolling() });
async function opened() {
  vi.clearAllMocks();
  serve(song());
  answering(chainApp);
  await renderApp();
}
const PAN = { track: 10, target: { type: "track_mix", param: "pan" } } as const;
const VOLUME: MovingTarget = { track: 10, target: { type: "track_mix", param: "volume_db" } };
const MASTER: MovingTarget = { track: "master", target: { type: "track_mix", param: "volume_db" } };
const device = (id: number, param: "gain_db" | "drive_db" | "distortion"): MovingTarget => ({
  track: 10,
  target: { type: "device_param", device: id, param },
});
const hear = (target: MovingTarget, value: MovingChange["values"][number]) =>
  tellMoving({ document: DOC, list: 1, targets: [target], values: [value] });

const up = (name: string) => screen.getByRole("button", { name: `${name}を上げる` });
const number = (name: string) => up(name).parentElement?.querySelector("strong");
const press = async (name: string) => {
  fireEvent.click(up(name));
  await settled();
};
/** 送った書き換えの値。 */
const values = () =>
  requests().flatMap((request) => {
    if (request.op !== "dispatch" && request.op !== "touch") return [];
    const commands = request.op === "dispatch" ? [request.command] : request.commands;
    return commands.flatMap((command) => {
      if (command.type === "master_set_volume") return [command.volume_db];
      return "value" in command ? [command.value] : [];
    });
  });

test.each([
  { name: "Bass の音量", target: VOLUME, heard: -20.04, text: "-20", next: -19 },
  { name: "Bass のパン", target: PAN, heard: 0.5, text: "R50", next: 0.6 },
  { name: "マスターの音量", target: MASTER, heard: -12, text: "-12", next: -11 },
  { name: "Bass のGain", target: device(1005, "gain_db"), heard: -20, text: "-20", next: -17 },
  { name: "Bass のDrive", target: device(1002, "drive_db"), heard: 18, text: "18", next: 24 },
])("$name shows what is heard, and a step starts from there", async ({ name, target, heard, text, next }) => {
  await opened();
  const stored = String(number(name)?.textContent);
  await hear(target, heard);
  expect(number(name)?.textContent).toBe(text);
  expect(number(name)?.title).toContain(`しまってある値は ${stored}。`);
  await press(name);
  expect(values()).toEqual([next]);
});

test("a field without a line, and a field held by hand, step from the stored value", async () => {
  await opened();
  await hear(PAN, 0.5);
  await press("Bass の音量");
  expect(values()).toEqual([1]);

  const overrides = [{ track: 10, target: PAN.target, launch: 1 }];
  act(() => {
    external({ playhead: rolling({ overrides }) }, { op: "show" });
  });
  // 手が持ったあとに届いた、遅れた知らせ。
  await hear(PAN, 0.7);
  expect(number("Bass のパン")?.textContent).toBe("C");
  await press("Bass のパン");
  expect(values()).toEqual([1, 0.1]);
});

/** 書き換えた値を、手の上書きにする (本物のアプリと同じ)。 */
const taking = (own: Override) => (request: Request, current: View) => {
  const answer = { ...chainApp(request, current), playhead: rolling({ overrides: [own] }) };
  if (request.op !== "dispatch" || request.command.type !== "track_set_mix") return answer;
  const { param, value } = request.command;
  const [bass = track()] = current.project.tracks;
  const strip = { ...bass.strip, [param]: value };
  return { ...answer, project: { ...current.project, tracks: [{ ...bass, strip }] } };
};
const GAIN = { type: "device_param", device: 1005, param: "gain_db" } as const;

test.each([
  { name: "Bass のパン", own: PAN, heard: 0.5, sent: [0.6, 0.7, 0.8] },
  { name: "Bass のGain", own: { track: 10, target: GAIN }, heard: -20, sent: [-17, -14, -11] },
])("three quick presses on $name go three steps from what was heard", async ({ name, own, heard, sent }) => {
  await opened();
  answering(taking({ ...own, launch: 1 }));
  await hear(own, heard);
  const release = hold();
  fireEvent.click(up(name));
  fireEvent.click(up(name));
  fireEvent.click(up(name));
  await release();
  expect(values().at(-1)).toBe(sent.at(-1));
  expect(sent).toEqual(expect.arrayContaining(values()));
});

test("a field that chooses shows the kind that is heard, and choosing sends the chosen one", async () => {
  await opened();
  const field = screen.getByRole<HTMLSelectElement>("combobox", { name: "Bass の歪みの種類" });
  const stored = field.value;
  const [heard, chosen] = ["clip", "fold"] as const;
  await hear(device(1002, "distortion"), heard);
  expect(field.value).toBe(heard);
  expect(field.title).toContain(`しまってある値は ${stored}。`);
  fireEvent.change(field, { target: { value: chosen } });
  await settled();
  expect(values()).toEqual([chosen]);
});

test("a kind held by hand is the stored one, whatever a late report says", async () => {
  await opened();
  const field = screen.getByRole<HTMLSelectElement>("combobox", { name: "Bass の歪みの種類" });
  const stored = field.value;
  const target = { type: "device_param", device: 1002, param: "distortion" } as const;
  act(() => {
    external({ playhead: rolling({ overrides: [{ track: 10, target, launch: 1 }] }) }, { op: "show" });
  });
  await hear({ track: 10, target }, "clip");
  expect(field.value).toBe(stored);
  expect(field.title).not.toContain("しまってある値");
});
