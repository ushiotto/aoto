// つまみのドラッグ: まとめて送る、遅れた答えで戻らない、1 回が Undo の 1 段、対象が無くなったら終わる。
import { act, fireEvent } from "@testing-library/react";
import { expect, test, vi } from "vitest";
import { answering, askToClose, external, requests } from "./appHarness";
import {
  CHAIN,
  chainApp,
  dial,
  down,
  hold,
  move,
  openChain,
  press,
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

/** サチュレーターを開いて、Drive のつまみを返す。端から端まで 200 px で 48 dB。 */
async function grabDrive() {
  const user = await openChain();
  press("Bass 7 Saturator");
  const target = dial(DRIVE);
  down(target, 100);
  return { user, target };
}
test("while an answer is pending only the newest value waits, and the whole drag is one gesture", async () => {
  const { target } = await grabDrive();
  const deliver = hold();
  for (const x of [110, 120, 130, 150]) move(target, x);
  expect(turnsSent().map((turn) => turn.values)).toEqual(["sat_drive_db=2.4"]);
  await deliver();
  await settled();
  expect(turnsSent().map((turn) => turn.values)).toEqual(["sat_drive_db=2.4", "sat_drive_db=12"]);
  move(target, 160);
  await settled();
  up(target, 160);
  await settled();
  expect(new Set(turnsSent().map((turn) => turn.gesture)).size).toBe(1);
  expect(spoken(DRIVE)).toBe("14.4 dB");
});

test("a late answer never moves the dial back, during the drag or after it", async () => {
  const { target } = await grabDrive();
  const deliver = hold();
  move(target, 110);
  move(target, 150);
  up(target, 150);
  // 離したあとも、最後の値の答えが届くまで、手元の値のまま。
  expect(spoken(DRIVE)).toBe("12 dB");
  await deliver();
  expect(spoken(DRIVE)).toBe("12 dB");
  await settled();
  expect(spoken(DRIVE)).toBe("12 dB");
  // 最後の答えのあとは、アプリの値を出す。
  act(() => {
    external({ project: project({ tracks: [track({ devices: [...CHAIN] })] }), revision: 50 }, { op: "show" });
  });
  expect(spoken(DRIVE)).toBe("0 dB");
});

test("two drags of the same dial are two undo steps", async () => {
  const { target } = await grabDrive();
  move(target, 110);
  up(target, 110);
  down(target, 110);
  move(target, 120);
  up(target, 120);
  await settled();
  const [first, second] = turnsSent();
  expect(turnsSent()).toHaveLength(2);
  expect(first?.gesture).not.toBe(second?.gesture);
  expect(second?.values).toBe("sat_drive_db=4.8");
});

test("when the device goes away the drag ends, the pointer is let go, and nothing more is sent", async () => {
  const { target } = await grabDrive();
  move(target, 110);
  await settled();
  releasePointerCapture.mockClear();
  act(() => {
    external({ project: project({ tracks: [track({ devices: CHAIN.slice(0, 6) })] }), revision: 9 }, { op: "show" });
  });
  expect(releasePointerCapture).toHaveBeenCalled();
  move(target, 150);
  up(target, 150);
  await settled();
  expect(turnsSent()).toHaveLength(1);
});

test("when someone else sets the same value the drag ends there, and does not fight", async () => {
  const { target } = await grabDrive();
  move(target, 110);
  await settled();
  const devices = [...CHAIN.slice(0, 6), saturatorDevice({ sat_drive_db: 30 })];
  act(() => {
    external({ project: project({ tracks: [track({ devices })] }), revision: 9 }, { op: "show" });
  });
  expect(spoken(DRIVE)).toBe("30 dB");
  move(target, 150);
  up(target, 150);
  await settled();
  expect(turnsSent()).toHaveLength(1);
});

test("a refusal ends the drag: the dial shows the app's value and nothing is sent again", async () => {
  const { target } = await grabDrive();
  answering({ kind: "rejected", message: "no" });
  move(target, 110);
  await settled();
  expect(spoken(DRIVE)).toBe("0 dB");
  answering(chainApp);
  move(target, 150);
  up(target, 150);
  await settled();
  expect(turnsSent()).toHaveLength(1);
});

test("Escape puts the value back, in the same undo step", async () => {
  const { user, target } = await grabDrive();
  move(target, 110);
  await settled();
  await user.keyboard("{Escape}");
  await settled();
  expect(turnsSent().map((turn) => turn.values)).toEqual(["sat_drive_db=2.4", "sat_drive_db=0"]);
  expect(new Set(turnsSent().map((turn) => turn.gesture)).size).toBe(1);
  move(target, 150);
  await settled();
  expect(turnsSent()).toHaveLength(2);
});

test("a dialog that appears ends the drag where it is", async () => {
  const { target } = await grabDrive();
  move(target, 110);
  await settled();
  act(() => {
    external({ dirty: true }, { op: "show" });
  });
  askToClose();
  await settled();
  move(target, 150);
  up(target, 150);
  await settled();
  expect(turnsSent().map((turn) => turn.values)).toEqual(["sat_drive_db=2.4"]);
});

test("saving in the middle of a drag starts another undo step, and the values keep their order", async () => {
  const { user, target } = await grabDrive();
  move(target, 110);
  await settled();
  await user.keyboard("{Meta>}s{/Meta}");
  move(target, 150);
  await settled();
  up(target, 150);
  await settled();
  expect(requests().map((request) => request.op)).toEqual(["dispatch", "save", "dispatch"]);
  const [before, after] = turnsSent();
  expect(before?.gesture).not.toBe(after?.gesture);
});

test("only the pointer that grabbed the dial moves it, and only the main button grabs it", async () => {
  const { target } = await grabDrive();
  fireEvent.pointerMove(target, { pointerId: 6, clientX: 150 });
  up(target, 100);
  down(target, 100, 0, { button: 2 });
  move(target, 150);
  await settled();
  expect(turnsSent()).toEqual([]);
});

test("shift moves a tenth as far", async () => {
  const { target } = await grabDrive();
  move(target, 120, 0, { shiftKey: true });
  move(target, 140, 0, { shiftKey: true });
  await settled();
  expect(turnsSent().at(-1)?.values).toBe("sat_drive_db=0.96");
});
