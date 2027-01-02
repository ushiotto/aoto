// パラメータの値と、つまみの位置 (0 から 1)・画面の文字との変換。範囲・単位・目盛りは、どれも生成された表 (src/parameters.ts) から読む。
import type { Unit } from "../types";
import { clamp, descriptor, gaugeOf, isClipPlace, isDeviceParam, numberRange, type Gauged } from "./chain";
import { percentEdit, typedPercent } from "./percent";
import type { Direction } from "./trackCommands";

/**
 * 「オフ」を持つパラメータの、つまみの端に取るオフの幅。オフは、いちばん効かない値の隣に置く: クラッシャーは、いちばん細かい値の隣
 * (右端)、時間は、いちばん短い値の隣 (左端)。
 */
const OFF_SHARE = 0.06;
const offAtTop = (param: Gauged) => gaugeOf(param).unit !== "ms";

const UNITS: Readonly<Record<Unit, string>> = {
  db: "dB",
  hz: "Hz",
  bits: "bit",
  ms: "ms",
  cents: "cent",
  seconds: "s",
  semitones: "st",
  none: "",
};

/** 単位の、画面での書き方。単位のないものは空。 */
export const unitText = (unit: Unit): string => UNITS[unit];

/**
 * アプリが持っている値 (32-bit float) を書く、いちばん短い 10 進の数。CLI (`aoto show`) が出すのと同じ数になる:
 * 0.7071067690849304 (32-bit の値をそのまま広げたもの) は 0.70710677。
 */
export function exact(value: number): number {
  for (let digits = 1; digits <= 9; digits += 1) {
    const short = Number(value.toPrecision(digits));
    if (Math.fround(short) === Math.fround(value)) return short;
  }
  return value;
}

/** 数のパラメータの範囲。選ぶパラメータに呼んだら、組み立ての間違い。 */
function range(param: Gauged) {
  const found = numberRange(param);
  if (found === null) throw new Error(`${param} は、数のパラメータではありません`);
  return found;
}

const isLogarithmic = (param: Gauged) => gaugeOf(param).scaling === "logarithmic";
const isInteger = (param: Gauged) => {
  if (!isDeviceParam(param)) return false;
  const { range: limits } = descriptor(param);
  return "integer" in limits && limits.integer;
};

/**
 * 音の中の場所を指すパラメータの、小数の桁とキー 1 回の刻み (ふつう、細かく)。ほかの割合より細かい: 1 は、音 1 本の長さ
 * (数分のこともある)。
 */
const PLACE = { digits: [3, 5], step: [0.01, 0.001] } as const;
const SHARE = { digits: [2, 3], step: [0.05, 0.01] } as const;
/** オーディオクリップの場所は、フレームで持つ。10 分の音でも、細かいほうの桁が 1 ms より細かい。 */
const CLIP_PLACE = { digits: [4, 6], step: [0.01, 0.001] } as const;
/** 半音。 */
const SEMITONES = { digits: [0, 1], step: [1, 0.1] } as const;
const PLACES: ReadonlySet<Gauged> = new Set(["smp_start", "smp_end", "smp_loop_start", "smp_loop_end"]);
function shareOf(param: Gauged) {
  if (isClipPlace(param)) return CLIP_PLACE;
  if (param === "clip_transpose") return SEMITONES;
  return PLACES.has(param) ? PLACE : SHARE;
}
/** 1 dB・1 ms・1 セントの刻みで動かすパラメータ (ほかの、対数でない数は 0 から 1 の割合)。 */
const isInUnits = (param: Gauged) => ["db", "ms", "cents"].includes(gaugeOf(param).unit);

/** ドラッグで選べる値にそろえる。`fine` なら、1 桁細かく。周波数と Q は有効数字、ほかは小数の桁でそろえる。 */
export function rounded(param: Gauged, value: number, fine: boolean): number {
  const extra = fine ? 1 : 0;
  if (isInteger(param)) return clamp(param, Math.round(value));
  if (isLogarithmic(param)) return clamp(param, Number(value.toPrecision(3 + extra)));
  const digits = isInUnits(param) ? 1 + extra : shareOf(param).digits[extra];
  // `+ 0` で、-0 を 0 にする。
  return clamp(param, Number(value.toFixed(digits)) + 0);
}

/** 値の、つまみの上での位置 (0 から 1)。周波数と Q は対数の目盛り。 */
export function positionOf(param: Gauged, value: number): number {
  const { min, max, off } = range(param);
  if (value === off) return offAtTop(param) ? 1 : 0;
  const inside = Math.min(max, Math.max(min, value));
  const share = isLogarithmic(param) ? Math.log(inside / min) / Math.log(max / min) : (inside - min) / (max - min);
  if (off === null) return share;
  return share * (1 - OFF_SHARE) + (offAtTop(param) ? 0 : OFF_SHARE);
}

/** つまみの位置 (0 から 1。外は端に寄せる) にある値。 */
export function valueAt(param: Gauged, position: number, fine: boolean): number {
  const { min, max, off } = range(param);
  const at = Math.min(1, Math.max(0, position));
  // オフの端から測った位置。
  const away = offAtTop(param) ? 1 - at : at;
  if (off !== null && away < OFF_SHARE / 2) return off;
  const inside = Math.max(0, (away - OFF_SHARE) / (1 - OFF_SHARE));
  const above = offAtTop(param) ? 1 - inside : inside;
  const share = off === null ? at : above;
  return rounded(param, isLogarithmic(param) ? min * (max / min) ** share : min + share * (max - min), fine);
}

