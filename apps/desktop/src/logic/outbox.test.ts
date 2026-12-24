import { expect, test, vi } from "vitest";
import { view } from "../test/fixtures";
import type { Request } from "../types";
import { createOutbox } from "./outbox";
import type { Outcome } from "./refusal";
import { dispatchRequest, type Believed } from "./request";

const DOC = "00000000000000a1.0";
const seen = (revision: number, document = DOC): Believed => ({ document, revision });
const ok = (revision: number, document = DOC): Outcome => ({ ok: true, view: view({ document, revision }) });
const refused = (kind: "stale" | "rejected"): Outcome => ({ ok: false, refusal: { kind, message: kind } });
const undo = (believed: Believed) => dispatchRequest({ type: "undo" }, believed);

/** 答えを、テストが決めた時に 1 つずつ返すアプリ。 */
function app() {
  const answers: ((outcome: Outcome) => void)[] = [];
  const execute = vi.fn<(request: Request) => Promise<Outcome>>(
    () =>
      new Promise((resolve) => {
        answers.push(resolve);
      }),
  );
  const answer = async (outcome: Outcome) => {
    await vi.waitFor(() => {
      expect(answers.length).toBeGreaterThan(0);
    });
    answers.shift()?.(outcome);
  };
  const expectations = () =>
    execute.mock.calls.map(([request]) => ("expected_revision" in request ? request.expected_revision : null));
  return { execute, answer, expectations };
}

test("a request sent while nothing is pending expects what the screen showed", async () => {
  const { execute, answer, expectations } = app();
  const outbox = createOutbox(execute);
  const first = outbox.send(seen(4), undo);
  await answer(ok(5));
  await expect(first).resolves.toMatchObject({ sent: true, outcome: { ok: true } });
  // 答えが返ったあとの操作は、そのとき画面に出ていたものを前提にする (外から 9 まで進んでいた)。
  const second = outbox.send(seen(9), undo);
  await answer(ok(10));
  await second;
  expect(expectations()).toEqual([4, 9]);
});

test("requests go out one at a time, each expecting what the one before it produced", async () => {
  const { execute, answer, expectations } = app();
  const outbox = createOutbox(execute);
  // 3 つとも、画面が revision 4 を描いているあいだに出した。
  const all = Promise.all([outbox.send(seen(4), undo), outbox.send(seen(4), undo), outbox.send(seen(4), undo)]);
  await answer(ok(5));
  expect(execute).toHaveBeenCalledTimes(1);
  // 通らなかった依頼は何も変えないので、次も同じ前提。
  await answer(refused("rejected"));
  await answer(ok(6));
  await all;
  expect(expectations()).toEqual([4, 5, 5]);
});

test("after a stale answer the requests queued behind it are not sent", async () => {
  const { execute, answer } = app();
  const outbox = createOutbox(execute);
  const first = outbox.send(seen(4), undo);
  const second = outbox.send(seen(4), undo);
  const third = outbox.send(seen(4), undo);
  await answer(refused("stale"));
  await expect(first).resolves.toMatchObject({ sent: true, outcome: { ok: false } });
  await expect(second).resolves.toEqual({ sent: false });
  await expect(third).resolves.toEqual({ sent: false });
  expect(execute).toHaveBeenCalledTimes(1);
  // 読み直したあとの操作は、また送られる。
  const later = outbox.send(seen(7), undo);
  await answer(ok(8));
  await expect(later).resolves.toMatchObject({ sent: true });
});

test("a request made for the previous document is not sent to the next one", async () => {
  const { execute, answer } = app();
  const outbox = createOutbox(execute);
  const opened = outbox.send(seen(4), (believed) => ({ op: "new", expected_document: believed.document }), false);
  const edit = outbox.send(seen(4), undo);
  await answer(ok(0, "00000000000000a1.1"));
  await opened;
  await expect(edit).resolves.toEqual({ sent: false });
  expect(execute).toHaveBeenCalledTimes(1);
});

test("a file request expects exactly what was confirmed, even behind a pending edit", async () => {
  const { execute, answer, expectations } = app();
  const outbox = createOutbox(execute);
  const edit = outbox.send(seen(4), undo);
  // 「捨ててよいか」を確かめたのは revision 4。自分の編集が 5 に進めても、4 のまま送って断らせる。
  const replace = outbox.send(seen(4), (believed) => ({ op: "new", expected_revision: believed.revision }), false);
  await answer(ok(5));
  await answer(refused("stale"));
  await Promise.all([edit, replace]);
  expect(expectations()).toEqual([4, 4]);
});
