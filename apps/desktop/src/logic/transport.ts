// トランスポート (再生・停止、拍子、ループ、メトロノーム) を画面から動かすときの Command と、位置の書き方。DOM に依存しない。
// キーボードから実行する操作も、ここの Action をそのまま使う (キーの割り当ては src/logic/keymap.ts が持つ)。
import type { BarBeatTick, SongPosition, TimeSignature } from "../types";
import type { Intent, ScreenCommand } from "./action";
import type { Texts } from "./draft";
import type { Direction } from "./trackCommands";
import { signatureAtStart, stretchAt, type SongMeter } from "./timed";

/** 再生を始める。再生中なら、いまの位置から鳴らし直す。 */
export const START: ScreenCommand = { type: "transport_start" };

/** 再生を止める (位置は残る)。止まっているときは、位置を頭に戻す。 */
export const STOP: ScreenCommand = { type: "transport_stop" };

/**
 * 止まっていれば始め、再生中なら止める。どちらにするかは、アプリが実行するときに決める: 画面が送り分けると、
 * 答えの前に 2 度押したとき、同じ向きを 2 度送る。
 */
export const TOGGLE: ScreenCommand = { type: "transport_toggle" };

/** ループの入・切を、いまの逆にする。 */
export const toggleLoop: Intent = (project) => ({
  type: "loop_set_enabled",
  enabled: !project.transport.loop.enabled,
});

/** パンチの入・切を、いまの逆にする。 */
export const togglePunch: Intent = (project) => ({
  type: "punch_set_enabled",
  enabled: !project.transport.punch.enabled,
});

/** メトロノームの入・切を、いまの逆にする。 */
export const toggleClick: Intent = (project) => ({
  type: "metronome_set_enabled",
  enabled: !project.transport.metronome.enabled,
});

/** メトロノームの音量を 1 dB 動かす (範囲の外は、アプリが断る)。 */
export const stepClickLevel =
  (direction: Direction): Intent =>
  (project) => ({ type: "metronome_set_level", db: project.transport.metronome.level_db + direction });

/**
 * カウントインの小節数を 1 動かす (多すぎれば、アプリが断る)。0 (数えない) より下は、依頼に書けない
 * (0 以上の整数) ので、何も送らない。
 */
export const stepCountIn =
  (direction: Direction): Intent =>
  (project) => {
    const bars = project.transport.metronome.count_in_bars + direction;
    return bars < 0 ? null : { type: "count_in_set", bars };
  };

/** メトロノームの音量の表示 (dB。小数は 1 桁まで)。 */
export const formatLevel = (db: number): string => String(Number(db.toFixed(1)));

/** カウントインの小節数の表示。0 は数えない。 */
export const formatCountIn = (bars: number): string => (bars === 0 ? "off" : String(bars));

/** 拍子の分母に選べる値 (2 の累乗。`aoto_core::TimeSignature`)。 */
export const DENOMINATORS = ["1", "2", "4", "8", "16", "32", "64"] as const;
export type Denominator = (typeof DENOMINATORS)[number];

/** 拍子の分子を 1 動かす (範囲の外は、アプリが断る)。 */
export const stepNumerator =
  (direction: Direction): Intent =>
  (project) => ({
    type: "time_signature_set",
    numerator: signatureAtStart(project).numerator + direction,
    denominator: signatureAtStart(project).denominator,
  });

/** 拍子の分母を選ぶ。 */
export const setDenominator =
  (denominator: Denominator): Intent =>
  (project) => ({
    type: "time_signature_set",
    numerator: signatureAtStart(project).numerator,
    denominator: Number(denominator),
  });

/** 画面に出す分母 (選択肢にない値は、ファイルにも書けない)。 */
export function denominatorOf(signature: TimeSignature): Denominator {
  return DENOMINATORS.find((choice) => Number(choice) === signature.denominator) ?? "4";
}

/** 1 拍 (4 分音符) を分ける数 (位置の tick)。 */
const TICKS = 480;

