// 広い窓で、見つけた音を、並んだデバイスチェーンの音源へ直に運ぶ。離す前に何が起きるかが見え、送るのは、ボタンと同じ依頼 1 つだけ。
import { fireEvent } from "@testing-library/react";
import { beforeEach, expect, test, vi } from "vitest";
import { answering, serve } from "./appHarness";
import { settled } from "./chainHarness";
import { project, view } from "./fixtures";
import { foundBut } from "./foundScene";
import { changed, point } from "./moveHarness";
import { samplerDevice } from "./samplerFixture";
import { carryOver, imports, inChain, KIT, openBoth, panes, press, source, WAVES, WIDE_SONG } from "./wideScene";

vi.mock(import("../api"));

const told = () => document.querySelector(".found-sound p.error")?.textContent;

beforeEach(() => {
  serve(view({ project: WIDE_SONG }));
});

test.each([
  ["Kit", "サンプラー ← Snare.wav", { type: "sampler", track: { id: 10 } }],
  ["Waves", "ウェーブテーブル ← Snare.wav", { type: "table", track: { id: 11 } }],
])("a sound dropped on the open source of %s is one import, as by the button", async (name, label, into) => {
  await openBoth(name);
  const inside = inChain(".source-place > *");
  const letGo = carryOver(inside);
  expect(source()?.classList.contains("landing")).toBe(true);
  expect(source()?.textContent).toContain(label);
  expect(imports(), "運んでいるあいだは、何も送らない").toEqual([]);
  letGo();
  await settled();
  expect(imports()).toEqual([into]);
  expect(document.querySelector(".landing")).toBeNull();
});

test("a sound dropped on a pad of the chain is one import", async () => {
  await openBoth("Drums");
  const cell = inChain(".pad-cell:not(.empty)");
  const letGo = carryOver(cell);
  expect(cell?.classList.contains("landing")).toBe(true);
  letGo();
  await settled();
  expect(imports()).toEqual([{ type: "pad", track: { id: 13 }, pad: { id: 1 } }]);
});

test("beside the source, after Escape, and where nothing was shown, nothing is sent", async () => {
  await openBoth();
  carryOver(inChain(".chain-head"))();
  await settled();
  const stopped = carryOver(source());
  fireEvent.keyDown(document.body, { key: "Escape" });
  expect(source()?.classList.contains("landing")).toBe(false);
  expect(panes(), "やめるのは、運ぶことだけ").toHaveLength(2);
  stopped();
  await settled();
  const elsewhere = carryOver(null);
  point(source());
  elsewhere();
  await settled();
  expect(imports()).toEqual([]);
});

test("a source that stops taking sounds while one is over it ends the drag", async () => {
  await openBoth();
  const letGo = carryOver(source());
  const saw = { ...KIT, devices: [samplerDevice(null, { instrument: "saw" })] };
  changed(1, { project: project({ tracks: [saw, WAVES] }) });
  expect(document.querySelector(".carrying, .landing")).toBeNull();
  // 戻っても、続きにはならない。
  changed(2, { project: WIDE_SONG });
  letGo();
  await settled();
  expect(imports()).toEqual([]);
});

test("until the import before it has ended, the source says why it takes nothing", async () => {
  await openBoth();
  answering(foundBut("asset_import", { started: "00000000000000a1.9" }));
  carryOver(source())();
  await settled();
  expect(imports()).toHaveLength(1);
  const letGo = carryOver(source());
  expect(source()?.classList.contains("refused")).toBe(true);
  expect(source()?.textContent).toContain("前の取り込みが終わるのを待っています");
  letGo();
  await settled();
  expect(imports()).toHaveLength(1);
});

test("a refusal by the app reads the same after a drop as after the button", async () => {
  await openBoth();
  const refused = { kind: "rejected", message: "the sampler has changed" } as const;
  answering(foundBut("asset_import", refused));
  carryOver(source())();
  await settled();
  const byHand = told();
  expect(byHand).toBeTruthy();
  await press("取り込むだけ");
  expect(told()).toBe(byHand);
});
