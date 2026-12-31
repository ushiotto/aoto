// 音から表を切る欄で選んだことと、それから作る依頼 (`aoto --live table-cut` と同じもの)、答えの読み方。React にも Tauri にも依存しない。
//
// どこを切るかは、アプリが答える (`table_cut` の `dry_run`)。画面は計算しない。答えは、尋ねたときに選んでいたものと一緒に持ち、いま選んでいる
// ものと違えば、古いものとして扱う。
import { TABLE_CUT_LIMITS, WAVE_MOST } from "../parameters";
import type { Asset, Job, TableCutOrder, TableCutReport, TableCycle, TableSource, Track, View } from "../types";
import { jobName } from "./jobs";
import { stated, type Stated } from "./premiseFiles";
import { believedOf, expecting, type TableAskRequest } from "./request";
import { assetOf } from "./sampler";
import { PLOT } from "./waveform";

export interface CutChoices {
  /** 切る音。まだ選んでいなければ null。 */
  source: TableSource | null;
  /** 1 周期の長さの決め方と、それぞれの値 (ほかの決め方を選んでいるあいだも、覚えておく)。 */
  way: TableCycle["type"];
  frames: number;
  note: number;
  waves: number;
  fade: number;
  /** 範囲 (フレーム)。null なら、音の端。 */
  start: number | null;
  end: number | null;
}

/** 欄を開いたときの案。 */
export const FIRST_CUT: CutChoices = {
  source: null,
  way: "pitch",
  frames: 2048,
  note: 45,
  waves: 64,
  fade: TABLE_CUT_LIMITS.fade,
  start: null,
  end: null,
};

/** 選び直したもの。音を替えたら、範囲は端に戻す (前の音の場所には、意味がない)。 */
export const recut = (now: CutChoices, change: Partial<CutChoices>): CutChoices => ({
  ...now,
  ...(change.source === undefined ? {} : { start: null, end: null }),
  ...change,
});

function cycleOf({ way, frames, note }: CutChoices): TableCycle {
  switch (way) {
    case "pitch":
      return { type: "pitch" };
    case "frames":
      return { type: "frames", frames };
    case "note":
      return { type: "note", note };
    default:
      return way satisfies never;
  }
}

/** 決め方の、画面での名前。 */
export const WAYS: Readonly<Record<TableCycle["type"], string>> = {
  pitch: "高さを見つける",
  frames: "フレーム数",
  note: "ノート",
};

/** つなぎ目を混ぜる長さ (1 周期に対する割合) の選択肢。 */
export const FADES: readonly number[] = [0, 0.0625, TABLE_CUT_LIMITS.fade, 0.25, 0.5];
export const fadeLabel = (fade: number): string => (fade === 0 ? "つなぎ目は開いたまま" : `つなぎ目 1/${1 / fade}`);

/** 数の欄に打った、0 以上の整数。読めなければ null。範囲の外は、ここでは断らずに、わけを出す。 */
export const parseCount = (typed: string): number | null => (/^\d{1,9}$/u.test(typed.trim()) ? Number(typed) : null);

/** 選んでいる、プロジェクトの音。ファイルを選んだか、もう無ければ null。 */
export const chosenAsset = ({ project }: View, source: TableSource | null): Asset | null =>
  source?.type === "asset" && typeof source.asset === "object" ? assetOf(project, source.asset.id) : null;

/** ファイルの場所の、名前だけ。 */
export const soundName = (path: string): string => path.split("/").at(-1) ?? path;

/** 選べない値と、そのわけ。どれも選べるなら null。 */
export function cutObjection({ source, way, frames, note, waves, start, end }: CutChoices): string | null {
  if (source === null) return "先に、切る音を選ぶ";
  if (waves < 1 || waves > WAVE_MOST) return `波形の数は 1〜${WAVE_MOST}`;
  const { least, most } = TABLE_CUT_LIMITS;
  if (way === "frames" && (frames < least || frames > most)) return `1 周期は ${least}〜${most} フレーム`;
  if (way === "note" && note > 127) return "ノートは 0〜127";
  return start !== null && end !== null && start >= end ? "範囲の頭を、終わりより前に" : null;
}