/**
 * キー 1 回ぶん動かした値 (`fine` なら細かく)。端で動かないときは null。オフは、端の値の 1 つ外。割合で動くものは、`least` より小さくは動かない。
 */
export function nudged(param: Gauged, now: number, direction: Direction, fine: boolean, least = 0): number | null {
  const { min, max, off } = range(param);
  const [edge, outward] = offAtTop(param) ? [max, 1] : [min, -1];
  if (now === off) return direction === outward ? null : edge;
  if (off !== null && now === edge && direction === outward) return off;
  const current = exact(now);
  const extra = fine ? 1 : 0;
  let moved = current;
  if (isInteger(param)) moved += direction;
  else if (isLogarithmic(param)) moved *= 2 ** (direction / (fine ? 48 : 6));
  else if (isInUnits(param)) moved += direction * (fine ? 0.1 : 1);
  else moved += direction * Math.max(shareOf(param).step[extra], least);
  const next = rounded(param, moved, fine);
  return next === current ? null : next;
}

/** つまみの端から端までの、幅を測る位置。 */
const PLACES_ALONG = Array.from({ length: 65 }, (_, at) => at / 64);

/** 画面に出す値。 */
export interface Shown {
  /** 欄に出す文字 (`440 Hz`)。桁が多くて丸めたときは、頭に ≈ が付く。 */
  text: string;
  /** 丸めていない値と単位。CLI が出すのと同じ数。ツールチップと読み上げに使う。 */
  full: string;
}

/** 打ち込む欄に、はじめに入れる文字。マクロの位置は % で打つ。 */
export const editText = (param: Gauged, value: number): string =>
  param === "share" ? percentEdit(value) : String(exact(value));

export function showParam(param: Gauged, value: number): Shown {
  if (param === "share") return { text: `${Math.round(value * 100)} %`, full: `${percentEdit(value)} %` };
  if (value === range(param).off) return { text: "off", full: "off" };
  const unit = UNITS[gaugeOf(param).unit];
  const withUnit = (number: number) => (unit === "" ? String(number) : `${number} ${unit}`);
  const real = exact(value);
  const short = rounded(param, real, true);
  return { text: short === real ? withUnit(real) : `≈${withUnit(short)}`, full: withUnit(real) };
}

/** 位置 `at` のつまみの、線が動かしているあいだの文字。 */
const runningText = (param: Gauged, value: number): string => {
  if (param === "share" || value === range(param).off) return showParam(param, value).text;
  const short = rounded(param, value, false);
  const digits = isInUnits(param) ? 1 : shareOf(param).digits[0];
  const text = isInteger(param) || isLogarithmic(param) ? String(short) : short.toFixed(digits);
  const unit = UNITS[gaugeOf(param).unit];
  return unit === "" ? text : `${text} ${unit}`;
};

/** パラメータごとの、いちばん長い文字の長さ。値によらないので、1 度だけ測る。 */
const widths = new Map<Gauged, number>();
function widthOf(param: Gauged): number {
  const known = widths.get(param);
  if (known !== undefined) return known;
  const width = Math.max(...PLACES_ALONG.map((at) => runningText(param, valueAt(param, at, false)).length));
  widths.set(param, width);
  return width;
}

/**
 * 線が動かしているつまみに出す文字と、その幅 (文字の数)。いつも丸めてあるので、≈ は付けない。桁をそろえ、幅は、つまみのどこにあっても
 * 同じ: 曲が進むあいだ、数が跳ばない。
 */
export const showRunning = (param: Gauged, value: number): { text: string; width: number } => ({
  text: runningText(param, value),
  width: widthOf(param),
});

/**
 * 打ち込まれた値。単位は書いても書かなくてもよい (`1200`、`1.2k`、`-6 dB`、`off`)。数として読めなければ null。
 * 範囲の外の数は、直さずに返す: CLI と同じく、アプリが理由を言って断る。
 */
export function parseParam(param: Gauged, typed: string): number | null {
  if (param === "share") return typedPercent(typed);
  const text = typed.trim().toLowerCase();
  const { off } = range(param);
  if (text === "off") return off;
  const found = /^(?<number>[+-]?(?:\d+\.?\d*|\.\d+))\s*(?<kilo>k?)(?<unit>[a-z]*)$/u.exec(text)?.groups;
  if (found === undefined) return null;
  const unit = UNITS[gaugeOf(param).unit].toLowerCase();
  if (found["unit"] !== "" && found["unit"] !== unit) return null;
  if (found["kilo"] === "k" && unit !== "hz") return null;
  return Number(found["number"]) * (found["kilo"] === "k" ? 1000 : 1);
}

/** つまみの塗りの長さ (CSS の百分率)。 */
export const fillOf = (param: Gauged, value: number): string => `${Math.round(positionOf(param, value) * 1000) / 10}%`;

/** つまみの上に置く、幅 6 px の印の、まん中の位置。端でも、枠の中に収まる。 */
export const markOn = (param: Gauged, value: number): string => `clamp(3px, ${fillOf(param, value)}, calc(100% - 3px))`;

/** 読み上げに使う、つまみの範囲。オフのあるパラメータは、オフの値も範囲に入れる。 */
export function spokenRange(param: Gauged): { min: number; max: number } {
  const { min, max, off } = range(param);
  return off === null ? { min, max } : { min: Math.min(min, off), max: Math.max(max, off) };
}
/** 読み上げる値。ファイルの外へはみ出した場所も、範囲の中で言う (本当の場所は、`aria-valuetext` にある)。 */
export function spokenNow(param: Gauged, value: number): number {
  const { min, max } = spokenRange(param);
  return Math.min(max, Math.max(min, value));
}
