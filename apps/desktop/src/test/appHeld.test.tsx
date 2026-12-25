// まだ答えの届いていない値: どのつまみ・ハンドル・既定値に戻す操作も、同じ 1 か所の値から始まり、同じ値を出す。
import { act, fireEvent } from "@testing-library/react";
import { expect, test, vi } from "vitest";
import { answering, external, requests } from "./appHarness";
import {
  CHAIN,
  dial,
  down,
  handleOf,
  hold,
  move,
  openChain,
  press,
  refusingValues,
  settled,
  spoken,
  turnsSent,
  up,
} from "./chainHarness";
import { saturatorDevice } from "./deviceFixtures";
import { project, track } from "./fixtures";
import { releasePointerCapture } from "./pointerCapture";

vi.mock(import("../api"));

const DRIVE = "Bass 7 Saturator Drive";
const OUTPUT = "Bass 7 Saturator Output";
const GAIN = "Bass 6 EQ Bell 1 gain";

const openSaturator = async () => {
  const user = await openChain();
  press("Bass 7 Saturator");
  return user;
};
const values = () => turnsSent().map((turn) => turn.values);
/** CLI が、サチュレーターの Drive を `db` にした。 */
const elsewhere = (db: number, revision: number) => {
  const devices = [...CHAIN.slice(0, 6), saturatorDevice({ sat_drive_db: db })];
  act(() => {
    external({ project: project({ tracks: [track({ devices })] }), revision }, { op: "show" });
  });
};

test("a gain that is still waiting for its answer survives a drag of the handle along the frequency", async () => {
  const { handle } = await handleOf("Bell 1");
  const deliver = hold();
  const gain = dial(GAIN);
  down(gain, 100);
  move(gain, 150);
  up(gain, 150);
  expect(spoken(GAIN)).toBe("12 dB");
  down(handle, 140, 36);
  move(handle, 240, 36);
  expect(spoken(GAIN)).toBe("12 dB");
  await deliver();
  up(handle, 240, 36);
  await settled();
  expect(values()).toEqual(["eq_bell1_db=12", "eq_bell1_hz=5000 eq_bell1_db=12"]);
  expect(spoken(GAIN)).toBe("12 dB");
});

test("a dial keeps its waiting value while another dial is dragged", async () => {
  await openSaturator();
  const deliver = hold();
  down(dial(DRIVE), 100);
  move(dial(DRIVE), 150);
  up(dial(DRIVE), 150);
  down(dial(OUTPUT), 100);
  move(dial(OUTPUT), 110);
  expect(spoken(DRIVE)).toBe("12 dB");
  await deliver();
  up(dial(OUTPUT), 110);
  await settled();
  expect(spoken(DRIVE)).toBe("12 dB");
});

test("a key steps from the waiting value on the screen, not from the app's older one", async () => {
  const user = await openSaturator();
  const deliver = hold();
  down(dial(DRIVE), 100);
  move(dial(DRIVE), 150);
  up(dial(DRIVE), 150);
  dial(DRIVE).focus();
  await user.keyboard("{ArrowUp}");
  expect(spoken(DRIVE)).toBe("13 dB");
  await deliver();
  await settled();
  expect(values()).toEqual(["sat_drive_db=12", "sat_drive_db=13"]);
});

test("a change from elsewhere ends the drag even when it returns to a value the drag has already passed", async () => {
  await openSaturator();
  const target = dial(DRIVE);
  down(target, 100);
  move(target, 110);
  await settled();
  expect(spoken(DRIVE)).toBe("2.4 dB");
  elsewhere(0, 9);
  expect(spoken(DRIVE)).toBe("0 dB");
  move(target, 150);
  up(target, 150);
  await settled();
  expect(values()).toEqual(["sat_drive_db=2.4"]);
  expect(spoken(DRIVE)).toBe("0 dB");
});

test("a change from elsewhere that overtakes the pending answer is not overwritten", async () => {
  await openSaturator();
  const target = dial(DRIVE);
  const deliver = hold();
  down(target, 100);
  move(target, 110);
  elsewhere(0, 9);
  move(target, 150);
  up(target, 150);
  await deliver();
  await settled();
  expect(values()).toEqual(["sat_drive_db=2.4"]);
  expect(spoken(DRIVE)).toBe("0 dB");
});

test("delete on an EQ handle is one batch: one request, one gesture", async () => {
  const { user, handle } = await handleOf("Bell 1");
  down(handle, 140, 60);
  move(handle, 240, 36);
  up(handle, 240, 36);
  await settled();
  handle.focus();
  await user.keyboard("{Delete}");
  await settled();
  expect(values()).toEqual(["eq_bell1_hz=5000 eq_bell1_db=12", "eq_bell1_hz=500 eq_bell1_db=0"]);
  expect(requests().map((request) => request.op)).toEqual(["batch", "batch"]);
});

test("after a refusal the rest of the same drag is not sent, and another operation still is", async () => {
  await openSaturator();
  answering(refusingValues);
  const target = dial(DRIVE);
  const deliver = hold();
  down(target, 100);
  move(target, 110);
  move(target, 150);
  press("Bass 7 Saturator をバイパスする");
  await deliver();
  await settled();
  expect(values()).toEqual(["sat_drive_db=2.4"]);
  expect(requests()).toHaveLength(2);
  expect(requests().at(-1)).toMatchObject({ command: { type: "device_set_bypass" } });
  expect(spoken(DRIVE)).toBe("0 dB");
});

test("when the window goes to the back the dial is let go, and moves after coming back send nothing", async () => {
  await openSaturator();
  const target = dial(DRIVE);
  down(target, 100);
  move(target, 110);
  await settled();
  releasePointerCapture.mockClear();
  fireEvent.blur(window);
  expect(releasePointerCapture).toHaveBeenCalled();
  move(target, 150);
  await settled();
  expect(values()).toEqual(["sat_drive_db=2.4"]);
  expect(spoken(DRIVE)).toBe("2.4 dB");
});

test("a step past the top of a value that is still waiting is not sent later from the app's older value", async () => {
  const user = await openSaturator();
  answering(refusingValues);
  const deliver = hold();
  down(dial(DRIVE), 100);
  move(dial(DRIVE), 600);
  up(dial(DRIVE), 600);
  expect(spoken(DRIVE)).toBe("48 dB");
  dial(DRIVE).focus();
  await user.keyboard("{ArrowUp}");
  await deliver();
  await settled();
  expect(values()).toEqual(["sat_drive_db=48"]);
  expect(spoken(DRIVE)).toBe("0 dB");
});
