// 押して回るテスト (src/test/operationScreens.ts) の画面のうち、音の書き出しのもの。
import { fireEvent } from "@testing-library/react";
import { vi } from "vitest";
import * as api from "../api";
import type { ExportReport } from "../types";
import { answering } from "./appHarness";
import { button, dialog, press, shown } from "./screenSteps";

const TITLE = "音を書き出す";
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

const open = async () => {
  vi.mocked(api.pickFileToExport).mockResolvedValue("/Users/me/song.wav");
  vi.mocked(api.pickNewFolder).mockResolvedValue("/Users/me/song stems");
  await press("音を書き出す");
  await dialog(TITLE);
};

export const EXPORT_SCREENS: Record<string, () => Promise<unknown>> = {
  "the export of a scene": open,
  "the export of a range of the song": async () => {
    await open();
    const what = await shown("select", "書き出すもの", (field) => field.getAttribute("aria-label") === "書き出すもの");
    fireEvent.change(what, { target: { value: "song" } });
    await press("ループの範囲");
    await button("全体");
  },
  "the export of stems": async () => {
    await open();
    await press("トラックごとにも分ける");
  },
  "the export with a level and dither": async () => {
    await open();
    const format = await shown("select", "形式", (field) => field.getAttribute("aria-label") === "形式");
    fireEvent.change(format, { target: { value: "i16" } });
    await press("ディザー");
    await press("ピークをそろえる");
  },
  "an export that was refused": async () => {
    await open();
    answering({ kind: "rejected", message: "not enough space" });
    await press("書き出す…");
    await button("保存先を選び直す…");
    answering({});
  },
  "an export that is done": async () => {
    await open();
    answering({ exported: REPORT });
    await press("書き出す…");
    await button("書き出しの結果を片づける");
    answering({});
  },
};
