// 書き出しの知らせ: 使えなかった音と表の名前。
import { cleanup } from "@testing-library/react";
import { expect, test, vi } from "vitest";
import * as api from "../api";
import type { ExportReport, Job } from "../types";
import { answering, DOC, endJob, NEXT_DOC, serve } from "./appHarness";
import { settled } from "./chainHarness";
import { news, open, OUT, press, REQUEST } from "./exportHarness";
import { project, view } from "./fixtures";
import { asset } from "./samplerFixture";

vi.mock(import("../api"));

const JOB: Job = { id: "00000000000000a1.9", kind: "export", state: "running", done_bytes: 0 };
const REPORT: ExportReport = {
  frames: 96000,
  seconds: 2,
  peak_db: -6,
  rms_db: -20,
  samples_over_0db: 0,
  lufs: -18,
  loudness_range: null,
  true_peak_db: -5.8,
};

test("what was left out is named, but not from a document that was opened meanwhile", async () => {
  const left = { asset: 40, form: "table", state: "over_budget", bytes: 1, broken_samples: 0 } as const;
  const song = project({ assets: [asset(40, "teeth.wav")] });
  const exported = { ...REPORT, samples: [left] };
  for (const [document, told] of [
    [DOC, "使えない音が 1 個 (無音で書き出しました): teeth.wav"],
    [NEXT_DOC, "使えない音が 1 個 (無音で書き出しました)"],
  ] as const) {
    serve(view({ path: "/music/night.aoto" }));
    vi.mocked(api.pickFileToExport).mockResolvedValue(OUT);
    // oxlint-disable-next-line no-await-in-loop -- 画面を 1 つずつ開く
    await open();
    answering({ started: JOB.id, export: JOB });
    // oxlint-disable-next-line no-await-in-loop -- 同上
    await press("書き出す…");
    endJob(JOB.id, REQUEST, { document, project: song, exported });
    // oxlint-disable-next-line no-await-in-loop -- 同上
    await settled();
    expect(news()?.textContent).toContain(told);
    expect(news()?.textContent.includes("teeth.wav")).toBe(document === DOC);
    cleanup();
  }
});
