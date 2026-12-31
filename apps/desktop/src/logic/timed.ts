// 曲のテンポと拍子。どちらも、どこの (何拍めの) ものかを言わないと読めない。DOM に依存しない。
//
// いまは曲に 1 つずつだが、途中で変わるようになる (#306)。そのとき、位置を言わずに 1 つの値を使っていたところは、黙って間違える。
// だから、画面のプロジェクト (`Project`) では、テンポと拍子は {@link Timed}: 計算にも表示にも、そのままでは使えない。
// 開けるのは、このファイルだけ。Rust の `Project::time` と `tempo_at_start` にあたる。
import type { Project, TimeSignature } from "../types";

declare const hidden: unique symbol;
/** 位置を言わないと読めない値。アプリから届いた値は、そのまま入る。 */
export type Timed<Value> = Value | { readonly [hidden]: never };

/** 曲の拍子。小節をまたぐ計算 (目盛り、小節の頭、位置の表示) は、これを受け取る。 */
export interface SongMeter {
  readonly atStart: TimeSignature;
}

type Timing = Pick<Project, "tempo">;
interface Barred {
  transport: Pick<Project["transport"], "time_signature">;
}

const FOUR_FOUR: TimeSignature = { numerator: 4, denominator: 4 };

/** 曲の頭のテンポ。曲の頭そのものと、曲に置かれていないもの (スロットのクリップ) にだけ使う。 */
export const tempoAtStart = ({ tempo }: Timing): number => (typeof tempo === "number" ? tempo : 0);

/**
 * 曲のどこでも同じだと当てにするテンポ。途中で変えられるようになる前に、使うところと一緒に消す (Rust の
 * `Project::tempo_of_the_whole_song` と同じ)。
 */
export const tempoOfTheWholeSong = tempoAtStart;

/** `beat` 拍めのテンポ。 */
export const tempoAt = (project: Timing, _beat: number): number => tempoAtStart(project);

/** 曲の頭の拍子。使ってよいところは {@link tempoAtStart} と同じ。 */
export const signatureAtStart = ({ transport: { time_signature: own } }: Barred): TimeSignature =>
  "numerator" in own ? own : FOUR_FOUR;

/** 途中で変わらない拍子。 */
export const steady = (atStart: TimeSignature): SongMeter => ({ atStart });

/** 同じ拍子からは、いつも同じものを返す: 描き直しても、effect は動き直さない。 */
const meters = new WeakMap<TimeSignature, SongMeter>();
export function meterOf(project: Barred): SongMeter {
  const own = signatureAtStart(project);
  const made = meters.get(own) ?? steady(own);
  meters.set(own, made);
  return made;
}

/** 同じ拍子の曲か。 */
export const sameMeter = ({ atStart: a }: SongMeter, { atStart: b }: SongMeter): boolean =>
  a.numerator === b.numerator && a.denominator === b.denominator;

/** `beat` を含む小節の拍子。 */
export const signatureAt = ({ atStart }: SongMeter, _beat: number): TimeSignature => atStart;
