// 曲の配置の、両端のフェード: 描く坂、上の角を掴んで引くこと、言葉。フェードは、音の配置だけが持つ。DOM に依存しない。
import type { ClipId, PlacementSummary, Project, Track, TrackId } from "../types";
import type { ScreenCommand } from "./action";
import { DRAG_THRESHOLD } from "./clipMoves";
import { isNoteClip, placementIn } from "./clips";
import type { Parts } from "./onWay";
import { NAMED, type NamedBlock } from "./songBlocks";
import { rowOf, type Moving } from "./songMoving";
import { placementAt } from "./songPick";
import { beatAt, lineNear, stepOf, type Scale } from "./songRuler";
import { shareAt } from "./window";

/** 始まり (入り) か、終わり。 */
export type FadeSide = "in" | "out";
/** 配置 1 つの、両端のフェード (拍)。 */
export interface FadeSpot {
  clip: ClipId;
  in: number;
  out: number;
}

/** 掴んでいる、フェードの切れ目。 */
export interface FadeHold {
  own: PlacementSummary;
  home: TrackId;
  side: FadeSide;
  /** 押したところ (px) と、その拍。 */
  at: { x: number; beat: number };
  /** 引いたあとの姿。まだ動かしたことになっていなければ null (離せば、選ぶ)。 */
  to: FadeSpot | null;
  /** 見えているところの、下の端の行か。 */
  low: boolean;
}

/** 掴める高さ (行の中の、配置の上の辺から。px) と、切れ目からの近さ (px)。 */
export const FADE_GRAB = { height: 7, near: 5 };

export const spotOf = ({ clip, fade_in, fade_out }: PlacementSummary): FadeSpot => ({
  clip: clip.id,
  in: fade_in,
  out: fade_out,
});
export const sameFades = (a: FadeSpot, b: FadeSpot): boolean => a.clip === b.clip && a.in === b.in && a.out === b.out;

/** フェードの切れ目 (いつもの大きさになるところ・下がり始めるところ) の拍。 */
export const turnOf = ({ start, end, fade_in, fade_out }: PlacementSummary, side: FadeSide): number =>
  side === "in" ? start + fade_in : end - fade_out;

/** `own` の `side` のフェードを、切れ目が拍 `beat` に来る長さにした姿。もう片方と重ならず、配置からも出ない。 */
export function faded(own: PlacementSummary, side: FadeSide, beat: number): FadeSpot {
  const spot = spotOf(own);
  const long = side === "in" ? beat - own.start : own.end - beat;
  const most = own.end - own.start - (side === "in" ? own.fade_out : own.fade_in);
  return { ...spot, [side]: Math.max(0, Math.min(most, long)) };
}

/**
 * `home` の行の、横 `x`・配置の上の辺から `down` (px) を押した。そこがフェードの切れ目なら掴む。フェードがなければ、切れ目は配置の角。
 * 2 つが同じところにあれば、押した側のもの。名前の出ない狭さのもの、ノートの配置、見えていない切れ目は、掴めない。
 */
export function gripFade(home: Track, { x, down }: { x: number; down: number }, scale: Scale): FadeHold | null {
  if (down < 0 || down >= FADE_GRAB.height) return null;
  const px = (beat: number) => shareAt(scale.seen, beat) * scale.width;
  const clip = placementAt(home.song?.placements ?? [], scale, x);
  const own = clip === null || clip < 0 ? undefined : placementIn(home, clip);
  if (own === undefined || isNoteClip(own.clip) || px(own.end) - px(own.start) < NAMED) return null;
  const [rise, fall] = [px(turnOf(own, "in")), px(turnOf(own, "out"))];
  const isIn = x - rise < fall - x;
  const turn = isIn ? rise : fall;
  if (Math.abs(x - turn) > FADE_GRAB.near || turn < 0 || turn > scale.width) return null;
  return { own, home: home.id, side: isIn ? "in" : "out", at: { x, beat: beatAt(x, scale) }, to: null, low: false };
}

/** `x` (px) まで引いた。少しだけなら、まだ押しただけ。切れ目を、描いてある線 (`fine` なら拍) に合わせる。 */
export function pullFade(
  hold: FadeHold,
  { x, fine, low }: { x: number; fine: boolean; low: boolean },
  scale: Scale,
): FadeHold {
  const { own, side, at } = hold;
  if (hold.to === null && Math.abs(x - at.x) < DRAG_THRESHOLD) return hold;
  const beat = turnOf(own, side) + beatAt(x, scale) - at.beat;
  return { ...hold, low, to: faded(own, side, lineNear(beat, stepOf(scale, fine))) };
}

