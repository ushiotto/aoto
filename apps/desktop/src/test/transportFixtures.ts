// テスト用の、トランスポートの設定・再生の状態・再生位置。必要なところだけ上書きして使う (src/test/fixtures.ts から使う)。
import type { Playhead, Runtime, TransportSettings } from "../types";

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
    playing: [],
    transport: { playing: false, position: 0, starts: 0, seeks: 0, stops: 0, counted_in: false },
    launches: 0,
    ...overrides,
  };
}

/** 再生位置。曲の頭で、止まっている。 */
export function playhead(overrides: Partial<Playhead> = {}): Playhead {
  return { beats: 0, position: { bar: 1, beat: 1, tick: 0 }, rolling: false, ...overrides };
}
