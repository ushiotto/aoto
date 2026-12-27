import { expect, test, vi } from "vitest";
import { createLine, joined, type Fate } from "./line";

const never = () => {};

/** 終わりを、テストが決める操作。 */
function held() {
  let finish: (fate: Fate) => void = never;
  const work = vi.fn<() => Promise<Fate>>(
    () =>
      new Promise((resolve) => {
        finish = resolve;
      }),
  );
  return {
    work,
    finish: (fate: Fate) => {
      finish(fate);
    },
  };
}

test("each act starts when the one before it is over, and one that throws does not stop the next", async () => {
  const line = createLine();
  const [first, second] = [held(), held()];
  const failed = vi.fn<(error: unknown) => void>();
  line.act(first.work, never);
  line.act(() => Promise.reject(new Error("broken")), failed);
  line.act(second.work, never);
  await vi.waitFor(() => {
    expect(first.work).toHaveBeenCalled();
  });
  expect(line.pending()).toBe(3);
  expect(second.work).not.toHaveBeenCalled();
  first.finish("done");
  await vi.waitFor(() => {
    expect(second.work).toHaveBeenCalled();
  });
  expect(String(failed.mock.lastCall?.[0])).toContain("broken");
  expect(line.pending()).toBe(1);
});

test("waiting ends when no act is left, with what became of each; reading is not counted", async () => {
  const line = createLine();
  const [first, second] = [held(), held()];
  expect(await line.idle()).toEqual({ done: 0, refused: 0, unknown: 0, unsent: 0 });
  line.act(first.work, never);
  line.act(second.work, never);
  line.act(() => Promise.reject(new Error("broken")), never);
  line.read(() => new Promise(never));
  expect(line.pending()).toBe(3);
  const over = line.idle();
  await vi.waitFor(() => {
    expect(first.work).toHaveBeenCalled();
  });
  first.finish("unsent");
  await vi.waitFor(() => {
    expect(second.work).toHaveBeenCalled();
  });
  second.finish("done");
  expect(await over).toEqual({ done: 1, refused: 1, unknown: 0, unsent: 1 });
  expect(line.pending()).toBe(0);
});

test("the row of requests and the row of acts are counted and waited for as one", async () => {
  const both = joined(
    {
      pending: () => ({ unanswered: 1, queued: 2 }),
      idle: () => Promise.resolve({ done: 1, refused: 2, unknown: 3, unsent: 4 }),
    },
    { pending: () => 3, idle: () => Promise.resolve({ done: 10, refused: 20, unknown: 30, unsent: 40 }) },
  );
  expect(both.pending()).toEqual({ unanswered: 1, queued: 5 });
  expect(await both.idle()).toEqual({ done: 11, refused: 22, unknown: 33, unsent: 44 });
});
