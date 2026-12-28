// 録音の、アプリ役 (src/test/appRole.ts の続き): テイクの一覧と、録音の進みの知らせ。
import { act } from "@testing-library/react";
import { vi } from "vitest";
import * as api from "../api";
import type { Job, Recording, Refusal, TakeList, TakeResult, View } from "../types";
import { advance, app, forWindow } from "./appRole";
import { view } from "./fixtures";

/** 置いてあるテイクの一覧 (か、読めない理由) を替える。画面には知らせない。 */
export function takesBecome(takes: TakeList | Refusal) {
  app.takes = takes;
}

/**
 * アプリの録音が進んだ (`recording`)・終わった (`take`)。本物と同じく、同じ録音の進みは通し番号を進めず、
 * 始まりと終わりは進める。`notify` が false なら、画面には知らせない。
 */
export function recordingBecomes(now: { recording?: Recording; take?: TakeResult }, { notify = true } = {}): View {
  const { recording: before, take: _take, ...rest } = app.current;
  app.current = { ...rest, ...now };
  if (now.recording === undefined || now.recording.take !== before?.take) advance({});
  const { current } = app;
  if (notify) tellRecording(current);
  return current;
}

/** アプリが、録音の状態を知らせてきた (`of` のときのもの)。 */
export function tellRecording({ document, sequence, recording, take }: View) {
  act(() => {
    vi.mocked(api.onRecordingChanged).mock.lastCall?.[0]({
      document,
      sequence,
      ...(recording && { recording }),
      ...(take && { take }),
    });
  });
}

/** 次の依頼 (テイクの一覧の読み) が、時間のかかる仕事になる。 */
export function listTakesSlowly(job: Job) {
  vi.mocked(api.execute).mockResolvedValueOnce({ ok: true, view: forWindow({ ...view(), started: job.id, job }) });
}
