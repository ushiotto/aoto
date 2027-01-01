// 途中で変わる曲のテンポ: 拍と時間の換算と、鳴らし続けたときにいる拍。Rust の `Tempo` (crates/aoto-core/src/song_time.rs) と、ループを
// 折り返すエンジンの時計にあたる。どちらも `SONG_PLACES` の表と突き合わせる (songTempo.test.ts)。DOM に依存しない。
import type { Project, TempoChange } from "../types";
import { tempoAtStart } from "./timed";

/** 拍 `start` から先のテンポ。 */
interface TempoStretch {
  readonly start: number;
  /** 曲の頭から、そこまでの時間 (ミリ秒)。 */
  readonly ms: number;
  readonly bpm: number;
}

/** 曲のテンポ。はじめのものは、曲の頭から。始まる順。 */
export type SongTempo = readonly [TempoStretch, ...TempoStretch[]];

const MINUTE_MS = 60_000;

/** `atStart` で始まり、`changes` (始まる順) のそれぞれの拍で変わるテンポ。 */
export function songTempo(atStart: number, changes: readonly { at: number; bpm: number }[] = []): SongTempo {
  const song: [TempoStretch, ...TempoStretch[]] = [{ start: 0, ms: 0, bpm: atStart }];
  let [last] = song;
  for (const { at, bpm } of changes) {
    last = { start: at, ms: last.ms + ((at - last.start) * MINUTE_MS) / last.bpm, bpm };
    song.push(last);
  }
  return song;
}

/** 途中のテンポの変化。ないときは届かない。プロジェクトを丸ごと受け取る: 一部だけを渡すと、黙って落とす。 */
export const tempoChangesOf = ({ tempos }: Project): readonly TempoChange[] => tempos ?? [];

const same = (song: SongTempo, atStart: number, changes: readonly TempoChange[]): boolean =>
  song[0].bpm === atStart &&
  song.length === changes.length + 1 &&
  changes.every(({ at, bpm }, index) => song[index + 1]?.start === at && song[index + 1]?.bpm === bpm);

let known = songTempo(120);
/** `project` のテンポ。同じテンポなら、いつも同じものを返す: 描き直しても、effect は動き直さない。 */
export function tempoOf(project: Project): SongTempo {
  const [bpm, changes] = [tempoAtStart(project), tempoChangesOf(project)];
  if (!same(known, bpm, changes)) known = songTempo(bpm, changes);
  return known;
}

/** 2 つの並びが同じか。 */
export const sameTempoChanges = (a: readonly TempoChange[], b: readonly TempoChange[]): boolean =>
  a.length === b.length && a.every(({ at, bpm }, index) => b[index]?.at === at && b[index].bpm === bpm);
/** テンポの変化が、どちらの中身でも同じか。 */
export const sameTempos = (seen: Project, now: Project): boolean =>
  sameTempoChanges(tempoChangesOf(seen), tempoChangesOf(now));

/** 曲の頭から `beat` 拍までの時間 (ミリ秒)。 */
export function msTo(song: SongTempo, beat: number): number {
  const { start, ms, bpm } = song.findLast((own) => own.start <= beat) ?? song[0];
  return ms + ((beat - start) * MINUTE_MS) / bpm;
}

/** 拍 `at` で鳴るテンポ (BPM)。 */
export const bpmAt = (song: SongTempo, at: number): number => (song.findLast((own) => own.start <= at) ?? song[0]).bpm;

/** 拍 `at` のテンポのままで、`beats` 拍の時間 (ミリ秒)。 */
export const msFor = (song: SongTempo, at: number, beats: number): number => (beats * MINUTE_MS) / bpmAt(song, at);

/** 曲の頭から `time` ミリ秒たったところの拍。 */
function beatAt(song: SongTempo, time: number): number {
  const { start, ms, bpm } = song.findLast((own) => own.ms <= time) ?? song[0];
  return start + ((time - ms) / MINUTE_MS) * bpm;
}

/** 拍 `from` から鳴らし続けたときの、進む拍と時間 (ミリ秒) の対応。 */
export const timeFrom = (song: SongTempo, from: number) => ({
  beatsIn: (ms: number): number => beatAt(song, msTo(song, from) + ms) - from,
  msOf: (beats: number): number => msTo(song, from + beats) - msTo(song, from),
});

/** 拍 `from` から `ms` ミリ秒鳴らしたところの拍。折り返さない。 */
const straight = (song: SongTempo, from: number, ms: number): number =>
  // 変わらない曲は、受け取った位置に足すだけ: 曲の頭から測り直すと、端数が変わる。
  song.length === 1 ? from + (ms / MINUTE_MS) * song[0].bpm : beatAt(song, msTo(song, from) + ms);

/**
 * 拍 `from` から `ms` ミリ秒鳴らしたところ。`turns` は、折り返す範囲: `from` が終わりより手前なら、終わりで始まりへ折り返す
 * (終わりは範囲の外)。`unwrapped` は、折り返さずに数えた拍: 進んだ長さは、越えたところのテンポのまま。
 */
export function placeAfter(
  song: SongTempo,
  from: number,
  ms: number,
  turns: { start: number; end: number } | null,
): { beats: number; unwrapped: number } {
  const ahead = straight(song, from, ms);
  const length = turns === null ? 0 : turns.end - turns.start;
  if (turns === null || length <= 0 || from >= turns.end || ahead < turns.end) {
    return { beats: ahead, unwrapped: ahead };
  }
  if (song.length === 1) return { beats: turns.start + ((ahead - turns.end) % length), unwrapped: ahead };
  const [start, end] = [msTo(song, turns.start), msTo(song, turns.end)];
  const over = ms - (end - msTo(song, from));
  const laps = Math.floor(over / (end - start));
  const beats = straight(song, turns.start, over - laps * (end - start));
  return { beats, unwrapped: turns.end + laps * length + (beats - turns.start) };
}
