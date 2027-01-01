// ラックを直す: 作る・ほどく・消す、チェーンを足す・消す・名前・音量・ミュート。できないときのわけと、終わったあとのフォーカス。
import { act, fireEvent, screen } from "@testing-library/react";
import { expect, test, vi } from "vitest";
import { external, requests, sent } from "./appHarness";
import { CHAIN, dial, down, move, panel, press, settled, up } from "./chainHarness";
import { chainOfRack, rackOf } from "./rackFixtures";
import { NEW_CHAIN } from "./rackRole";
import { openRacks, songWith } from "./rackScene";

vi.mock(import("../api"));

const [, drive = 0, crush = 0, , , eq = 0] = CHAIN.map(({ id }) => id);
const ONE = rackOf(70, chainOfRack(71, [drive, crush], { name: "Clean" }));
const TWO = rackOf(70, ...ONE.chains, chainOfRack(72, [eq], { name: "Dirt" }));
const button = (name: string) => panel().getByRole("button", { name });
const why = (name: string) => button(name).getAttribute("aria-description");
const row = (chain: number) => document.querySelector(`[data-rack-chain="${chain}"]`);
const at = { track: { id: 10 }, rack: { id: 70 } };
const knob = () => dial("Bass ラック 1 チェーン 1 Clean の音量");
const commands = () => requests().filter(({ op }) => op === "dispatch");

test("an opened effect becomes a rack, and the focus stays on it", async () => {
  await openRacks([]);
  press("Bass 2 Drive");
  press("Bass 2 Drive をラックにする");
  await settled();
  expect(sent()).toEqual({ type: "rack_group", track: { id: 10 }, first: { id: drive }, last: { id: drive } });
  expect(row(NEW_CHAIN)?.getAttribute("aria-expanded")).toBe("true");
  expect(document.activeElement).toBe(button("Bass 2 Drive"));
  // ラックの中では、もう出ない。
  expect(panel().queryByRole("button", { name: "Bass 2 Drive をラックにする" })).toBeNull();
  press("Bass 1 Source");
  expect(panel().queryByRole("button", { name: "Bass 1 Source をラックにする" })).toBeNull();
});

test("a rack is taken apart in place; where that changes the sound, the button says why and sends nothing", async () => {
  await openRacks([TWO]);
  expect(why("Bass ラック 1 をほどく")).toMatch(/2 本.*先に/u);
  expect(button("Bass ラック 1 をほどく").title).toBe(why("Bass ラック 1 をほどく"));
  button("Bass ラック 1 をほどく").focus();
  expect(document.activeElement).toBe(button("Bass ラック 1 をほどく"));
  press("Bass ラック 1 をほどく");
  await settled();
  expect(commands()).toEqual([]);
  act(() => {
    external({ project: songWith([ONE]), revision: 9 }, { op: "show" });
  });
  expect(why("Bass ラック 1 をほどく")).toBeNull();
  press("Bass ラック 1 をほどく");
  await settled();
  expect(sent()).toEqual({ type: "rack_ungroup", ...at });
  expect(row(71)).toBeNull();
  expect(document.activeElement).toBe(button("Bass 2 Drive"));
});

test("a rack goes with its devices, after a question; no brings the focus back, yes takes it to the next row", async () => {
  await openRacks([ONE]);
  press("Bass ラック 1 を消す");
  expect(panel().getByText("Remove Rack 1 (2 devices)?")).toBeDefined();
  press("No");
  expect(document.activeElement).toBe(button("Bass ラック 1 を消す"));
  expect(commands()).toEqual([]);
  press("Bass ラック 1 を消す");
  press("Yes");
  await settled();
  expect(sent()).toEqual({ type: "rack_remove", ...at });
  expect(document.activeElement).toBe(button("Bass 2 Filter"));
});

test("an added chain is muted, opens, and has the focus; the fifth is refused", async () => {
  await openRacks([TWO]);
  press("Bass ラック 1 にチェーンを足す");
  await settled();
  expect(sent()).toEqual({ type: "rack_chain_add", ...at, name: null });
  const added = row(NEW_CHAIN + 2);
  expect(added?.getAttribute("aria-expanded")).toBe("true");
  expect(document.activeElement).toBe(added);
  expect(panel().getByText(/ミュートを外すと/u)).toBeDefined();
  press("Bass ラック 1 にチェーンを足す");
  await settled();
  expect(why("Bass ラック 1 にチェーンを足す")).toMatch(/4 本まで/u);
  const before = commands().length;
  press("Bass ラック 1 にチェーンを足す");
  await settled();
  expect(commands()).toHaveLength(before);
});

