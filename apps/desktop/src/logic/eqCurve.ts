// EQ の周波数特性の曲線と、その上のハンドル。DOM に依存しない。
//
// 式は、エンジンの `chain::eq_response_db` (crates/aoto-engine/src/chain/eq.rs) の写し。ずれたら eqCurve.test.ts が、エンジンが
// 作った答えの表 (src/bindings/EQ_RESPONSE.ts) と突き合わせて落ちる。直すのは、こちら側。
import type { AudioStatus, Device, EqSettings, ParamId } from "../types";
import { choicesOf } from "./devices";

/** 音声の流れがないときに、曲線の計算に使うサンプルレート (Hz)。画面に、仮の値だと書く。 */
export const FALLBACK_RATE = 48_000;
/** 中心周波数の上限 (サンプルレートとの比)。 */
const MAX_RATIO = 0.49;

type Shape = "low_cut" | "low_shelf" | "bell" | "high_shelf" | "high_cut";

/** バンド 1 つの、パラメータの名前。カットにはゲインがない。 */
export interface Band {
  shape: Shape;
  name: string;
  /** ハンドルに書く短い名前。 */
  mark: string;
  on: ParamId & keyof EqSettings;
  hz: ParamId & keyof EqSettings;
  db: (ParamId & keyof EqSettings) | null;
  q: ParamId & keyof EqSettings;
}

export const BANDS: readonly Band[] = [
  { shape: "low_cut", name: "Low cut", mark: "1", on: "eq_low_cut", hz: "eq_low_cut_hz", db: null, q: "eq_low_cut_q" },
  {
    shape: "low_shelf",
    name: "Low shelf",
    mark: "2",
    on: "eq_low_shelf",
    hz: "eq_low_shelf_hz",
    db: "eq_low_shelf_db",
    q: "eq_low_shelf_q",
  },
  { shape: "bell", name: "Bell 1", mark: "3", on: "eq_bell1", hz: "eq_bell1_hz", db: "eq_bell1_db", q: "eq_bell1_q" },
  { shape: "bell", name: "Bell 2", mark: "4", on: "eq_bell2", hz: "eq_bell2_hz", db: "eq_bell2_db", q: "eq_bell2_q" },
  {
    shape: "high_shelf",
    name: "High shelf",
    mark: "5",
    on: "eq_high_shelf",
    hz: "eq_high_shelf_hz",
    db: "eq_high_shelf_db",
    q: "eq_high_shelf_q",
  },
  {
    shape: "high_cut",
    name: "High cut",
    mark: "6",
    on: "eq_high_cut",
    hz: "eq_high_cut_hz",
    db: null,
    q: "eq_high_cut_q",
  },
];

export const numberIn = (settings: EqSettings, param: keyof EqSettings): number => {
  const value = settings[param];
  return typeof value === "number" ? value : 0;
};
export const isOn = (settings: EqSettings, band: Band): boolean => settings[band.on] === "enabled";

/** エンジンが実際に使う中心周波数: サンプルレートの {@link MAX_RATIO} 倍で抑える (8 kHz で 20 kHz のバンドは 3.92 kHz)。 */
const centerOf = (hz: number, rate: number) => Math.min(rate * MAX_RATIO, Math.max(1, hz));
const warp = (hz: number, rate: number) => Math.tan((Math.PI * centerOf(hz, rate)) / rate);

/** 伝達関数の大きさ。`w` は中心周波数を 1 とした周波数、`a` は 10^(dB / 40)。 */
function magnitude(shape: Shape, w: number, a: number, q: number): number {
  const poly = (c2: number, c1: number, c0: number) => Math.hypot(c0 - c2 * w * w, c1 * w);
  const slope = Math.sqrt(a) / q;
  switch (shape) {
    case "low_cut":
      return (w * w) / poly(1, 1 / q, 1);
    case "high_cut":
      return 1 / poly(1, 1 / q, 1);
    case "bell":
      return poly(1, a / q, 1) / poly(1, 1 / (a * q), 1);
    case "low_shelf":
      return (a * poly(1, slope, a)) / poly(a, slope, 1);
    case "high_shelf":
      return (a * poly(a, slope, 1)) / poly(1, slope, a);
    default:
      return shape satisfies never;
  }
}

