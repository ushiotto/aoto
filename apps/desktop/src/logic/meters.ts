// メーターの読み (直近 0.4 秒のピークと RMS) を、棒の長さにする。DOM にも時計にも依存しない。
import type { DeviceId, Meter, Meters, TrackId } from "../types";

/** 棒の左端と右端 (dBFS)。右端は 0 dB より上: 超えた分も見える。 */
const FLOOR_DB = -60;
const CEILING_DB = 6;

/** メーター 1 つの見た目。長さは、棒全体の百分率 (整数)。 */
export interface Bars {
  /** [左, 右]。 */
  peak: readonly [number, number];
  rms: readonly [number, number];
  /** いまの窓に、0 dB を超えたサンプルがある。 */
  over: boolean;
  /** その、0 dB を超えたサンプルの数。 */
  samplesOver: number;
  /** 大きいほうのピークの、読む値 (`-6 dB`、`無音`)。 */
  level: string;
}

/** 大きいほうのピークの、棒の長さ。 */
export const loudestOf = ({ peak }: Bars): number => Math.max(...peak);

export const SILENT: Bars = { peak: [0, 0], rms: [0, 0], over: false, samplesOver: 0, level: "無音" };

/** dBFS の大きさの、棒の長さ (0 から 100)。無音 (null) は 0。 */
export function lengthOf(db: number | null): number {
  if (db === null) return 0;
  const share = (db - FLOOR_DB) / (CEILING_DB - FLOOR_DB);
  return Math.round(Math.min(1, Math.max(0, share)) * 100);
}

const levelText = (peaks: Meter["peak_db"]): string => {
  const loudest = Math.max(...peaks.map((db) => db ?? -Infinity));
  // 整数に丸める。棒より粗いので、これだけのために描き直すことは、ほとんどない。
  return Number.isFinite(loudest) ? `${Math.round(loudest)} dB` : "無音";
};

function barsOf({ peak_db: peaks, rms_db: [rmsLeft, rmsRight], samples_over_0db: samples }: Meter): Bars {
  const [left, right] = peaks;
  return {
    peak: [lengthOf(left), lengthOf(right)],
    rms: [lengthOf(rmsLeft), lengthOf(rmsRight)],
    over: (left ?? 0) > 0 || (right ?? 0) > 0,
    samplesOver: samples,
    level: levelText(peaks),
  };
}

const same = (a: Bars, b: Bars) =>
  a.over === b.over &&
  a.samplesOver === b.samplesOver &&
  a.level === b.level &&
  [0, 1].every((side) => a.peak[side] === b.peak[side] && a.rms[side] === b.rms[side]);

/** どこの音か: トラック、マスター、録音の入力。 */
export type MeterSource = TrackId | "master" | "input";

/** 画面に出ているメーター。 */
export type Shown = ReadonlyMap<MeterSource, Bars>;

/** 下げている量の棒の、端から端まで (dB)。 */
const REDUCTION_DB = 24;

/** コンプレッサーとリミッターごとの、下げている量 (dB。0.1 刻み) と、鍵を待っているフレーム数。 */
export type Reductions = ReadonlyMap<DeviceId, { db: number; wait: number }>;

export const reductionsOf = ({ reductions }: Meters): Reductions =>
  new Map(
    reductions.map(({ device, reduction_db: db, key_wait_frames: wait }) => [
      device,
      { db: Math.round(db * 10) / 10, wait },
    ]),
  );

/** 下げている量の棒の長さ (0 から 100) と文字 (`-6.2 dB`)。 */
export const reductionBar = (db: number) => ({
  length: Math.round(Math.min(1, db / REDUCTION_DB) * 100),
  text: db > 0 ? `-${db.toFixed(1)} dB` : "0.0 dB",
});

/**
 * 新しい読みを画面に出す形にする。見た目の変わらないメーターは、前と同じ値 (同じオブジェクト) を返す:
 * 動いていないメーターは、描き直されない。
 */
export function show(before: Shown, meters: Meters): Shown {
  const next = new Map<MeterSource, Bars>();
  const put = (key: MeterSource, meter: Meter) => {
    const bars = barsOf(meter);
    const old = before.get(key) ?? SILENT;
    next.set(key, same(old, bars) ? old : bars);
  };
  for (const { id, meter } of meters.tracks) put(id, meter);
  put("master", meters.master);
  // 入力を開いているあいだだけ届く。閉じたら、無音に戻る。
  if (meters.input !== undefined) put("input", meters.input);
  return next;
}
