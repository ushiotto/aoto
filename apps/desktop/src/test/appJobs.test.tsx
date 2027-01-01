// 仕事 (音声ファイルを持っていく保存など、アプリが別のスレッドで進める長い準備) が進んでいるあいだの画面。
import { act, screen, within } from "@testing-library/react";
import { beforeEach, expect, test, vi } from "vitest";
import * as api from "../api";
import { RESUBSCRIBE_MS } from "../hooks/useViewSync";
import { JOB_SILENCE_MS } from "../logic/jobs";
import type { Job, Saving } from "../types";
import {
  answering,
  askToClose,
  DOC,
  endJob,
  jobBecomes,
  lastRequest,
  live,
  renderApp,
  requests,
  seen,
  sent,
  serve,
  tellJob,
} from "./appHarness";
import { app } from "./appRole";
import { view } from "./fixtures";

vi.mock(import("../api"));

const JOB = "00000000000000b1.3";
const MIB = 1024 * 1024;
const running: Job = { id: JOB, kind: "save", state: "running", done_bytes: 256 * MIB, total_bytes: 1024 * MIB };
const SAVE = { op: "save", path: "/Users/me/b.aoto", ...seen(4) } as const;

const bar = () => within(screen.getByRole("contentinfo"));

/** アプリが、長びいている保存を知らせてきた (無ければ null)。 */
function tellSaving(saving: Saving | null) {
  const { saving: _, ...rest } = app.current;
  app.current = saving === null ? rest : { ...rest, saving };
  act(() => {
    vi.mocked(api.onJobChanged).mock.lastCall?.[0](saving === null ? {} : { saving });
  });
}

beforeEach(() => {
  serve(view({ dirty: true, revision: 4 }));
  vi.mocked(api.pickFileToSave).mockResolvedValue(SAVE.path);
  // 保存は、仕事になる。
  answering((request) => (request.op === "save" ? { started: JOB, job: running } : {}));
});

test("the bar shows a job the app reports, whoever started it, and cancels that job", async () => {
  const user = await renderApp();
  expect(bar().queryByRole("button", { name: "やめる" })).toBeNull();
  tellJob({ ...running, kind: "import" });
  expect(bar().getByText("音声ファイルの取り込み 25% (256 / 1024 MiB)")).toBeDefined();
  await user.click(bar().getByRole("button", { name: "やめる" }));
  expect(lastRequest()).toEqual({ op: "job_cancel", job: JOB });
  expect(await screen.findByText(`$ aoto --live job-cancel ${JOB}`)).toBeDefined();

  // 出しているのは、アプリの状態: 押しただけでは消えず、アプリが言うまで変わらない。
  expect(bar().getByText(/25%/u)).toBeDefined();
  tellJob({ ...running, kind: "import", state: "cancelling" });
  expect(bar().getByRole("button", { name: "やめる" }).hasAttribute("disabled")).toBe(true);
  tellJob(null);
  expect(bar().queryByRole("button", { name: "やめる" })).toBeNull();
});

test("edits go on while a save is being carried out, and the save reports its own end", async () => {
  const user = await renderApp();
  await user.click(screen.getByRole("button", { name: "Save" }));
  await vi.waitFor(() => {
    expect(lastRequest()).toEqual(SAVE);
  });
  await user.click(screen.getByRole("button", { name: "Undo" }));
  await vi.waitFor(() => {
    expect(sent()).toEqual({ type: "undo" });
  });
  // まだ終わっていない保存を、終わったことにしない。
  expect(screen.queryByText(live(`save ${SAVE.path}`, 4))).toBeNull();
  endJob(JOB, SAVE, { path: SAVE.path, dirty: false });
  expect(await screen.findByText(live(`save ${SAVE.path}`, 4, undefined, DOC))).toBeDefined();
});

test("a cancelled save says that nothing was changed", async () => {
  const user = await renderApp();
  await user.click(screen.getByRole("button", { name: "Save" }));
  await vi.waitFor(() => {
    expect(lastRequest()).toEqual(SAVE);
  });
  endJob(JOB, SAVE, { kind: "cancelled", message: "asked" });
  expect(await screen.findByTitle("やめました。何も変わっていません: asked")).toBeDefined();
});

test("closing after a save waits for the job, can cancel it from the dialog, and then does not quit", async () => {
  const user = await renderApp();
  askToClose();
  await user.click(await screen.findByRole("button", { name: "保存先を選んで保存" }));
  await vi.waitFor(() => {
    expect(lastRequest()).toEqual(SAVE);
  });
  tellJob(running);
  const dialog = within(await screen.findByRole("alertdialog"));
  await user.click(dialog.getByRole("button", { name: "やめる" }));
  expect(lastRequest()).toEqual({ op: "job_cancel", job: JOB });
  tellJob(null);
  endJob(JOB, SAVE, { kind: "cancelled", message: "asked" });
  expect(await screen.findByText(/保存できませんでした: やめました/u)).toBeDefined();
  expect(requests().map(({ op }) => op)).toEqual(["save", "job_cancel"]);
});

test("closing after a save quits once the job has saved the project", async () => {
  const user = await renderApp();
  askToClose();
  await user.click(await screen.findByRole("button", { name: "保存先を選んで保存" }));
  await vi.waitFor(() => {
    expect(lastRequest()).toEqual(SAVE);
  });
  endJob(JOB, SAVE, { path: SAVE.path, dirty: false });
  await vi.waitFor(() => {
    expect(lastRequest()).toEqual({ op: "quit", discard: false, ...seen(4) });
  });
});

test("a job whose end is never announced disappears once the app is asked again", async () => {
  await renderApp();
  vi.useFakeTimers();
  try {
    tellJob(running);
    expect(bar().getByRole("button", { name: "やめる" })).toBeDefined();
    jobBecomes(null);
    await act(() => vi.advanceTimersByTimeAsync(JOB_SILENCE_MS));
    expect(bar().queryByRole("button", { name: "やめる" })).toBeNull();
  } finally {
    vi.useRealTimers();
  }
});

test("a job can still be cancelled after subscribing failed, and the subscription is tried again", async () => {
  vi.mocked(api.onJobChanged).mockReset().mockRejectedValueOnce(new Error("not yet"));
  jobBecomes({ ...running, kind: "import" });
  await renderApp();
  expect(bar().getByRole("button", { name: "やめる" })).toBeDefined();
  expect(api.onJobChanged).toHaveBeenCalledTimes(1);
  vi.mocked(api.onJobChanged).mockResolvedValue(vi.fn<() => void>());
  await vi.waitFor(
    () => {
      expect(api.onJobChanged).toHaveBeenCalledTimes(2);
    },
    { timeout: RESUBSCRIBE_MS * 2 },
  );
  tellJob(null);
  expect(bar().queryByRole("button", { name: "やめる" })).toBeNull();
});

test("a save that takes long says where it is writing until it is over, and can be given up", async () => {
  const user = await renderApp();
  tellSaving({ job: JOB, path: "/Volumes/gone/song.aoto" });
  const text = bar().getByText("song.aoto に、まだ書いています…");
  expect(text.title).toContain("/Volumes/gone/song.aoto");
  await user.click(bar().getByRole("button", { name: "やめる" }));
  expect(lastRequest()).toEqual({ op: "job_cancel", job: JOB });
  tellSaving(null);
  expect(bar().queryByText(/まだ書いています/u)).toBeNull();
});
