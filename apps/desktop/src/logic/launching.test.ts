import { expect, test, vi } from "vitest";
import { view } from "../test/fixtures";
import { launched } from "./launching";
import type { Delivery } from "./outbox";

const PASSED: Delivery = { sent: true, request: { op: "show" }, outcome: { ok: true, view: view() }, dropped: 0 };
const REFUSED: Delivery = {
  sent: true,
  request: { op: "show" },
  outcome: { ok: false, refusal: { kind: "rejected", message: "no" } },
  dropped: 0,
};
const listen = () => {
  const heard: string[] = [];
  const tell = (what: string) => () => {
    heard.push(what);
  };
  return { heard, told: { begun: tell("begun"), refused: tell("refused"), ended: tell("ended") } };
};

test("a refusal before the job begins is told as one, and one after it as the end", async () => {
  const { heard, told } = listen();
  await launched(() => Promise.resolve(REFUSED), told);
  await launched(() => Promise.resolve({ sent: false }), told);
  expect(heard.splice(0)).toEqual(["refused", "refused"]);
  await launched((begun) => {
    begun();
    return Promise.resolve(REFUSED);
  }, told);
  await vi.waitFor(() => {
    expect(heard).toEqual(["begun", "ended"]);
  });
});

test("what passes without a job has begun and ended, and the caller waits only for the beginning", async () => {
  const { heard, told } = listen();
  await launched(() => Promise.resolve(PASSED), told);
  expect(heard.splice(0)).toEqual(["begun", "ended"]);
  await launched((begun) => {
    begun();
    return new Promise(() => {});
  }, told);
  expect(heard).toEqual(["begun"]);
});

test("what could not be sent at all fails, so that nobody waits for ever", async () => {
  const { heard, told } = listen();
  await expect(launched(() => Promise.reject(new Error("no app")), told)).rejects.toThrow("no app");
  expect(heard).toEqual([]);
});
