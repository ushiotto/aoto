// 切れ目の段に出す文と、切り分けたあとの知らせ。DOM に依存しない。
import type { AssetSource, DocumentId, FrameSpan, Revision, SliceReport, Track, View } from "../types";
import { PAD_LIMITS } from "../parameters";
import type { ExportNews } from "./exportReport";
import { secondsOf, secondsText } from "./sampler";
import { sliceAt, type SliceLines } from "./sliceLines";
import { placeText, type LineGrab } from "./sliceStrip";
import type { Slot } from "./slots";

/** 拍ごとに切るときの間隔。 */
export const SLICE_BEATS: readonly { beats: number; label: string }[] = [
  { beats: 0.25, label: "1/4 拍" },
  { beats: 0.5, label: "1/2 拍" },
  { beats: 1, label: "1 拍" },
  { beats: 2, label: "2 拍" },
  { beats: 4, label: "4 拍" },
];

const lengthText = ({ start, end }: FrameSpan, source: AssetSource) =>
  secondsText(secondsOf({ ...source, frames: end - start }));

/** 選んだ線の読み。掴んでいるあいだは、離すとどこになるか。 */
export function sliceReading(
  held: SliceLines,
  index: number | null,
  grab: LineGrab | null,
  source: AssetSource,
): string {
  if (grab !== null) return `${placeText(grab.to, source)} に${grab.onHit ? " (打音の頭)" : ""} · 離すと確定`;
  const slice = index === null ? null : sliceAt(held, index);
  if (index === null || slice === null) return "帯を押すと、切れ目を足す";
  const fixed = held.lines[index]?.fixed === true ? " (動かせない)" : "";
  return `${index + 1} 枚め · ${placeText(slice.start, source)} から、長さ ${lengthText(slice, source)}${fixed}`;
}

/** パッドの上限から、はみ出す数。 */
const overBy = ({ lines }: SliceLines): number => Math.max(0, lines.length - PAD_LIMITS.pads);

export const countText = ({ lines }: SliceLines): string => `${lines.length} 枚`;

/** まだ切れないわけと、すること。切れるなら null。 */
export function whyNotCut(held: SliceLines | null): string | null {
  if (held === null) return "先に、打音か拍ごとで、切れ目を引く";
  const over = overBy(held);
  return over === 0 ? null : `${PAD_LIMITS.pads} 枚までなので、${over} 本消すか、拍を広く`;
}

/** 切り分けてできたもの。 */
export interface Sliced {
  report: SliceReport;
  /** 新しいトラックと、もとのトラックの、できたときの姿。 */
  made: Track;
  from: Track | null;
  document: DocumentId;
  revision: Revision;
}

/** 答え `view` の、できたもの。尋ねただけの答えなら null。 */
export function slicedIn({ sliced: report, project, document, revision }: View, from: Track | null): Sliced | null {
  const made = project.tracks.find(({ id }) => id === report?.track);
  return report === undefined || made === undefined ? null : { report, made, from, document, revision };
}

export const slotMade = ({ made, report }: Sliced): Slot => ({ track: made.id, scene: report.scene });

/** できたトラックが、まだあるか。もとに戻したら、知らせることもない。 */
export const isThere = ({ made, document }: Sliced, view: View): boolean =>
  view.document === document && view.project.tracks.some(({ id }) => id === made.id);

/** 2 重に聞こえるあいだの、もとのトラック。ミュートしたか、無くなったら null。 */
export function doubledBy({ report, from }: Sliced, { project }: View): Track | null {
  const now = report.doubled ? project.tracks.find(({ id }) => id === from?.id) : undefined;
  return now === undefined || now.strip.muted ? null : now;
}

/** 切り分けたあとの知らせ。 */
export function sliceNews(end: Sliced, view: View): ExportNews {
  const doubled = doubledBy(end, view);
  return {
    text: `${end.made.name} を作りました · ${end.report.cuts.length} 枚`,
    notes: end.revision === view.revision ? ["Undo 1 回で戻る"] : [],
    warnings: doubled === null ? [] : [`シーンを鳴らすと、もとの ${doubled.name} も一緒に鳴って、2 重に聞こえます`],
  };
}
