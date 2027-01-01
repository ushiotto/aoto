// エンベロープの先の、値の目盛り: 値と高さ (0 から 1)、1 刻み、画面の文字。数の目盛りは、つまみと同じもの (src/logic/paramValue.ts):
// 線は、つまみの目盛りの上でまっすぐなので (周波数は対数)、ここの高さの上でも、まっすぐに描ける。
import type { Envelope, Override, ParamValue } from "../types";
import { descriptor, numberRange, type Gauged } from "./chain";
import { choicesOf } from "./devices";
import { formatPan, stepped } from "./mixer";
import { exact, nudged, parseParam, positionOf, showParam, valueAt, type Shown } from "./paramValue";
import type { Direction } from "./trackCommands";

/** エンベロープの先。トラックは、いつもクリップのあるトラック。ラックのマクロの線もある (CLI から書く。レーンでは、まだ開けない: #241)。 */
export type LaneTarget = Envelope["target"];
/** つまみ 1 つの先: 手と LFO が動かすもの。マクロは、ない。 */
export type KnobTarget = Override["target"];

export interface Scale {
  /** 値の高さ (0 が下)。 */
  heightOf: (value: ParamValue) => number;
  /** 高さ (外は端に寄せる) にある値。`fine` なら、1 桁細かく。 */
  valueAt: (height: number, fine: boolean) => ParamValue;
  /** キー 1 回ぶん動かした値。端で動かないなら null。 */
  nudged: (value: ParamValue, direction: Direction, fine: boolean) => ParamValue | null;
  show: (value: ParamValue) => Shown;
  /** 打ち込む欄に、はじめに入れる文字 (単位なし)。 */
  edit: (value: ParamValue) => string;
  /** 打ち込まれた値。読めなければ null。範囲の外は、直さずに返す (アプリが理由を言って断る)。 */
  read: (typed: string) => ParamValue | null;
  /** 線を引けない値か (範囲の外にある「オフ」)。 */
  isOff: (value: ParamValue) => boolean;
  /** 「オフ」の隣の、範囲の中の値。 */
  besideOff: ParamValue | null;
  /** 「オフ」を除いた範囲の、下と上の端の高さ。 */
  low: number;
  high: number;
  /** 線 (`linear`) を引けるか。引けなければ、どの点も段 (`hold`)。 */
  lines: boolean;
  /** 選ぶ値なら、その一覧。数なら空。 */
  choices: readonly Exclude<ParamValue, number>[];
}

/** 数の先の、目盛りの名前。マクロは位置 (0 から 1)。センドの量は、ストリップの音量と同じ目盛り。 */
export function gaugedOf(target: LaneTarget): Gauged {
  if (target.type === "device_param") return target.param;
  if (target.type === "macro") return "share";
  return target.type === "track_mix" && target.param === "pan" ? "pan" : "level_db";
}

const clampIndex = (index: number, count: number) => Math.min(count - 1, Math.max(0, index));

/** 選ぶ値の目盛り: 選べる順に、同じ間隔で並べる。 */
function choiceScale(choices: Scale["choices"]): Scale {
  const last = Math.max(1, choices.length - 1);
  const placeOf = (value: ParamValue) => choices.findIndex((choice) => choice === value);
  const at = (index: number): ParamValue => choices[clampIndex(index, choices.length)] ?? 0;
  return {
    heightOf: (value) => Math.max(0, placeOf(value)) / last,
    valueAt: (height) => at(Math.round(height * last)),
    nudged(value, direction) {
      const next = at(placeOf(value) + direction);
      return next === value ? null : next;
    },
    show: (value) => ({ text: String(value), full: String(value) }),
    edit: String,
    read: (typed) => choices.find((choice) => choice === typed.trim().toLowerCase()) ?? null,
    isOff: () => false,
    besideOff: null,
    low: 0,
    high: 1,
    lines: false,
    choices,
  };
}

/** パンの打ち方: 画面に出る形 (`L50`、`C`、`R100`) でも、アプリの数 (`-0.5`) でもよい。 */
function readPan(typed: string): number | null {
  const text = typed.trim().toUpperCase();
  if (text === "C") return 0;
  const found = /^(?<side>[LR])\s*(?<amount>\d+(?:\.\d+)?)$/u.exec(text)?.groups;
  if (found === undefined) return parseParam("pan", typed);
  return ((found["side"] === "L" ? -1 : 1) * Number(found["amount"])) / 100;
}

/** パンの、丸めていない書き方 (`R12.3`)。読み戻すと、同じ値になる。 */
function exactPan(pan: number): string {
  const amount = Number((exact(Math.abs(pan)) * 100).toPrecision(9));
  const text = amount === 0 ? "C" : `${pan < 0 ? "L" : "R"}${amount}`;
  return Math.fround(readPan(text) ?? NaN) === Math.fround(pan) ? text : String(exact(pan));
}

function numberScale(param: Gauged, lines: boolean): Scale {
  const range = numberRange(param);
  if (range === null) throw new Error(`${param} は、数のパラメータではありません`);
  const { min, max, off } = range;
  const numberOf = (value: ParamValue) => (typeof value === "number" ? value : min);
  return {
    heightOf: (value) => positionOf(param, numberOf(value)),
    valueAt: (height, fine) => valueAt(param, height, fine),
    // パンのふつうの 1 刻みは、ミキサーの − / ＋ と同じ。
    nudged: (value, direction, fine) =>
      param === "pan" && !fine
        ? stepped(param, numberOf(value), direction)
        : nudged(param, numberOf(value), direction, fine),
    show(value) {
      if (param !== "pan") return showParam(param, numberOf(value));
      return { text: formatPan(numberOf(value)), full: exactPan(numberOf(value)) };
    },
    edit(value) {
      if (off !== null && value === off) return "off";
      return param === "pan" ? exactPan(numberOf(value)) : String(exact(numberOf(value)));
    },
    read: (typed) => (param === "pan" ? readPan(typed) : parseParam(param, typed)),
    isOff: (value) => off !== null && value === off,
    besideOff: off === null ? null : (nudged(param, off, 1, false) ?? nudged(param, off, -1, false)),
    low: positionOf(param, min),
    high: positionOf(param, max),
    lines,
    choices: [],
  };
}

function newScale(target: LaneTarget): Scale {
  if (target.type !== "device_param") return numberScale(gaugedOf(target), true);
  const choices = choicesOf(target.param);
  if (choices.length > 0) return choiceScale(choices);
  return numberScale(target.param, descriptor(target.param).automation === "linear");
}

const scales = new Map<Gauged, Scale>();
/** 先の目盛り。同じ種類の先には、いつも同じものを返す (絵を作り直すかを、これで決められる)。 */
export function scaleOf(target: LaneTarget): Scale {
  const name = gaugedOf(target);
  const made = scales.get(name) ?? newScale(target);
  scales.set(name, made);
  return made;
}

/** Command に書く値: アプリの持つ 32-bit の数を、CLI の行でも短く読める形にする (指す値は同じ)。 */
export const plain = (value: ParamValue): ParamValue => (typeof value === "number" ? exact(value) : value);
