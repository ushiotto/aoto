// 線が動かしている EQ: 曲線とハンドルは、いま鳴っている値のところにある。ホイールも、そこから始まる。
import { act, fireEvent } from "@testing-library/react";
import { beforeEach, expect, test, vi } from "vitest";
import { DOC, external } from "./appHarness";
import { down, handleOf, move, settled, turnsSent, up } from "./chainHarness";
import { eqDevice } from "./deviceFixtures";
import { playhead, slotState } from "./fixtures";
import { tellMoving } from "./movingScreens";

vi.mock(import("../api"));

const { id } = eqDevice();
const at = (param: "eq_bell1_hz" | "eq_bell1_q") => ({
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
