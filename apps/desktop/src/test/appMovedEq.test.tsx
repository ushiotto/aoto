// 線が動かしている EQ: 曲線とハンドルは、いま鳴っている値のところにある。ホイールも、そこから始まる。
import { act, fireEvent, screen } from "@testing-library/react";
import { beforeEach, expect, test, vi } from "vitest";
import { DOC, external } from "./appHarness";
import { down, handleOf, move, settled, turnsSent, up } from "./chainHarness";
import { eqDevice } from "./deviceFixtures";
import { playhead, slotState } from "./fixtures";
import { tellMoving } from "./movingScreens";
import { key } from "./pressHarness";

vi.mock(import("../api"));

const { id } = eqDevice();
const at = (param: "eq_bell1_hz" | "eq_bell1_db" | "eq_bell1_q") => ({
  track: 10,
  target: { type: "device_param", device: id, param } as const,
});
const curve = () => document.querySelector(".eq-curve")?.getAttribute("d");
const told = (hz: number, q: number, whole = true) =>
  tellMoving({
    document: DOC,
    list: 1,
    ...(whole && { targets: [at("eq_bell1_hz"), at("eq_bell1_q")] }),
    values: [hz, q],
  });
async function opened() {
  const { handle } = await handleOf("Bell 1");
  act(() => {
    external({ playhead: playhead({ rolling: true, slots: [slotState(10, 50, "playing")] }) }, { op: "show" });
  });
  return handle;
}
beforeEach(() => {
  vi.clearAllMocks();
});

test("the curve and its handle stand where the line has them, and are said once", async () => {
  const handle = await opened();
  const [still, left] = [curve(), handle.style.left];
  await told(5000, 2);
  expect(curve()).not.toBe(still);
  expect(handle.style.left).not.toBe(left);
  expect(handle.getAttribute("aria-valuenow")).toBe("5000");
  act(() => {
    handle.focus();
  });
  await told(6000, 2, false);
  expect(handle.getAttribute("aria-valuenow")).toBe("5000");
});

test("the wheel turns the Q from the value that is heard", async () => {
  const handle = await opened();
  await told(5000, 2);
  fireEvent.wheel(handle, { deltaY: -100 });
  await settled();
  expect(turnsSent().map(({ values }) => values)).toEqual(["eq_bell1_q=2.24"]);
});

test("a handle in the hand stays with the hand, and a key says the new value", async () => {
  const handle = await opened();
  await told(5000, 2);
  act(() => {
    handle.focus();
  });
  down(handle, 100, 50);
  move(handle, 110, 50);
  const held = handle.style.left;
  await told(9000, 2, false);
  expect(handle.style.left).toBe(held);
  up(handle, 110, 50);
  // 手が持った値は、知らせから消える。
  await tellMoving({ document: DOC, list: 1, values: [null, null] });
  const said = handle.getAttribute("aria-valuenow");
  expect(said).not.toBe("5000");
});

// 横が周波数、縦がゲイン。線があるのは、片方だけ。
const oneLine = (param: "eq_bell1_hz" | "eq_bell1_db", value: number) =>
  tellMoving({ document: DOC, list: 1, targets: [at(param)], values: [value] });
/** 送った書き換えの、パラメータの名前。 */
const named = () => turnsSent().map(({ values }) => values.replaceAll(/=\S+/gu, ""));

test.each([
  { lined: "eq_bell1_db", value: 7.5, arrow: "ArrowRight", sent: "eq_bell1_hz" },
  { lined: "eq_bell1_hz", value: 5000, arrow: "ArrowUp", sent: "eq_bell1_db" },
] as const)("$arrow leaves $lined, that a line moves, with its line", async ({ lined, value, arrow, sent }) => {
  const handle = await opened();
  await oneLine(lined, value);
  act(() => {
    handle.focus();
  });
  key(arrow);
  await settled();
  expect(named()).toEqual([sent]);
});

test("a drag holds both, and the one with a line keeps the value that is heard", async () => {
  const handle = await opened();
  await oneLine("eq_bell1_db", 7.5);
  down(handle, 100, 50);
  move(handle, 110, 50);
  await settled();
  up(handle, 110, 50);
  expect(named()).toEqual(["eq_bell1_hz eq_bell1_db"]);
  expect(turnsSent()[0]?.values).toContain("eq_bell1_db=7.5");
});

test("a band that a line switches off leaves the curve, and its button turns it on again", async () => {
  await opened();
  const still = curve();
  const button = screen.getByRole("button", { name: "Bass 6 EQ Bell 1" });
  const target = { type: "device_param", device: id, param: "eq_bell1" } as const;
  expect(button.getAttribute("aria-pressed")).toBe("true");
  await tellMoving({ document: DOC, list: 1, targets: [{ track: 10, target }], values: ["disabled"] });
  expect(curve()).not.toBe(still);
  expect(button.getAttribute("aria-pressed")).toBe("false");
  expect(button.title).toContain("しまってある値は 入。");
  fireEvent.click(button);
  await settled();
  expect(turnsSent().map(({ values }) => values)).toEqual(["eq_bell1=enabled"]);
});