test("a chain with devices asks before it goes, an empty one does not, and the last one says what to do instead", async () => {
  await openRacks([rackOf(70, ...TWO.chains, chainOfRack(73, []))]);
  press("Bass ラック 1 チェーン 3 (名前なし)");
  press("Bass ラック 1 チェーン 3 (名前なし) を消す");
  await settled();
  expect(sent()).toEqual({ type: "rack_chain_remove", ...at, chain: { id: 73 } });
  expect(document.activeElement).toBe(row(72));
  press("Bass ラック 1 チェーン 2 Dirt");
  press("Bass ラック 1 チェーン 2 Dirt を消す");
  expect(panel().getByText("Remove chain 2 (1 device)?")).toBeDefined();
  press("No");
  expect(document.activeElement).toBe(button("Bass ラック 1 チェーン 2 Dirt を消す"));
  press("Bass ラック 1 チェーン 2 Dirt を消す");
  press("Yes");
  await settled();
  expect(sent()).toMatchObject({ type: "rack_chain_remove", chain: { id: 72 } });
  expect(document.activeElement).toBe(row(71));
  expect(why("Bass ラック 1 チェーン 1 Clean を消す")).toMatch(/最後の 1 本/u);
});

const muted = (on: boolean) => ({
  command: { type: "rack_chain_set_mute", ...at, chain: { id: 72 }, muted: on },
});
test("mute is on every row, opens nothing, and two presses return to the start", async () => {
  await openRacks([TWO]);
  const muting = "Bass ラック 1 チェーン 2 Dirt をミュートする";
  press(muting);
  press(muting);
  await settled();
  expect(commands()).toMatchObject([muted(true), muted(false)]);
  expect(row(72)?.getAttribute("aria-expanded")).toBe("false");
  press(muting);
  await settled();
  expect(button(muting).getAttribute("aria-pressed")).toBe("true");
});

const passed = (bypassed: boolean) => ({ command: { type: "rack_set_bypass", ...at, bypassed } });
test("a whole rack is bypassed from its head, and two presses return to the start", async () => {
  await openRacks([ONE]);
  const passing = "Bass ラック 1 をバイパスする";
  expect(button(passing).getAttribute("aria-pressed")).toBe("false");
  press(passing);
  press(passing);
  await settled();
  expect(commands()).toMatchObject([passed(true), passed(false)]);
  press(passing);
  await settled();
  expect(button(passing).getAttribute("aria-pressed")).toBe("true");
  expect(button(passing).closest(".rack")?.classList.contains("bypassed")).toBe(true);
  expect(why("Bass ラック 1 をほどく")).toMatch(/バイパスを外して/u);
});

test("a name is typed in the place of the row, and the focus returns to its button", async () => {
  const user = await openRacks([TWO]);
  await user.click(button("Bass ラック 1 チェーン 1 Clean の名前を変える"));
  const field = screen.getByRole("textbox", { name: "Bass ラック 1 チェーン 1 Clean の新しい名前" });
  expect(document.activeElement).toBe(field);
  await user.clear(field);
  await user.type(field, "Low{Enter}");
  await settled();
  expect(sent()).toEqual({ type: "rack_chain_rename", ...at, chain: { id: 71 }, name: "Low" });
  expect(document.activeElement).toBe(button("Bass ラック 1 チェーン 1 Low の名前を変える"));
});

test("the gain is dragged, stepped and reset like every other knob", async () => {
  await openRacks([TWO]);
  down(knob(), 100);
  move(knob(), 80);
  up(knob(), 80);
  await settled();
  expect(sent()).toMatchObject({ type: "rack_chain_set_gain", ...at, chain: { id: 71 } });
  expect(Number(knob().getAttribute("aria-valuenow"))).toBeLessThan(0);
  knob().focus();
  fireEvent.keyDown(knob(), { key: "Delete" });
  await settled();
  expect(sent()).toMatchObject({ gain_db: 0 });
  fireEvent.keyDown(knob(), { key: "ArrowUp" });
  await settled();
  expect(sent()).toMatchObject({ gain_db: 1 });
  // チェーンの道具の上の ⌘↑ は、デバイスを動かさない。
  const before = commands().length;
  fireEvent.keyDown(knob(), { key: "ArrowUp", metaKey: true });
  await settled();
  expect(commands()).toHaveLength(before);
});
