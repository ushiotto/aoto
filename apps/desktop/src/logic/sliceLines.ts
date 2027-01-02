// クリップを切り分ける前の、切れ目の線: 何から引いたか、いまのクリップのものか、切るときに何を頼むか。DOM に依存しない。
//
// 打音や拍のどこに線が来るかは、アプリが答える (`clip_slice` の `dry_run`)。画面は、その答えを持って、手で足す・動かす・消すだけ。
import type { ClipId, DocumentId, FrameSpan, Project, SliceBy, SliceCut, SliceReport, View } from "../types";
import { clipIn, clipSoundOf, contentOf, isNoteClip, mayBeThere, soundClipIn, type SoundClip } from "./clips";
import type { Room } from "./warpRoom";

/** 線 1 本。`fixed` は、いつも切れるところ (鳴り始めと、ループの頭)。 */
export interface SliceLine {
  frame: number;
  fixed: boolean;
}

/** 線の引き方。手で触ったあとは、フレームで頼む。 */
export type Ruled = Exclude<SliceBy, { type: "at" }>;

/** クリップ 1 つの線。クリップが変わらないあいだは、欄を閉じても持っておく。 */
export interface SliceLines {
  clip: ClipId;
  document: DocumentId;
  /** 線を引いたときの、音と区間 (中身の届いていないクリップでも分かる) と、切れるところを決めるもののすべて。 */
  sound: string;
  basis: string;
  /** 音の速さ。替わると、拍の線の場所も、クリップの長さに入る打音の数も変わる: 線はそのままで、同じ頼み方はもう使えない。 */
  pace: string;
  /** 切れるところ: `start` から、`end` の手前まで。 */
  room: FrameSpan;
  /** 頭から順に。はじめは、いつも切れるところ。 */
  lines: readonly SliceLine[];
  /** 引いたままなら、その引き方。手で触ってあれば null。 */
  by: Ruled | null;
}

const soundKey = (project: Project, clip: Parameters<typeof clipSoundOf>[1]): string | null => {
  const sound = clipSoundOf(project, clip);
  if (!clip || isNoteClip(clip) || sound === null) return null;
  const { start, end } = clip.audio.region;
  return `${sound} ${start}-${end}`;
};

const basisOf = ({ length_beats: length, audio: { start, looping, loop_span: loop, warp } }: SoundClip): string =>
  JSON.stringify([length, start, looping && loop, warp?.enabled === true && warp.markers]);

const paceOf = ({ audio: { warp, transpose, fine } }: SoundClip, { tempo }: Project): string =>
  warp?.enabled === true ? "" : JSON.stringify([tempo, transpose, fine]);

/** アプリの答え `report` を、その答えに付いてきた表示 `view` のクリップの線にする。クリップの中身が無ければ null。 */
export function linesOf(
  report: Pick<SliceReport, "start" | "end" | "cuts">,
  view: View,
  id: ClipId,
  by: SliceBy,
): SliceLines | null {
  const clip = soundClipIn(view.project, id)?.clip;
  const sound = soundKey(view.project, clip);
  if (!clip || sound === null) return null;
  return {
    clip: id,
    document: view.document,
    sound,
    basis: basisOf(clip),
    pace: paceOf(clip, view.project),
    room: { start: report.start, end: report.end },
    lines: report.cuts.map(({ frame, fixed }: SliceCut) => ({ frame, fixed: fixed === true })),
    by: by.type === "at" ? null : by,
  };
}

/** 線が、いまの `view` のクリップのものか。開いていないクリップは、音と区間だけを見て、残りは、開いたときに見る。 */
export function isCurrent(held: SliceLines, { document, project }: View): boolean {
  const clip = clipIn(project, held.clip)?.clip;
  if (held.document !== document || soundKey(project, clip) !== held.sound) return false;
  const content = contentOf(project, held.clip);
  return content === null || isNoteClip(content) || basisOf(content) === held.basis;
}

export type HeldLines = ReadonlyMap<ClipId, SliceLines>;
export const NO_LINES: HeldLines = new Map();

/** そのクリップが見つからないが、まだ読んでいないところにあるかもしれない。 */
const isUnread = ({ clip, document }: SliceLines, view: View): boolean =>
  document === view.document && clipIn(view.project, clip) === null && mayBeThere(view.project, clip);

/** 変わった・消えたクリップの線を捨てる。1 つも捨てなければ、同じもの。残らなければ null。 */
export function liveLines(held: HeldLines, view: View | null): HeldLines | null {
  if (view === null) return null;
  const kept = [...held].filter(([, lines]) => isUnread(lines, view) || isCurrent(lines, view));
  if (kept.length === held.size) return held;
  return kept.length === 0 ? null : new Map(kept);
}

/** `lines` に替えたもの。手で触ったことになる。 */
const touched = (held: SliceLines, lines: readonly SliceLine[]): SliceLines => ({ ...held, lines, by: null });

/** `frame` に線を足す。もうあれば、そのまま。 */
export const withLine = (held: SliceLines, frame: number): SliceLines =>
  held.lines.some((line) => line.frame === frame)
    ? held
    : touched(
        held,
        [...held.lines, { frame, fixed: false }].toSorted((a, b) => a.frame - b.frame),
      );

/** `from` の線を `to` へ動かす。隣は越えないので、番号は変わらない。 */
export const withMoved = (held: SliceLines, from: number, to: number): SliceLines =>
  from === to
    ? held
    : touched(
        held,
        held.lines.map((line) => (line.frame === from && !line.fixed ? { ...line, frame: to } : line)),
      );

/** `frame` の線を消す。いつも切れるところは、消えない。 */
export function withoutLine(held: SliceLines, frame: number): SliceLines {
  const lines = held.lines.filter((line) => line.fixed || line.frame !== frame);
  return lines.length === held.lines.length ? held : touched(held, lines);
}

/** `index` の線を動かせる範囲: 隣とのあいだ。動かせない線なら null。 */
export function lineRoom({ lines, room }: SliceLines, index: number): Room | null {
  const line = lines[index];
  if (line === undefined || line.fixed) return null;
  const low = (lines[index - 1]?.frame ?? room.start - 1) + 1;
  return [low, (lines[index + 1]?.frame ?? room.end) - 1];
}

/** 線 `index` から始まるスライス。 */
export function sliceAt({ lines, room }: SliceLines, index: number): FrameSpan | null {
  const line = lines[index];
  return line === undefined ? null : { start: line.frame, end: lines[index + 1]?.frame ?? room.end };
}

/** この線のとおりに切る頼み方。引いたままなら、引いたときと同じ頼み方 (テンポか高さが変わっていたら、見えている線のフレームで)。 */
export function cutBy(held: SliceLines, project: Project): SliceBy {
  const clip = contentOf(project, held.clip);
  const isSamePace = clip !== null && !isNoteClip(clip) && paceOf(clip, project) === held.pace;
  if (held.by !== null && isSamePace) return held.by;
  const free = held.lines.filter(({ fixed }) => !fixed);
  return { type: "at", frames: (free.length === 0 ? held.lines : free).map(({ frame }) => frame) };
}
