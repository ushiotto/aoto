// 曲のテンポと拍子。どちらも、どこの (何拍めの) ものかを言わないと読めない。DOM に依存しない。
//
// いまは曲に 1 つずつだが、途中で変わるようになる (#306)。そのとき、位置を言わずに 1 つの値を使っていたところは、黙って間違える。
// だから、画面のプロジェクト (`Project`) では、テンポと拍子は {@link Timed}: 計算にも表示にも、そのままでは使えない。
// 開けるのは、このファイルだけ。Rust の `Project::time` と `tempo_at_start` にあたる。
import type { Project, TimeSignature } from "../types";

const hidden: unique symbol = Symbol("位置を言わないと読めない");
/** 位置を言わないと読めない値。アプリから届いた値は、そのまま入る。 */
export type Timed<Value> = Value | { readonly [hidden]: never };

/** 曲の拍子。小節をまたぐ計算 (目盛り、小節の頭、位置の表示) は、これを受け取る。 */
export interface SongMeter {
  readonly atStart: TimeSignature;
  /** 途中で変わるところ。始まる順。 */
  readonly later: readonly SignatureStretch[];
}

/** 拍 `start` から先の拍子。変わるところは、いつも小節の頭。 */
export interface SignatureStretch {
  readonly start: number;
  /** 始まりの小節の番号 (1 始まり)。 */
  readonly bar: number;
  readonly signature: TimeSignature;
}

type Timing = Pick<Project, "tempo">;
interface Barred {
  transport: Pick<Project["transport"], "time_signature">;
}

/** 曲の頭のテンポ。曲の頭そのものと、曲に置かれていないもの (スロットのクリップ) にだけ使う。 */
export const tempoAtStart = ({ tempo }: Timing): number => (typeof tempo === "number" ? tempo : tempo[hidden]);

/**
 * 曲のどこでも同じだと当てにするテンポ。途中で変えられるようになる前に、使うところと一緒に消す。
 */
export const tempoOfTheWholeSong = tempoAtStart;

/** `beat` 拍めのテンポ。 */
export const tempoAt = (project: Timing, _beat: number): number => tempoAtStart(project);

/** 曲の頭の拍子。使ってよいところは {@link tempoAtStart} と同じ。 */
export const signatureAtStart = ({ transport: { time_signature: own } }: Barred): TimeSignature =>
  hidden in own ? own[hidden] : own;

/** 1 小節の長さ (拍)。 */
const barLength = ({ numerator, denominator }: TimeSignature): number => (numerator * 4) / denominator;

/** 途中で変わらない拍子。 */
export const steady = (atStart: TimeSignature): SongMeter => ({ atStart, later: [] });

/** `atStart` で始まり、`changes` (始まる順) のそれぞれの拍で変わる拍子。前の小節は、途中でも、そこで終わる。 */
export function changing(
  atStart: TimeSignature,
  changes: readonly Pick<SignatureStretch, "start" | "signature">[],
): SongMeter {
  const later: SignatureStretch[] = [];
  let last: SignatureStretch = { start: 0, bar: 1, signature: atStart };
  for (const { start, signature } of changes) {
    last = { start, bar: last.bar + Math.ceil((start - last.start) / barLength(last.signature)), signature };
    later.push(last);
  }
  return { atStart, later };
}

const meters = new WeakMap<TimeSignature, { changes: Project["signatures"]; meter: SongMeter }>();
/**
 * `project` の拍子。プロジェクトを丸ごと受け取る: 途中の変化は、ないときは届かないので、一部だけを渡すと、黙って落とす。
 * 同じ拍子からは、いつも同じものを返す: 描き直しても、effect は動き直さない。
 */
export function meterOf(project: Project): SongMeter {
  const own = signatureAtStart(project);
  const { signatures: changes } = project;
  const known = meters.get(own);
  if (known !== undefined && known.changes === changes) return known.meter;
  const later = (changes ?? []).map(({ at, signature }) => ({ start: at, signature }));
  const meter = later.length === 0 ? steady(own) : changing(own, later);
  meters.set(own, { changes, meter });
  return meter;
}

const same = (a: TimeSignature, b: TimeSignature) => a.numerator === b.numerator && a.denominator === b.denominator;

/** 同じ拍子の曲か。 */
export const sameMeter = (a: SongMeter, b: SongMeter): boolean =>
  same(a.atStart, b.atStart) &&
  a.later.length === b.later.length &&
  a.later.every(({ start, signature }, at) => {
    const other = b.later[at];
    return other?.start === start && same(other.signature, signature);
  });

/** `beat` を含む、拍子の変わらないひと続き。 */
export const stretchAt = ({ atStart, later }: SongMeter, beat: number): SignatureStretch =>
  later.findLast(({ start }) => start <= beat) ?? { start: 0, bar: 1, signature: atStart };

/** `beat` を含む小節の拍子。 */
export const signatureAt = (meter: SongMeter, beat: number): TimeSignature => stretchAt(meter, beat).signature;

/** `beat` を含む小節の番号 (1 始まり) と、その頭の拍。 */
export function barHolding(meter: SongMeter, beat: number): { bar: number; start: number } {
  const { start, bar, signature } = stretchAt(meter, beat);
  const gone = Math.floor((beat - start) / barLength(signature));
  return { bar: bar + gone, start: start + gone * barLength(signature) };
}