/**
 * 入力欄に書いた位置を読む: `3:2:120` / `3:2` (小節:拍:tick。小節と拍は 1 始まり) か、曲の頭からの拍 (`9.5`)。
 * CLI の書き方と同じ (`aoto_core::SongPosition`。答え合わせ: src/test/positions.test.ts)。読めなければ null。範囲は、アプリが確かめる。
 */
export function parsePosition(text: string): SongPosition | null {
  const typed = text.trim();
  if (/^\d+(\.\d+)?$/u.test(typed)) return Number(typed);
  const parts = /^(\d+):(\d+)(?::(\d+))?$/u.exec(typed);
  if (parts === null) return null;
  const [, bar, beat, tick = "0"] = parts;
  return { bar: Number(bar), beat: Number(beat), tick: Number(tick) };
}

/** 拍子の「拍」(分母の音符) の長さを、tick で。 */
const unitTicks = (signature: TimeSignature) => (TICKS * 4) / signature.denominator;

/** `小節:拍:tick` の文字。tick は、いつも 3 桁 (位置が動いているあいだ、幅が変わらない)。 */
export const placeText = ({ bar, beat, tick }: BarBeatTick): string =>
  `${String(bar)}:${String(beat)}:${String(tick).padStart(3, "0")}`;

/**
 * 曲の頭からの拍を、いまの拍子の `小節:拍:tick` で書く (`aoto_core::BarBeatTick` と同じ読み方。答え合わせ: src/test/positions.test.ts)。
 * tick に満たない端数は切り捨てる。
 */
export function formatPosition(beats: number, meter: SongMeter): string {
  // 2 進の小数の誤差で、tick ちょうどの値が 1 つ下に落ちないようにする (0.1 拍 = 48 tick)。
  const { start, bar: first, signature } = stretchAt(meter, beats + 1e-6 / TICKS);
  const ticks = Math.floor(Math.max(0, beats - start) * TICKS + 1e-6);
  const unit = unitTicks(signature);
  const bar = unit * signature.numerator;
  const inBar = ticks % bar;
  const tick = Math.floor(inBar % unit);
  return placeText({ bar: Math.floor(ticks / bar) + first, beat: Math.floor(inBar / unit) + 1, tick });
}

/**
 * ループの範囲の、書き換えた側だけを、書いた位置にする。どちらかが読めなければ null (何も送らない)。書き換えていない側は、送る直前の
 * 範囲のまま (欄の表示は tick に切り捨ててあるので、読み直すと、ずれる)。
 * 小節:拍 で書いた位置は、アプリが、そのときの拍子で拍に直す。
 */
export function setLoopRange(texts: Texts<"from" | "to">): Intent | null {
  const typed = parseRange(texts);
  return (
    typed &&
    (({ transport: { loop } }) => ({ type: "loop_set", start: typed.from ?? loop.start, end: typed.to ?? loop.end }))
  );
}

/** パンチの範囲の、書き換えた側だけを変える。読み方は {@link setLoopRange} と同じ。 */
export function setPunchRange(texts: Texts<"from" | "to">): Intent | null {
  const typed = parseRange(texts);
  return (
    typed &&
    (({ transport: { punch } }) => ({
      type: "punch_set",
      start: typed.from ?? punch.start,
      end: typed.to ?? punch.end,
    }))
  );
}

/** 書き換えた側の位置。どちらかが読めなければ null。 */
function parseRange({ from, to }: Texts<"from" | "to">): { from?: SongPosition; to?: SongPosition } | null {
  const start = from === undefined ? undefined : parsePosition(from);
  const end = to === undefined ? undefined : parsePosition(to);
  if (start === null || end === null) return null;
  return { ...(start !== undefined && { from: start }), ...(end !== undefined && { to: end }) };
}

/** 拍子の書き方 (`7/8`)。 */
export const formatSignature = (signature: TimeSignature) => `${signature.numerator}/${signature.denominator}`;
