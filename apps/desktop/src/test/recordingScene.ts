// 録音のテストの見本と、画面を作る手順。
import { act, fireEvent, waitFor } from "@testing-library/react";
import { external } from "./appHarness";
import { clip, project, track } from "./fixtures";
import { takesBecome } from "./recordingHarness";
import { button, dialog, press, shown } from "./screenSteps";
import type {
  KeptReason,
  Monitor,
  NoteRecorded,
  NoteRecording,
  Project,
  Recording,
  StoredTake,
  TakeFate,
  TakeList,
  TakeResult,
  TakeSummary,
  TakeTurn,
  Track,
} from "../types";
import { summaryOf } from "./summary";

export const TAKE = "00000000000000d1.0";
/** オーディオトラック 2 の、空のシーン 2。 */
export const SLOT = { track: 12, scene: 2 } as const;

export const summary = (change: Partial<TakeSummary> = {}): TakeSummary => ({
  end: "asked",
  turns: 1,
  clip: null,
  timed: true,
  slip_frames: 0,
  drifted: false,
  silent: false,
  ...change,
});

export const recording = (change: Partial<Recording> = {}): Recording => ({
  take: TAKE,
  state: "recording",
  document: "00000000000000a1.0",
  ...SLOT,
  sample_rate: 48_000,
  channels: 1,
  frames: 96_000,
  ...change,
});

export const takeResult = (change: Partial<TakeResult> = {}): TakeResult => ({
  take: TAKE,
  fate: { state: "placed", clip: 500 },
  frames: 96_000,
  sample_rate: 48_000,
  summary: summary(),
  gaps: [],
  ...change,
});

/** Bass の、空のシーン 2 に、弾いた音を録っている。 */
export const noteRecording = (change: Partial<NoteRecording> = {}): NoteRecording => ({
  take: "notes-1",
  document: "00000000000000a1.0",
  track: track().id,
  scene: 2,
  over: false,
  begun: true,
  notes: 3,
  stopping: false,
  ...change,
});

export const noteRecorded = (change: Partial<NoteRecorded> = {}): NoteRecorded => ({
  take: "notes-1",
  document: "00000000000000a1.0",
  track: track().id,
  end: "asked",
  scene: 2,
  notes: 3,
  as_asked: true,
  new_scene: false,
  left_out: 0,
  lost: 0,
  bent: false,
  revision: 5,
  ...change,
});

/** テイクのまま残った行き先。アプリの文は、画面に出ないはずのもの。 */
export const kept = (reason: KeptReason = "slot_taken"): TakeFate => ({
  state: "kept",
  reason,
  track: "Voice",
  scene: "Verse",
  why: "slot track id:12 / scene id:2 already has a clip: clear it first (clip-clear)",
  next: "aoto --live take-recover 1.1 <TRACK> <SCENE>",
});

export const storedTake = (change: Partial<StoredTake> = {}): StoredTake => ({
  take: TAKE,
  state: "finished",
  path: null,
  track_name: "Voice",
  scene_name: "Verse",
  started_ms: new Date(2026, 11, 24, 21, 30).getTime(),
  sample_rate: 48_000,
  channels: 1,
  frames: 96_000,
  gaps: [],
  unexplained: false,
  summary: summary(),
  laps: [],
  bytes: 384_000,
  ...change,
});

/** 1 秒 (途中までなら 0.5 秒) の周。 */
const lap = (number: number, complete: boolean): TakeTurn => ({
  number,
  start: (number - 1) * 48_000,
  frames: complete ? 48_000 : 24_000,
  beats: complete ? 2 : 1,
  complete,
});

/** 1 秒ずつ、3 周録ったテイク。3 周めは途中まで。 */
export const lappedTake = (change: Partial<StoredTake> = {}): StoredTake =>
  storedTake({
    frames: 120_000,
    laps: [lap(1, true), lap(2, true), lap(3, false)],
    summary: summary({ turns: 3, clip: lap(2, true) }),
    ...change,
  });

export const takeList = (...takes: StoredTake[]): TakeList => ({
  takes,
  unreadable: [],
  bytes: takes.reduce((sum, { bytes }) => sum + bytes, 0),
});

const strip = track().strip;
/** オーディオトラック Voice のある曲。スロットは、書かなければ、どちらも空。 */
export const studio = (armed = true, clips: Track["clips"] = [null, null]): Project =>
  project({
    tracks: [track(), track({ role: "audio", devices: [], id: 12, name: "Voice", clips, strip: { ...strip, armed } })],
  });

/** Voice で、入力の音を聞くことにしてある曲。 */
export const monitored = (monitor: Monitor): Project => {
  const song = studio();
  const tracks = song.tracks.map((one) => (one.role === "audio" ? { ...one, strip: { ...one.strip, monitor } } : one));
  return { ...song, tracks };
};

/** Voice のシーン 2 が、もう埋まっている曲。 */
export const filled = () => studio(true, [null, summaryOf(clip())]);

/** Voice のシーン 2 の、空のスロットを開く。 */
export async function openEmptySlot(armed = true) {
  act(() => {
    external({ project: studio(armed) }, { op: "show" });
  });
  const empty = await button("Voice シーン2 空");
  fireEvent.click(empty, { detail: 1 });
  fireEvent.doubleClick(empty, { detail: 2 });
  await waitFor(() => shown("section", "空のスロット", (element) => element.matches(".roll")));
}

/** 空のスロットを選んで、テイクの一覧を開く。 */
export async function openTakes(list = takeList(storedTake())) {
  takesBecome(list);
  await openEmptySlot();
  await press("テイク…");
  await dialog("録ったテイク");
  if (list.takes.length + list.unreadable.length > 0)
    await shown("li", "テイク", (element) => element.closest('ul[aria-label="テイク"]') !== null);
}
