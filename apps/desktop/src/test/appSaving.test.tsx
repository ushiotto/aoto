// 答えないドライブへの、ふつうの保存。アプリは「始まった」とだけ答え、終わりはあとで知らせてくる。画面は、それを待ってから次へ進む。
import { fireEvent, screen } from "@testing-library/react";
import { beforeEach, expect, test, vi } from "vitest";
import * as api from "../api";
import type { FileIdentity, Job, Refusal, Request } from "../types";
import {
  answering,
  askToClose,
  endJob,
  holdNextAnswer,
  lastRequest,
  renderApp,
  requests,
  seen,
  serve,
} from "./appHarness";
import { tick } from "./closeHarness";
import { view } from "./fixtures";

vi.mock(import("../api"));

const SONG = "/Users/me/song.aoto";
const SAVE = { op: "save", path: SONG, ...seen(4) } as const;
const FOUND: FileIdentity = { bytes: 12, sha256: "ab".repeat(32) };
const CONFLICT: Refusal = { kind: "conflict", message: "the file changed", found: FOUND };
const CHANGED = "ファイルが、ほかで書き換えられています";
const STOP = { op: "dispatch", command: { type: "transport_stop" } };

const press = (name: string) => fireEvent.click(screen.getByRole("button", { name }));
const ops = () => requests().map(({ op }) => op);
const sentSoFar = (wanted: readonly Request["op"][]) =>
  vi.waitFor(() => {
    expect(ops()).toEqual(wanted);
  });

/** 始まった保存の名前。保存のたびに、新しい。 */
const job = (turn: number) => `00000000000000b1.${String(turn)}`;

beforeEach(() => {
  const { runtime } = view();
  const transport = { ...runtime.transport, playing: true };
  serve(view({ path: SONG, dirty: true, revision: 4, runtime: { ...runtime, transport } }));
  let turn = 0;
  answering((request) => {
    if (request.op !== "save") return {};
    turn += 1;
    const running: Job = { id: job(turn), kind: "save", state: "running", done_bytes: 0 };
    return { started: running.id, job: running };
  });
});

const closeSaving = async () => {
  askToClose();
  fireEvent.click(await screen.findByRole("button", { name: "保存" }));
};

test("closing after a save waits for its end: a conflict found late is asked about, and only a real save quits", async () => {
  await renderApp();
  await closeSaving();
  await sentSoFar(["save"]);
  await tick();
  expect(ops()).toEqual(["save"]);

  endJob(job(1), SAVE, CONFLICT);
  await screen.findByRole("alertdialog", { name: CHANGED });
  press("この版を置き換える");
  await sentSoFar(["save", "save"]);
  const again = { ...SAVE, overwrite: FOUND };
  expect(lastRequest()).toEqual(again);
  await tick();
  expect(ops()).toEqual(["save", "save"]);

  endJob(job(2), again, { path: SONG, dirty: false });
  await sentSoFar(["save", "save", "quit"]);
  expect(lastRequest()).toMatchObject({ discard: false });
});

test.each<[string, Refusal, () => Promise<unknown>]>([
  [
    "a conflict that is left alone",
    CONFLICT,
    async () => {
      await screen.findByRole("alertdialog", { name: CHANGED });
      press("キャンセル");
    },
  ],
  ["a failed write", { kind: "rejected", message: "disk full" }, () => screen.findByText(/保存できませんでした: /u)],
])("closing stays after %s at the late end of the save", async (_, refusal, answer) => {
  await renderApp();
  await closeSaving();
  await sentSoFar(["save"]);
  endJob(job(1), SAVE, refusal);
  await answer();
  await tick();
  expect(ops()).toEqual(["save"]);
});

test("a save that conflicts late offers to overwrite the version that was found", async () => {
  await renderApp();
  press("Save");
  await sentSoFar(["save"]);
  endJob(job(1), SAVE, CONFLICT);
  await screen.findByRole("alertdialog", { name: CHANGED });
  press("この版を置き換える");
  await sentSoFar(["save", "save"]);
  expect(lastRequest()).toMatchObject({ path: SONG, overwrite: FOUND });
});

// 書いているあいだは、まだ保存していない: 離れる操作は、いつもと同じに尋ねる。
test.each(["New", "Open"])("%s during a save asks first, and leaves nothing when the answer is no", async (name) => {
  vi.mocked(api.confirmDiscard).mockResolvedValue(false);
  await renderApp();
  press("Save");
  await sentSoFar(["save"]);
  press(name);
  await vi.waitFor(() => {
    expect(api.confirmDiscard).toHaveBeenCalledOnce();
  });
  await tick();
  expect(ops()).toEqual(["save"]);
});

test("closing during a save asks first, as the work is not saved yet", async () => {
  await renderApp();
  press("Save");
  await sentSoFar(["save"]);
  askToClose();
  await screen.findByRole("button", { name: "保存しない" });
  expect(ops()).toEqual(["save"]);
});

// アプリは、済むのを 1 秒まで待ってから答える。そのあいだの停止は、列を追い越す。編集は、答えのあとに送る。
test("a stop pressed while the save waits for its answer is sent at once, before an edit pressed earlier", async () => {
  await renderApp();
  const deliver = holdNextAnswer();
  press("Save");
  await sentSoFar(["save"]);
  press("テンポを上げる");
  press("停止");
  await sentSoFar(["save", "dispatch"]);
  expect(lastRequest()).toEqual(STOP);
  deliver();
  await sentSoFar(["save", "dispatch", "dispatch"]);
  expect(lastRequest()).toMatchObject({ command: { type: "tempo_set" } });
});
