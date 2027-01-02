import { expect, test, vi } from "vitest";
import { project } from "../test/fixtures";
import type { SentCommand } from "./action";
import { answeredTo, besides, noticing } from "./operating";
import type { Delivery } from "./outbox";
import { UNDO } from "./trackCommands";

const unsent: Delivery = { sent: false };

test("the one who asked hears the end after the window", () => {
  const order: string[] = [];
  const action = {
    alone: UNDO,
    asked: () => order.push("asked"),
    refused: (sent: boolean) => order.push(`refused ${String(sent)}`),
  };
  const show = answeredTo(action, () => {
    order.push("shown");
  });
  expect(order).toEqual(["asked"]);
  show(unsent);
  expect(order).toEqual(["asked", "shown", "refused false"]);
});

test("a confirmed action is told only when what was confirmed had changed", () => {
  const changed = vi.fn<() => void>();
  const shown = vi.fn<(delivery: Delivery) => void>();
  const notice = noticing({ confirmed: UNDO, changed }, shown);
  expect(notice.checked("request")).toBe("request");
  notice.settle(unsent);
  expect([shown.mock.calls.length, changed.mock.calls.length]).toEqual([1, 0]);
  expect(notice.checked(null)).toBeNull();
  notice.settle(unsent);
  expect([shown.mock.calls.length, changed.mock.calls.length]).toEqual([2, 1]);
});

test("the values of knobs are left out of the other commands", () => {
  const song = project();
  const turn: SentCommand = {
    type: "device_set_param",
    track: { id: 10 },
    device: { id: 1002 },
    param: "drive_db",
    value: 3,
  };
  expect(besides([turn], song)).toEqual([]);
  expect(besides([UNDO], song)).toEqual([UNDO]);
});
