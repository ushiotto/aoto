// ラックのチェーンを複製する: 写しが開き、ミュート中で、フォーカスがそこに行く。もとに残ったもののことわり。
import { act } from "@testing-library/react";
import { expect, test, vi } from "vitest";
import { external, requests, sent } from "./appHarness";
import { CHAIN, panel, press, settled } from "./chainHarness";
import { chainOfRack, rackOf } from "./rackFixtures";
import { COPIED, NEW_CHAIN } from "./rackRole";
import { openRacks, songWith } from "./rackScene";

vi.mock(import("../api"));

const [, drive = 0, crush = 0, , , eq = 0] = CHAIN.map(({ id }) => id);
const TWO = rackOf(
  70,
  chainOfRack(71, [drive, crush], { name: "Clean" }),
  chainOfRack(72, [eq], { name: "Dirt", gain_db: -6 }),
);
const row = (chain: number) => document.querySelector(`[data-rack-chain="${chain}"]`);
const button = (name: string) => panel().getByRole("button", { name });
const COPY = "Bass ラック 1 チェーン 1 Clean を複製する";

test("a copy goes right below its chain, muted, opens and has the focus; a full rack says why not", async () => {
  await openRacks([TWO]);
  press(COPY);
  await settled();
  expect(sent()).toEqual({
    type: "rack_chain_duplicate",
    track: { id: 10 },
    rack: { id: 70 },
    chain: { id: 71 },
  });
  const copy = row(NEW_CHAIN + 2);
  expect(document.activeElement).toBe(copy);
  expect(copy?.getAttribute("aria-expanded")).toBe("true");
  expect(row(71)?.getAttribute("aria-expanded")).toBe("false");
  const rows = document.querySelectorAll<HTMLElement>("[data-rack-chain]");
  const order = Array.from(rows, ({ dataset }) => dataset["rackChain"]);
  expect(order).toEqual(["71", String(NEW_CHAIN + 2), "72"]);
  expect(button("Bass ラック 1 チェーン 2 Clean をミュートする").getAttribute("aria-pressed")).toBe("true");
  expect(document.querySelectorAll(".rack-devices > li")).toHaveLength(2);

  press("Bass ラック 1 チェーン 2 Clean を複製する");
  await settled();
  expect(sent()).toMatchObject({ chain: { id: NEW_CHAIN + 2 } });
  const full = button("Bass ラック 1 チェーン 3 Clean を複製する");
  expect(full.getAttribute("aria-description")).toMatch(/4 本まで/u);
  const before = requests().length;
  press("Bass ラック 1 チェーン 3 Clean を複製する");
  await settled();
  expect(requests()).toHaveLength(before);
});

test("what stayed with the original is told in the copy until the next edit", async () => {
  await openRacks([TWO]);
  const copied = rackOf(70, ...TWO.chains, chainOfRack(73, [], { muted: true }));
  const stayed = { track: 10, rack: 70, chain: 73, envelopes: 1, lfo_targets: 2, mappings: 0 } as const;
  act(() => {
    external({ project: songWith([copied]), revision: 9, stayed_targets: [stayed] }, { op: "show" });
  });
  expect(panel().queryByText(/もとのチェーンに残したもの/u)).toBeNull();
  press("Bass ラック 1 チェーン 3 (名前なし)");
  expect(panel().getByRole("status").textContent).toBe("もとのチェーンに残したもの: エンベロープ 1、LFO 2");
  act(() => {
    external({ project: songWith([copied]), revision: 10, stayed_targets: [] }, { op: "show" });
  });
  expect(document.querySelector(".chain-stayed")).toBeNull();
});

test("a copied device is its own: what is done to it does not touch the original", async () => {
  await openRacks([TWO]);
  press(COPY);
  await settled();
  press("Bass 4 Drive をバイパスする");
  await settled();
  expect(sent()).toMatchObject({ type: "device_set_bypass", device: { id: drive + COPIED } });
});
