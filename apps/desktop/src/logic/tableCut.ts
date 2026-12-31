// 音から表を切る欄で選んだことと、それから作る依頼 (`aoto --live table-cut` と同じもの)、答えの読み方。React にも Tauri にも依存しない。
//
// どこを切るかは、アプリが答える (`table_cut` の `dry_run`)。画面は計算しない。答えは、尋ねたときに選んでいたものと一緒に持ち、いま選んでいる
// ものと違えば、古いものとして扱う。
import { TABLE_CUT_LIMITS, WAVE_MOST } from "../parameters";
import type { Job, TableCutOrder, TableCutReport, TableCycle, TableSource, Track, View } from "../types";
import { jobName } from "./jobs";
import { stated, type Stated } from "./premiseFiles";
import { believedOf, expecting, type TableAskRequest } from "./request";
import { assetOf } from "./sampler";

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

/** 選べない値と、そのわけ。どれも選べるなら null。 */
export function cutObjection({ source, way, frames, waves, start, end }: CutChoices): string | null {
  if (source === null) return "先に、切る音を選ぶ";
  if (waves < 1 || waves > WAVE_MOST) return `波形の数は 1〜${WAVE_MOST}`;
  const { least, most } = TABLE_CUT_LIMITS;
  if (way === "frames" && (frames < least || frames > most)) return `1 周期は ${least}〜${most} フレーム`;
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

/** 選んだとおりに切って、鳴らす。 */
export function cutTable(track: Track, choices: CutChoices, seen: View, now: View): Stated | null {
  const order = orderOf(track, choices);
  return order && stated({ op: "table_cut", order, ...expecting(believedOf(now)) }, seen, now);
}

/** 何を尋ねたか。同じなら、答えも同じ。プロジェクトの音は、中身が替わっても番号が変わらないので、中身も入れる。 */
export function questionOf({ document, project }: View, choices: CutChoices): string {
  const { source } = choices;
  const own = source?.type === "asset" && typeof source.asset === "object" ? assetOf(project, source.asset.id) : null;
  return JSON.stringify([
    document,
    source,
    own?.source.content.sha256,
    cycleOf(choices),
    choices.waves,
    choices.fade,
    choices.start,
    choices.end,
  ]);
}

/** 答えと、その問い。 */
export interface CutAnswer {
  question: string;
  report: TableCutReport;
}

/** 切るところの印 1 つ。`at` は、音の全体での割合。 */
export interface CutMark {
  at: number;
  unpitched: boolean;
  open: boolean;
}

export const marksOf = ({ waves, frames }: TableCutReport): CutMark[] =>
  waves.map(({ start, unpitched, closed }) => ({ at: start / frames, unpitched, open: !closed }));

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
