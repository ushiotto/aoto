// 演奏を曲に録ることの、アプリ役 (src/test/appRole.ts の続き): 録っている演奏の知らせと、始まり・終わり。
import { act } from "@testing-library/react";
import { vi } from "vitest";
import * as api from "../api";
import type { PerformanceChange, PerformedTrack, SongRecorded, SongRecording, View } from "../types";
import { external } from "./appHarness";
import { app } from "./appRole";
import { clip, playhead, playing, project, track, view } from "./fixtures";
import { placement } from "./songRoll";

const RIFF = clip({ id: 1, name: "Riff" });
const FILL = clip({ id: 2, name: "Fill" });
/** Bass は曲に 1 つ並んでいて、スロットに Riff と Fill がある。 */
export const STAGE = project({
  tracks: [
    track({ name: "Bass", clips: [RIFF, FILL], song: { at: 1, placements: [placement(60, 0, 16)] } }),
    track({ id: 11, name: "Lead", clips: [null, null] }),
  ],
});
/** `from` 拍から動いている曲。 */
export const rolling = (from = 0): Partial<View> => ({
  runtime: playing(10, 1).runtime,
  playhead: playhead({ rolling: true, at_ms: 5, beats: from }),
});
export const live = (change: Partial<SongRecording> = {}): SongRecording => ({
  turn: 1,
  began: 0,
  clips: 0,
  knobs: 0,
  ...change,
});
export const recorded = (change: Partial<SongRecorded> = {}): SongRecorded => ({
  turn: 1,
  document: view().document,
  end: "asked",
  from: 0,
  to: 16,
  placed: 3,
  from_copies: 0,
  left_out: 0,
  knobs: 0,
  changed: true,
  revision: 1,
  ...change,
});

/** 録っているあいだの表示になった、とアプリが知らせてきた。`now` が null なら、もう録っていない。 */
export function performingBecomes(now: SongRecording | null, change: Partial<View> = {}) {
  const { song_recording: _, ...rest } = app.current;
  app.current = now === null ? rest : { ...rest, song_recording: now };
  act(() => {
    external(change, now === null ? { op: "song_record_stop" } : { op: "song_record_start" });
  });
}

/** 曲に並ぶことになるものが替わった、とアプリが知らせてきた。 */
export function tellPerformed(number: number, tracks: PerformedTrack[], change: Partial<PerformanceChange> = {}) {
  act(() => {
    vi.mocked(api.onPerformanceChanged).mock.lastCall?.[0]({
      document: app.current.document,
      turn: 1,
      number,
      whole: number === 1,
      tracks,
      ...change,
    });
  });
}
