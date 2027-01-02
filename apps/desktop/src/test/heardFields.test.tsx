// 線で動かせる値の欄のすべて: 鳴っている値を見せ、しまってある値を言い、1 段は、鳴っている値から動く。
//
// 線で動かせる値は Rust の表から、欄は画面から読む: 値や欄を足しても、ここに何も書かなくても確かめられる。値を送る部品の種類が増えた
// ときは、heardParts.test.ts が言う。
import { expect, test, vi } from "vitest";
import type { Instrument } from "../types";
import { answering, renderApp, serve } from "./appHarness";
import { chainApp } from "./chainHarness";
import { bus, project, view } from "./fixtures";
import { heardFaults, openFace } from "./heardFaults";
import { DEVICES, DRIVABLE, FACES, faceDevice, linedOn, lineHost, SEND, STRIPS } from "./linedValues";
import { press } from "./screenSteps";

vi.mock(import("../api"));

async function opened(source: Instrument) {
  vi.clearAllMocks();
  serve(view({ project: project({ tracks: [lineHost(source), bus("return")] }) }));
  answering(chainApp);
  await renderApp();
  await press("Bass のデバイスチェーン");
}

test.each(FACES)("every value of $name that a line can move shows what is heard", async (face) => {
  await opened(face.source);
  await openFace(face.at);
  expect(await heardFaults(linedOn(faceDevice(face)))).toEqual([]);
});

test("so do the strips, the macros and the sends", async () => {
  await opened("saw");
  expect(await heardFaults(STRIPS)).toEqual([]);
  await press("行き先の面");
  expect(await heardFaults([SEND])).toEqual([]);
});

test("the walk meets every value of the table that a line can move", () => {
  const met = FACES.flatMap((face) => linedOn(faceDevice(face)).map(({ target }) => JSON.stringify(target.target)));
  const missing = DRIVABLE.filter(({ id }) => !met.some((name) => name.includes(`"${id}"`)));
  expect(missing.map(({ id }) => id)).toEqual([]);
  expect(DEVICES).toHaveLength(new Set(DRIVABLE.map(({ device }) => device)).size);
});