function orderOf({ id }: Track, choices: CutChoices): TableCutOrder | null {
  const { source, waves, fade, start, end } = choices;
  if (source === null || cutObjection(choices) !== null) return null;
  return {
    source,
    track: { id },
    ...(start === null ? {} : { start }),
    ...(end === null ? {} : { end }),
    cycle: cycleOf(choices),
    waves,
    fade,
  };
}

/** 切るところと、音の絵を尋ねる。まだ選び終えていなければ null。 */
export function askTable(view: View, track: Track, choices: CutChoices): TableAskRequest | null {
  const order = orderOf(track, choices);
  return (
    order && {
      op: "table_cut",
      order: { ...order, dry_run: true, outline: true },
      expected_document: view.document,
    }
  );
}

/**
 * 選んだとおりに切って、鳴らす。`report` は、見せている答え: 取り込んでいないファイルは、それを読んだときの中身のままのときだけ切る
 * (プロジェクトの音は、見ていた revision で分かる)。
 */
export function cutTable(
  track: Track,
  choices: CutChoices,
  { seen: read }: Pick<TableCutReport, "seen">,
  seen: View,
  now: View,
): Stated | null {
  const order = orderOf(track, choices);
  if (order === null) return null;
  const { source } = order;
  const exact = source.type === "file" && read !== undefined ? { ...source, seen: read } : source;
  return stated({ op: "table_cut", order: { ...order, source: exact }, ...expecting(believedOf(now)) }, seen, now);
}

/** どの音か。プロジェクトの音は、中身が替わっても番号が変わらないので、中身も入れる。 */
const soundKey = (view: View, { source }: CutChoices): string =>
  JSON.stringify([view.document, source, chosenAsset(view, source)?.source.content.sha256]);

/** 何を尋ねたか。同じなら、答えも同じ。 */
export function questionOf(view: View, choices: CutChoices): string {
  const { waves, fade, start, end } = choices;
  return `${soundKey(view, choices)}\n${JSON.stringify([cycleOf(choices), waves, fade, start, end])}`;
}

/** 答えと、その問い。 */
export interface CutAnswer {
  question: string;
  report: TableCutReport;
}

/** いま選んでいる音の答え。別の音のものなら null: その絵も長さも、使えない。 */
export const reportOn = (answer: CutAnswer | null, view: View, choices: CutChoices): TableCutReport | null =>
  answer?.question.startsWith(`${soundKey(view, choices)}\n`) === true ? answer.report : null;

/** 切るところの印 1 つ。`at` は、音の全体での割合。 */
export interface CutMark {
  at: number;
  unpitched: boolean;
  open: boolean;
}

export const marksOf = ({ waves, frames }: TableCutReport): CutMark[] =>
  waves.map(({ start, unpitched, closed }) => ({ at: start / frames, unpitched, open: !closed }));

const MARKS = {
  pitched: { top: 0, bottom: 0.24 },
  unpitched: { top: 0, bottom: 0.12 },
  open: { top: 0.85, bottom: 1 },
} as const;

/** 印の線。高さのはっきりしないものは短く、つなぎ目の開いたものは、下に足をもう 1 本出す。 */
export function marksPath(marks: readonly CutMark[], kind: keyof typeof MARKS): string {
  const { width, height } = PLOT;
  const own = marks.filter((mark) => (kind === "open" ? mark.open : mark.unpitched === (kind === "unpitched")));
  const { top, bottom } = MARKS[kind];
  return own.map(({ at }) => `M${Number((at * width).toFixed(2))} ${top * height}V${bottom * height}`).join("");
}

/** 印の読み: 数と、高さのはっきりしないもの、つなぎ目の開いたもの。 */
export function marksText({ waves, mixed }: TableCutReport): string {
  const unpitched = waves.filter((wave) => wave.unpitched).length;
  const open = waves.filter((wave) => !wave.closed).length;
  return [
    `波形 ${waves.length} 個`,
    ...(unpitched === 0 ? [] : [`${unpitched} 個は、高さがはっきりしないので、決まった長さで切る`]),
    ...(open === 0 ? [] : [`${open} 個は、つなぎ目が開いたまま (鳴らすとうなる)`]),
    ...(mixed ? ["左右は平均する"] : []),
  ].join(" · ");
}

/** ほかの仕事が進んでいて、尋ねることも切ることもできないわけ。空いていれば null。 */
export const whyCutWaits = (job: Job | null): string | null =>
  job === null ? null : `「${jobName(job)}」が終わるのを待っています`;
