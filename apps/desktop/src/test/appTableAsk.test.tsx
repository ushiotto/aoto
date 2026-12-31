// 音から表を切る欄が尋ねているあいだの、ほかの操作と、欄が見ているファイルの書き換え。
import { screen, waitFor } from "@testing-library/react";
import { beforeEach, expect, test, vi } from "vitest";
import * as api from "../api";
import type { Job, Request } from "../types";
import { endJob, serve, tellJob } from "./appHarness";
import type { Answer } from "./appRole";
import { view } from "./fixtures";
import {
  asked,
  button,
  cuts,
  cutting,
  face,
  figure,
  openCutter,
  openGrowl,
  ORDER,
  PREFIX,
  ready,
  REPORT,
  said,
  SONG,
} from "./tableCutScene";

vi.mock(import("../api"));
beforeEach(() => {
  serve(view({ project: SONG }));
});

const ASK: Request = { op: "table_cut", order: { ...ORDER, dry_run: true } };
const job = (id: string, kind: Job["kind"]): Job => ({ id, kind, state: "running", done_bytes: 0 });
const enabled = () =>
  waitFor(() => {
    expect(button()).toHaveProperty("disabled", false);
  });
const askedTimes = (times: number) =>
  waitFor(() => {
    expect(asked()).toHaveLength(times);
  });

test("a question is no news: the lower bar shows a job that a person asked for, but not this", async () => {
  const user = await openGrowl();
  cutting(() => ({ started: "5.1" }));
  await user.selectOptions(face().getByRole("combobox", { name: `${PREFIX} の 1 周期の決め方` }), "frames");
  await askedTimes(2);
  tellJob(job("5.1", "table_ask"));
  expect(screen.queryByRole("group", { name: "音の切るところの確認" })).toBeNull();
  expect(screen.queryByText(/table-cut/u)).toBeNull();
  tellJob(job("6.1", "bounce"));
  expect(screen.getByRole("group", { name: "トラックのバウンス" })).toBeDefined();
});

test("a question that gave way to a job is asked again when the job has ended, without a complaint", async () => {
  const user = await openGrowl();
  cutting(() => ({ started: "5.1" }));
  await user.selectOptions(face().getByRole("combobox", { name: `${PREFIX} の 1 周期の決め方` }), "frames");
  await askedTimes(2);
  tellJob(job("6.1", "import"));
  endJob("5.1", ASK, { kind: "replaced", message: "gave way" });
  tellJob(job("6.1", "import"));
  await waitFor(() => {
    expect(said()).toBe("「音声ファイルの取り込み」が終わるのを待っています");
  });
  ready();
  tellJob(null);
  await askedTimes(3);
  await enabled();
  expect(face().queryByRole("alert")).toBeNull();
});

test("the same file picked again is read again, and its old marks are pale until then", async () => {
  vi.mocked(api.pickAudioFile).mockResolvedValue("/sounds/growl.wav");
  ready();
  const user = await openCutter();
  const pick = () => user.click(face().getByRole("button", { name: "ファイルから…" }));
  await pick();
  await askedTimes(1);
  await enabled();
  cutting(() => ({ started: "5.1" }));
  await pick();
  await askedTimes(2);
  expect(figure().querySelector(".cut-marks")?.classList.contains("stale")).toBe(true);
  expect(button()).toHaveProperty("disabled", true);
});

test("a file that was rewritten is not cut as another sound: it says so and asks again", async () => {
  vi.mocked(api.pickAudioFile).mockResolvedValue("/sounds/growl.wav");
  cutting(() => ({ table_cut: { ...REPORT, seen: "first" } }));
  const user = await openCutter();
  await user.click(face().getByRole("button", { name: "ファイルから…" }));
  await enabled();
  const answer = vi
    .fn<() => Answer>()
    .mockReturnValueOnce({ kind: "sound_changed", message: "changed" })
    .mockReturnValueOnce({ table_cut: { ...REPORT, seen: "second" } });
  cutting(answer);
  await user.click(button());
  await askedTimes(2);
  expect(cuts()[1]?.order.source).toEqual({ type: "file", path: "/sounds/growl.wav", seen: "first" });
  expect(asked()[1]?.source).toEqual({ type: "file", path: "/sounds/growl.wav" });
  expect(face().getByRole("alert").textContent).toContain("書き換えられていた");
  await enabled();
  ready();
  await user.click(button());
  await waitFor(() => {
    expect(cuts().at(-1)?.order.source).toMatchObject({ seen: "second" });
  });
});
