// 閉じる途中の保存が長びく・前の保存がまだ書いている (答えないディスク)。
import { expect, test } from "vitest";
import { closeScene as scene, refused, tick } from "../test/closeHarness";
import { view } from "../test/fixtures";
import type { Outcome } from "./refusal";
import { LATE_SAVE_MS, LOOK_AGAIN_MS } from "./closeWait";

const PATH = "/drive/song.aoto";
const DIRTY = view({ path: PATH, dirty: true, revision: 3 });
const SAVING = { ...DIRTY, saving: { job: "a.1", path: PATH } };
const RUNNING: Outcome = {
  ok: false,
  refusal: { kind: "rejected", message: "running", app: { name: "save_running", of: { path: PATH } } },
};

/** 窓を閉じようとして、「保存」を選んだところ。 */
async function saving(answers: Outcome[] = []) {
  const own = scene(DIRTY);
  own.closer.request();
  await tick();
  own.answers.push(...answers);
  const deliver = own.holdAnswers();
  own.closer.choose("save");
  await tick();
  return { ...own, deliver, ops: () => own.sent.map(({ op }) => op) };
}

test("a save that takes long can be left: the window stays open, and the end of the save does not close it", async () => {
  const { closer, ring, deliver, ops, last } = await saving();
  closer.choose("cancel");
  expect(last()).toEqual({ phase: "working", doing: "saving" });
  ring(LATE_SAVE_MS);
  expect(last()).toEqual({ phase: "working", doing: "saving", late: true });
  closer.choose("save");
  closer.choose("discard");
  closer.choose("cancel");
  expect(last()).toEqual({ phase: "idle" });
  deliver();
  await tick();
  expect(ops()).toEqual(["save"]);
  expect(last()).toEqual({ phase: "idle" });
});

test("once the save is over, nothing calls it late, whatever comes next", async () => {
  const { ring, deliver, last } = await saving();
  deliver();
  await tick();
  ring(LATE_SAVE_MS);
  expect(last()).toEqual({ phase: "closed" });
});

test("a save that ends late still closes the window, and nothing is late afterwards", async () => {
  const { ring, deliver, ops, last, timers } = await saving();
  ring(LATE_SAVE_MS);
  deliver();
  await tick();
  expect(ops()).toEqual(["save", "quit"]);
  expect(last()).toEqual({ phase: "closed" });
  expect(timers.filter(({ ms }) => ms === LATE_SAVE_MS).filter(({ cancelled }) => !cancelled)).toEqual([]);
});

test("while an earlier save is being written, closing waits for it and then saves only what is left", async () => {
  const { app, ring, deliver, ops, last } = await saving([RUNNING]);
  deliver();
  await tick();
  app.view = SAVING;
  ring(LOOK_AGAIN_MS);
  await tick();
  ring(LOOK_AGAIN_MS);
  await tick();
  expect(ops()).toEqual(["save"]);
  app.view = DIRTY;
  ring(LOOK_AGAIN_MS);
  await tick();
  expect(ops()).toEqual(["save", "save", "quit"]);
  expect(last()).toEqual({ phase: "closed" });
});

test("when the earlier save held everything, closing does not save again", async () => {
  const { app, ring, deliver, ops, last } = await saving([RUNNING]);
  deliver();
  await tick();
  app.view = { ...DIRTY, dirty: false };
  ring(LOOK_AGAIN_MS);
  await tick();
  expect(ops()).toEqual(["save", "quit"]);
  expect(last()).toEqual({ phase: "closed" });
});

test("waiting for the earlier save can be given up, and then nothing more is sent", async () => {
  const { closer, app, ring, deliver, ops, last } = await saving([RUNNING]);
  deliver();
  await tick();
  ring(LATE_SAVE_MS);
  closer.choose("cancel");
  app.view = DIRTY;
  ring(LOOK_AGAIN_MS);
  await tick();
  expect(ops()).toEqual(["save"]);
  expect(last()).toEqual({ phase: "idle" });
});

test.each([null, view({ document: "00000000000000d2.9", dirty: true })])(
  "another project, or none that can be read, is not saved in place of the one that was asked about",
  async (other) => {
    const { app, ring, deliver, ops, last } = await saving([RUNNING]);
    deliver();
    await tick();
    app.view = other;
    ring(LOOK_AGAIN_MS);
    await tick();
    expect(ops()).toEqual(["save"]);
    expect(last()?.phase).toBe("aborted");
  },
);

test("another refusal is not waited for", async () => {
  const { deliver, last, ops } = await saving([refused("rejected", "disk full")]);
  deliver();
  await tick();
  expect(ops()).toEqual(["save"]);
  expect(last()).toEqual({ phase: "aborted", reason: "保存できませんでした: disk full" });
});