/** 掴んだときのままか。配置の範囲かフェードが、ほかから変わったら null。 */
export function liveFade(hold: FadeHold, tracks: readonly Track[]): FadeHold | null {
  const track = tracks.find(({ id }) => id === hold.home);
  const now = track && placementIn(track, hold.own.clip.id);
  const isSame =
    now !== undefined &&
    now.start === hold.own.start &&
    now.end === hold.own.end &&
    sameFades(spotOf(now), spotOf(hold.own));
  return isSame ? hold : null;
}

/** 片方だけを決める。もう片方は、送るときのまま。 */
export const setFade = (track: TrackId, clip: ClipId, side: FadeSide, beats: number): ScreenCommand => ({
  type: "arrange_fade",
  track: { id: track },
  placement: { clip },
  fade_in: side === "in" ? beats : null,
  fade_out: side === "out" ? beats : null,
});

/** 離して送るもの。変わらないなら null。 */
export function droppedFade({ own, home, side, to }: FadeHold): { to: FadeSpot; alone: ScreenCommand } | null {
  if (to === null || sameFades(to, spotOf(own))) return null;
  return { to, alone: setFade(home, own.clip.id, side, to[side]) };
}

/** 答えを待っているあいだと、引いているあいだ、フェードだけを重ねた曲。 */
export const FADED: Parts<Track[], FadeSpot> = {
  own: (tracks, { clip }) => {
    const own = tracks.map((track) => placementIn(track, clip)).find((found) => found !== undefined);
    return own && spotOf(own);
  },
  put: (tracks, spot) =>
    tracks.map((track) => {
      const { song } = track;
      if (!song?.placements || placementIn(track, spot.clip) === undefined) return track;
      const placements = song.placements.map((own) =>
        own.clip.id === spot.clip ? { ...own, fade_in: spot.in, fade_out: spot.out } : own,
      );
      return { ...track, song: { ...song, placements } };
    }),
  same: sameFades,
};

/** 拍の数。細かい端数は丸める。 */
export const beatsText = (beats: number): string => String(Number(beats.toFixed(3)));
const NAMES: Readonly<Record<FadeSide, string>> = { in: "入り", out: "終わり" };
export const fadeName = (side: FadeSide): string => `${NAMES[side]}のフェード`;
const fadeWords = (side: FadeSide, beats: number): string =>
  beats === 0 ? `${fadeName(side)} なし` : `${fadeName(side)} ${beatsText(beats)} 拍`;

/** 引いているあいだの言葉。行き先の枠は、出さない (配置は動かない)。 */
export function fadingOf(project: Project, { own, home, side, to, low }: FadeHold): Moving | null {
  if (to === null) return null;
  const { start, end } = own;
  return { rows: [], refusal: null, words: fadeWords(side, to[side]), row: rowOf(project, home), start, end, low };
}

/** 配置の両端のフェードを、読み上げる言葉で。どちらも無ければ null。 */
export function fadesText({ fade_in, fade_out }: PlacementSummary): string | null {
  const sides: [FadeSide, number][] = [
    ["in", fade_in],
    ["out", fade_out],
  ];
  const said = sides.filter(([, beats]) => beats > 0).map(([side, beats]) => fadeWords(side, beats));
  return said.length === 0 ? null : said.join("、");
}

/** 配置の中の坂を 1 本の `path` にする。角から切れ目まで。`px` は、拍の横の位置。 */
export function slopesOf(own: PlacementSummary, px: (beat: number) => number, height: number): string {
  const { start, end, fade_in, fade_out } = own;
  const line = (low: number, full: number) => `M${px(low).toFixed(1)} ${height}L${px(full).toFixed(1)} 0`;
  return [fade_in > 0 ? line(start, turnOf(own, "in")) : "", fade_out > 0 ? line(end, turnOf(own, "out")) : ""].join(
    "",
  );
}

/** 掴める切れ目を示すところ (箱の左の端からの px)。見えている切れ目だけ。 */
export function gripsOf(
  { own, kind, x, width }: NamedBlock,
  px: (beat: number) => number,
): { side: FadeSide; left: number }[] {
  if (kind === "notes") return [];
  return (["in", "out"] as const)
    .map((side) => ({ side, left: px(turnOf(own, side)) - x }))
    .filter(({ left }) => left >= 0 && left <= width);
}
