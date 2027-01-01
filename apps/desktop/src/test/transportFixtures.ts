// テスト用の、トランスポートの設定・再生の状態・再生位置。必要なところだけ上書きして使う (src/test/fixtures.ts から使う)。
import type {
  AudioStatus,
  FollowAction,
  MonitorState,
  Monitoring,
  Playhead,
  Runtime,
  SlotPhase,
  SlotState,
  TransportSettings,
  View,
} from "../types";

/** トランスポートの設定 (新しいプロジェクトのもの: 4/4、ループもメトロノームも切)。 */
export function transport(overrides: Partial<TransportSettings> = {}): TransportSettings {
  return {
    time_signature: { numerator: 4, denominator: 4 },
    loop: { enabled: false, start: 0, end: 4 },
    punch: { enabled: false, start: 0, end: 4 },
    metronome: { enabled: false, level_db: -12, count_in_bars: 0 },
    ...overrides,
  };
}

/** 再生の状態。何も鳴っていなくて、止まっている。 */
export function runtime(overrides: Partial<Runtime> = {}): Runtime {
  return {
    revision: 0,
    requests: [],
    transport: { playing: false, position: 0, starts: 0, seeks: 0, stops: 0, counted_in: false, align: "none" },
    launches: 0,
    follow_seed: 0,
    ...overrides,
  };
}

/** 再生位置。曲の頭で、止まっている。 */
export function playhead(overrides: Partial<Playhead> = {}): Playhead {
  return { beats: 0, position: { bar: 1, beat: 1, tick: 0 }, rolling: false, ...overrides };
}

/** `track` (ID) が `clip` (ID) を鳴らしているときの、再生の状態と再生位置。 */
export function playing(trackId: number, clipId: number): Pick<View, "runtime" | "playhead"> {
  return {
    runtime: runtime({
      revision: 1,
      requests: [
        {
          track: trackId,
          launch: 1,
          action: { type: "start", clip: clipId },
          quantize: "none",
          seeks: 0,
          follows: false,
          moved: null,
        },
      ],
      transport: { playing: true, position: 0, starts: 1, seeks: 0, stops: 0, counted_in: false, align: "none" },
      launches: 1,
    }),
    playhead: playhead({ slots: [slotState(trackId, clipId)] }),
  };
}

/** `track` の `clip` が、`phase` のスロット。鳴っていれば、頭は曲の頭にある。 */
export function slotState(trackId: number, clipId: number, phase: SlotPhase = "playing"): SlotState {
  const sounding = phase !== "queued";
  return {
    track: trackId,
    clip: clipId,
    phase,
    origin: sounding ? 0 : null,
    target: phase === "playing" ? null : 4,
    position: sounding ? 0 : null,
  };
}

/** 2 回ごとに、7 割は次へ、3 割は止める。 */
export const FOLLOW: FollowAction = {
  count: 2,
  unit: "loops",
  a: { type: "next" },
  chance_a: 70,
  b: { type: "stop" },
  chance_b: 30,
};

/** 聞いていないときの、遅れと回数。 */
const NOTHING_LOST = { latency_ms: null, underruns: 0, overruns: 0, turn: 0 } satisfies Omit<Monitoring, "state">;

/** 入力の音を聞いているかの状態。`numbers` は、違うところだけ。 */
export const monitoring = (state: MonitorState, numbers: Partial<Omit<Monitoring, "state">> = {}): Monitoring => ({
  ...NOTHING_LOST,
  ...numbers,
  ...state,
});

/** 音声の状態のうち、いつもは何も言わないところ: 注意は無く、入力の音も試し聞きも、頼まれていない。 */
export const CALM: Pick<AudioStatus, "warnings" | "long_sounds" | "monitoring" | "preview"> = {
  warnings: [],
  long_sounds: { drive: "answers", troubles: [] },
  monitoring: monitoring({ state: "off" }),
  preview: { settings: { level_db: -12, on_choosing: false }, sound: null },
};
