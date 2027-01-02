// 終わったバウンスの知らせの文と、できたものの場所。React にも Tauri にも依存しない。
import { knownClips } from "./clips";
import type { BounceReport, DocumentId, Revision, View } from "../types";
import { BOUNCE_LIMITS } from "../parameters";
import { aftermathText } from "./aftermath";
import { formatLength, streamedText, type ExportNews } from "./exportReport";
import type { Delivery } from "./outbox";
import { whyNot } from "./refusal";
import type { Chosen } from "./slots";
import { tempoChangesOf } from "./songTempo";

/** できたバウンス。 */
export interface Bounced {
  report: BounceReport;
  /** 新しいトラックの名前 (できたとき)。 */
  name: string;
  /** 一緒になくしたもの (もとを消したとき)。無ければ null。 */
  lost: string | null;
  /** 曲の途中でテンポが変わるか。 */
  changing: boolean;
  /** どの文書の、どの編集でできたか。 */
  document: DocumentId;
  revision: Revision;
}

/** 途中で通らなくなったバウンス。 */
export interface Unbounced {
  /** もとのトラックの名前。 */
  from: string;
  why: string;
  document: DocumentId;
}

export type BounceEnd = Bounced | Unbounced;

/** 答え `view` の、できたもの。バウンスの答えでなければ null。 */
export function bouncedIn(view: View): Bounced | null {
  const { bounced: report, document, revision, project } = view;
  if (report === undefined) return null;
  const name = project.tracks.find(({ id }) => id === report.track)?.name ?? "";
  const changing = tempoChangesOf(project).length > 0;
  return { report, name, lost: aftermathText(view), changing, document, revision };
}

/** 始まったバウンス (`from` のもの) の終わりを、知らせにする。利用者がやめたもの (`cancelled`) は、知らせない。 */
export function endOf(from: string, document: DocumentId, delivery: Delivery): BounceEnd | null {
  if (delivery.sent && delivery.outcome.ok) return bouncedIn(delivery.outcome.view);
  if (delivery.sent && !delivery.outcome.ok && delivery.outcome.refusal.kind === "cancelled") return null;
  return { from, why: whyNot(delivery), document };
}

/** いちばん新しい編集が、そのバウンスか。Undo 1 回で戻るのも、なくしたものを知らせるのも、そのあいだだけ。 */
export const isLatest = (end: BounceEnd | null, view: View): end is Bounced =>
  end !== null && "report" in end && end.document === view.document && end.revision === view.revision;

/** できたものの場所: スロットか、曲の最初の配置。もう無ければ (Undo した、消した) null。 */
export function placeOf(end: BounceEnd, { document, project }: View): Chosen | null {
  if ("why" in end || end.document !== document) return null;
  const { track: id, scene } = end.report;
  const track = project.tracks.find((one) => one.id === id);
  if (track === undefined) return null;
  if (scene !== undefined) {
    const at = project.scenes.findIndex((one) => one.id === scene);
    return knownClips(track)[at] ? { track: id, scene } : null;
  }
  const first = track.song?.list?.[0];
  return first === undefined ? null : { track: id, clip: first.clip.id };
}

const db = (value: number) => `${value.toFixed(1)} dB`;

/** もとのトラックを、どう残したか。 */
function keptAs({ kept }: BounceReport): string[] {
  if (kept === undefined) return [];
  return kept === "off"
    ? ["もとのトラックはオフにした"]
    : ["もとのトラックは、ほかのトラックの鍵なので、オフではなくミュートにした"];
}

/** テンポの変わる曲で、どのテンポの音になったか、あとの編集についていかないか。 */
const pacedAs = ({ scene, tempo, follows_tempo: follows }: BounceReport): string[] => [
  ...(follows ? [] : ["途中でテンポが変わるので、あとでテンポを変えても、この音はついていかない"]),
  ...(tempo !== undefined && scene !== undefined ? [`曲の頭のテンポ (${Number(tempo.toFixed(2))} BPM) の音`] : []),
];

/** 知らせの文。`latest` は、いちばん新しい編集が、そのバウンスか。 */
export function bounceNews(end: BounceEnd, latest: boolean): ExportNews {
  if ("why" in end) return { text: `${end.from} をバウンスできませんでした`, notes: [], warnings: [end.why] };
  const { report, name, lost, changing } = end;
  const { peak_db: peak, samples_over_0db: over, cut_off_db: cut, streamed = [] } = report;
  return {
    text: [
      `${name} を作りました`,
      formatLength(report.frames / report.sample_rate),
      peak === null ? "無音" : `ピーク ${db(peak)}`,
    ].join(" · "),
    notes: [
      ...(latest
        ? [
            ...(changing ? pacedAs(report) : []),
            ...keptAs(report),
            ...(lost === null ? [] : [lost]),
            "Undo 1 回で戻る (音声ファイルは残る)",
          ]
        : []),
      ...(streamed.length === 0 ? [] : [streamedText(streamed.length, streamed)]),
    ],
    warnings: [
      ...(over > 0 ? [`0 dB を超えた値が ${over} 個 (音声ファイルには、そのまま入っています)`] : []),
      ...(cut === undefined
        ? []
        : [`余韻が ${BOUNCE_LIMITS.tail_seconds} 秒より長く、終わりで音が切れています (${db(cut)})`]),
      ...(report.follow_left ? ["もとのクリップのフォローアクションは、新しいクリップに移せませんでした"] : []),
    ],
  };
}
