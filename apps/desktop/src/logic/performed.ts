// 録っている演奏の、曲に並ぶことになるもの。アプリからの知らせ (`performance_changed`) を集めて、見えているところの絵にする。
// React にも Tauri にも依存しない。何が並ぶかを決めるのはアプリで、画面は、届いたものを出すだけ。
import { clipsOf } from "./clips";
import type { ClipId, PerformanceChange, PerformedSpan, PerformedTrack, Project, TrackId, View } from "../types";
import { NAMED } from "./songBlocks";
import { spanIn, spansIn } from "./songSight";
import { shareAt, type Sight } from "./window";

/** ここまでに届いたもの。 */
export interface Performed extends Pick<PerformanceChange, "document" | "turn" | "number"> {
  tracks: ReadonlyMap<TrackId, PerformedTrack>;
}

const byTrack = (tracks: readonly PerformedTrack[]) => tracks.map((own) => [own.track, own] as const);

/**
 * 知らせ `change` のあとの、集めたもの。`missed` なら、あいだの知らせが届いていない: 全体を頼み直す
 * (届くまでは、前のまま。どこが替わったか分からないものを、足さない)。
 */
export function hearPerformed(
  held: Performed | null,
  change: PerformanceChange,
): { held: Performed | null; missed: boolean } {
  const { document, turn, number, whole, tracks } = change;
  if (whole) return { held: { document, turn, number, tracks: new Map(byTrack(tracks)) }, missed: false };
  if (held?.document !== document || held.turn !== turn) return { held: null, missed: true };
  if (number <= held.number) return { held, missed: false };
  if (number > held.number + 1) return { held, missed: true };
  return { held: { ...held, number, tracks: new Map([...held.tracks, ...byTrack(tracks)]) }, missed: false };
}

/** `view` が録っていると言っている演奏のものなら、`held`。終わったあとと、別の演奏のものは、出さない。 */
export function performedNow({ document, song_recording: live }: View, held: Performed | null): Performed | null {
  if (held === null || live?.began === undefined) return null;
  return held.document === document && held.turn === live.turn ? held : null;
}

/** いま終えたら曲に並ぶ、クリップの数。`counted` なら、鳴っているものも数える (録る範囲の手前にいるなら、まだ並ばない)。 */
export function clipsSoFar(performed: Performed | null, counted: boolean): number {
  let clips = 0;
  for (const { spans, now } of performed?.tracks.values() ?? []) {
    clips += spans.filter(({ clip }) => clip !== null).length;
    if (counted && now !== undefined && now.clip !== null) clips += 1;
  }
  return clips;
}

/** 演奏したクリップの名前。録っているあいだに消したものは、もう分からない。 */
export function performedName({ tracks }: Project, track: TrackId, clip: ClipId | null): string {
  if (clip === null) return "";
  const own = tracks.find(({ id }) => id === track);
  const clips = own ? clipsOf(own) : [];
  return clips === null ? "読んでいるクリップ" : (clips.find((one) => one?.id === clip)?.name ?? "消したクリップ");
}

/** 終わった区間 1 つの絵。`clip` が無ければ、空くところ。 */
export interface PerformedBlock {
  left: number;
  width: number;
  /** 書ける幅があるときだけの、名前。 */
  name: string;
  rest: boolean;
}

/** 見えている区間。狭いものは、まとめて 1 つに: 描く数は、並んだ数ではなく、幅で決まる。 */
export function performedBlocks(
  spans: readonly PerformedSpan[],
  { seen, width }: { seen: Sight; width: number },
  nameOf: (clip: ClipId | null) => string,
): PerformedBlock[] {
  const drawnAlone: PerformedBlock[] = [];
  const narrow: Record<"rest" | "clip", PerformedSpan[]> = { rest: [], clip: [] };
  for (const span of spans) {
    const drawn = spanIn(seen, width, span.start, span.end);
    if (drawn === null) continue;
    const rest = span.clip === null;
    if (drawn.width < NAMED) narrow[rest ? "rest" : "clip"].push(span);
    else drawnAlone.push({ ...drawn, name: nameOf(span.clip), rest });
  }
  const joined = (own: readonly PerformedSpan[], rest: boolean) =>
    spansIn(seen, width, own, NAMED).map(({ left, width: wide }) => ({ left, width: wide, name: "", rest }));
  return [...drawnAlone, ...joined(narrow.clip, false), ...joined(narrow.rest, true)];
}

/** 鳴り続けているものの、左の端 (px)。 */
export const grownFrom = (seen: Sight, width: number, start: number): number =>
  Math.max(0, shareAt(seen, start)) * width;

/** 鳴り続けているものの、再生位置 `beats` までの幅。まだ見えなければ (折り返したばかりのときも)、空。 */
export function grownWidth(seen: Sight, width: number, start: number, beats: number): string {
  const drawn = beats > start ? spanIn(seen, width, start, beats) : null;
  return drawn === null ? "" : `${drawn.width.toFixed(1)}px`;
}