/** `settings` の EQ が、`hz` の正弦波を何 dB 変えるか。`rate` はサンプルレート。0 Hz のローカットは `-Infinity`。 */
export function responseDb(settings: EqSettings, hz: number, rate: number): number {
  const point = Math.tan((Math.PI * hz) / rate);
  let sum = 0;
  for (const band of BANDS.filter((candidate) => isOn(settings, candidate))) {
    const w = point / warp(numberIn(settings, band.hz), rate);
    const a = 10 ** ((band.db === null ? 0 : numberIn(settings, band.db)) / 40);
    sum += 20 * Math.log10(magnitude(band.shape, w, a, numberIn(settings, band.q)));
  }
  return sum;
}

/** 曲線の計算に使うサンプルレート: 動いている音声の流れの値。流れがなければ {@link FALLBACK_RATE}。 */
export function curveRate(status: Pick<AudioStatus, "state" | "stream"> | null): { rate: number; real: boolean } {
  const stream = status?.state === "running" ? status.stream : null;
  return stream === null ? { rate: FALLBACK_RATE, real: false } : { rate: stream.sample_rate, real: true };
}

export const rateText = ({ rate, real }: { rate: number; real: boolean }): string =>
  real ? `${rate} Hz で計算` : `${rate} Hz と仮定 (音が出ていない)`;

/** 曲線の枠の上端と下端 (± dB)。バンド 1 つのゲインは ±24 dB。 */
export const RANGE_DB = 30;
/** 曲線の枠の大きさ (SVG の座標)。 */
export const PLOT = { width: 300, height: 120 } as const;
const [LOWEST, HIGHEST] = [20, 20_000];
const POINTS = 150;

/** 枠の中での高さ (0 が上端、1 が下端)。枠の外 (`-Infinity` も) は、端に寄せる。 */
export const heightOf = (db: number): number => (RANGE_DB - Math.min(RANGE_DB, Math.max(-RANGE_DB, db))) / 60;

const across = (hz: number) => Math.log(hz / LOWEST) / Math.log(HIGHEST / LOWEST);
const fixed = (value: number) => String(Math.round(value * 100) / 100);

/**
 * 曲線の SVG の path。等間隔 (対数) の点に、バンドの実際の中心を足す: 細いベルの頂点が、点のあいだに落ちて低く見えない。
 * サンプルレートの半分から上には音がないので、描かない。
 */
export function curvePath(settings: EqSettings, rate: number): string {
  const even = Array.from({ length: POINTS + 1 }, (_, at) => LOWEST * (HIGHEST / LOWEST) ** (at / POINTS));
  const centers = BANDS.filter((band) => isOn(settings, band)).map((band) =>
    centerOf(numberIn(settings, band.hz), rate),
  );
  return [...even, ...centers]
    .filter((hz) => hz < rate / 2)
    .toSorted((a, b) => a - b)
    .map((hz, at) => {
      const y = heightOf(responseDb(settings, hz, rate)) * PLOT.height;
      return `${at === 0 ? "M" : "L"}${fixed(across(hz) * PLOT.width)} ${fixed(y)}`;
    })
    .join("");
}

/** 目盛りの線: 周波数 (100 / 1k / 10k Hz) の横の位置と、±12 dB・±24 dB・0 dB の縦の位置。 */
export const GRID = {
  hz: [100, 1000, 10_000].map((hz) => ({ hz, x: across(hz) * PLOT.width })),
  db: [24, 12, 0, -12, -24].map((db) => ({ db, y: heightOf(db) * PLOT.height })),
};

/** EQ のデバイスか。 */
export const isEq = (device: Device): device is Extract<Device, { kind: "eq" }> => device.kind === "eq";

/** 選択肢が「切・入」の 2 つだけか (バンドのスイッチ)。ボタン 1 つで切り替える。 */
export const isSwitch = (param: ParamId): boolean => choicesOf(param).join(" ") === "disabled enabled";
