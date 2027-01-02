// メモリに入らない長いクリップのテンポ: 押すまで読まず、進み具合とやめるボタンが出て、閉じればやめる。
import { act, screen } from "@testing-library/react";
import { expect, test, vi } from "vitest";
import * as api from "../api";
import type { Job, Request, View } from "../types";
import { answering, endJob, requests } from "./appHarness";
import { app } from "./appRole";
import { settled } from "./chainHarness";
import { changed, clipApp, face, openClip, sentAll, slot, states } from "./clipHarness";
import { REFS } from "./warpHarness";

vi.mock(import("../api"));

const HEAR = { op: "clip_tempo", ...REFS } satisfies Request;
const JOB = "a.7";
const hears = () => requests().filter(({ op }) => op === "clip_tempo");
const cancels = () => requests().filter(({ op }) => op === "job_cancel");
const hearButton = () => face().getByRole("button", { name: "テンポを聞く" });

/** 少しずつ読むクリップを開いた画面。テンポを頼めば、仕事が始まる。 */
async function openLong() {
  const user = await openClip({ samples: states("streamed") });
  const clips = clipApp();
  answering((request, current) => {
    if (request.op === "clip_tempo") return { started: JOB };
    return request.op === "job_cancel" ? {} : clips(request, current);
  });
  return user;
}

function tellReading(done: number) {
  const read: Job = { id: JOB, kind: "tempo", state: "running", done_bytes: done << 20, total_bytes: 200 << 20 };
  app.current = { ...app.current, read };
  act(() => {
    vi.mocked(api.onJobChanged).mock.lastCall?.[0]({ read });
  });
}

const told = (): Partial<View> => ({
  clip_tempo: {
    asset: 70,
    content: { bytes: 9, sha256: "long" },
    span: { start: 0, end: 48_000 * 7200 },
    sample_rate: 48_000,
    estimate: { state: "known", bpm: 150, half: 75, double: 300, first_frame: 4800, steady: true },
    offers: [],
    streamed: true,
  },
});

test("opening a long clip reads nothing; a press does, with its progress, and no warp is offered", async () => {
  const user = await openLong();
  expect(hears()).toEqual([]);
  expect(vi.mocked(api.read).mock.calls.filter(([{ op }]) => op === "clip_tempo")).toEqual([]);
  await user.click(hearButton());
  await settled();
  expect(hears()).toEqual([HEAR]);
  tellReading(50);
  expect(face().getByText("音のテンポの推定 25% (50 / 200 MiB)")).toBeDefined();
  endJob(JOB, HEAR, told());
  await settled();
  expect(face().getByText("聞こえたテンポ 150 BPM、1 拍め 0.1 秒")).toBeDefined();
  expect(face().getByText(/ワープには、音のまるごとがメモリに要る/u)).toBeDefined();
  expect(face().queryByRole("button", { name: /を使う/u })).toBeNull();
  expect(sentAll()).toEqual([]);
});

test("the button stops the reading, and so does closing the clip", async () => {
  const user = await openLong();
  await user.click(hearButton());
  await settled();
  await user.click(face().getByRole("button", { name: "やめる" }));
  await settled();
  expect(cancels()).toEqual([{ op: "job_cancel", job: JOB }]);
  await user.click(hearButton());
  await settled();
  await user.dblClick(slot(2));
  await settled();
  expect(screen.queryByRole("region", { name: "Loops Break の音" })).toBeNull();
  expect(cancels()).toHaveLength(2);
});

test("a sound that fits again is heard the usual way", async () => {
  const user = await openLong();
  await user.click(hearButton());
  await settled();
  changed(1, { samples: states() });
  await settled();
  expect(cancels()).toHaveLength(1);
  expect(face().queryByRole("button", { name: "テンポを聞く" })).toBeNull();
  expect(face().getByRole("button", { name: "名前の 75 BPM を使う" })).toBeDefined();
});
