import type { Action } from "../logic/action";
import { MOVED, type Spot } from "../logic/songLaid";
import type { Placed } from "../logic/slots";
import { toggled } from "../logic/songChoice";
import { membersOf } from "../logic/songGroup";
import {
  groupAim,
  groupMoving,
  groupSent,
  isGroup,
  liveGroup,
  losesNothingAt,
  sameAim,
  spotsOf,
  type GroupAim,
} from "../logic/songGroupMove";
import {
  gripPlace,
  landingOf,
  livePlace,
  movePlacement,
  movingTo,
  pullPlace,
  sameLanding,
  type Landing,
  type Moving,
  type PlaceHold,
  type Pointed,
} from "../logic/songMove";
import { rowFrom, SONG_ROW, songTracks } from "../logic/songSight";
import { landingWords, losesNothing } from "../logic/songMoveWords";
import { songRows, type SongRowShown } from "../logic/songRows";
import type { Project, Track, View } from "../types";
import { boxOf, useLineDrag, type LineDrag, type Pointer } from "./useLineDrag";
import { useOnWay } from "./useOnWay";
import type { SongChoice } from "./useSongChoice";
import type { SongHand } from "./useSongHand";

export interface SongMove {
  /** 見えている行。離して答えを待っている配置は、もう行き先にある。 */
  rows: (range: { from: number; to: number }, waiting: Moving | null) => SongRowShown[];
  moving: Moving | null;
  /** 行の上を押した。配置の無いところなら、何もせずに false。 */
  press: (track: Track, e: Pointer) => boolean;
  handlers: LineDrag<PlaceHold>["handlers"];
}

/** 曲の配置を、掴んで動かす (いくつも選んでいれば、その全部。⌥ なら写す)。動かさずに離せば、選ぶ。`marked` は、印を付けるもの。離したときにだけ、見せていた行き先へ、1 つ送る。 */
export function useSongMove(
  view: View,
  hand: SongHand,
  choice: SongChoice,
  marked: readonly Placed[],
  run: (action: Action) => void,
): SongMove {
  const { project, document } = view;
  const { seen, width, stage } = hand;
  const scale = { seen, width, signature: project.transport.time_signature };
  const way = useOnWay(document, project.tracks, MOVED, run);
  const tracks = way.line;
  /** 描いている曲。 */
  const drawn = { ...project, tracks };
  /** ポインターの下の行。並んだ行の外 (目盛りの上、下の欄) なら、もとの行。 */
  const pointed = (hold: PlaceHold, e: Pointer, box: DOMRect): Pointed => {
    const { top = 0, bottom = 0 } = stage.current?.getBoundingClientRect() ?? {};
    const isInside = e.clientY >= top + SONG_ROW && e.clientY < bottom;
    const rows = isInside ? Math.floor((e.clientY - box.top) / SONG_ROW) : 0;
    const track = rowFrom(project, hold.home, rows);
    return {
      x: e.clientX - box.left,
      y: e.clientY,
      track,
      fine: e.metaKey,
      copies: e.altKey,
      low: e.clientY > bottom - 2 * SONG_ROW,
    };
  };
  const { drag, grab, handlers } = useLineDrag<readonly Spot[], PlaceHold>({
    way,
    live: (hold) => (isGroup(hold) ? liveGroup : livePlace)(hold, tracks),
    to: (hold, e, box) => pullPlace(hold, pointed(hold, e, box)),
    option: (hold, held) => (hold.to === null ? hold : { ...hold, to: { ...hold.to, copies: held } }),
    drop: (last) => {
      const at = { track: last.home, clip: last.own.clip.id };
      if (last.to === null) {
        if (last.adds) choice.choose(toggled(choice.chosen, at, choice.selected));
        else choice.select(at);
        return null;
      }
      return isGroup(last) ? dropGroup(last) : dropOne(last);
    },
  });
  const dropOne = (last: PlaceHold) => {
    const landing = landingOf(last, tracks, scale);
    if (landing?.refusal !== null) return null;
    // すばやく離すと、まだ描いていないところへ置く。何かを失うなら、見せていないので、置かない。
    if (!sameLanding(landing, one) && !losesNothing(project, last, landing)) return null;
    const { track, start, end } = landing;
    const to = [{ track: track.id, clip: last.own.clip.id, start, end }];
    return { to, action: { alone: movePlacement(last, landing) } };
  };
  const dropGroup = (last: PlaceHold) => {
    const aim = groupAim(last, drawn, scale);
    if (aim === null || (!sameAim(aim, all) && !losesNothingAt(drawn, aim))) return null;
    const [to, alone] = [spotsOf(drawn, aim), groupSent(drawn, aim)];
    if (!aim.copies) return { to, action: { alone } };
    // 写したものの番号は、アプリが決める: 答えが来てから描く。
    run({ alone, ...choice.copied(to) });
    return null;
  };
  const isMany = drag !== null && isGroup(drag);
  const one = drag !== null && !isMany ? landingOf(drag, tracks, scale) : null;
  const all = drag !== null && isMany ? groupAim(drag, drawn, scale) : null;
  const moving = drag && shownAt(drawn, drag, one, all);
  return {
    moving,
    rows: (range, waiting) => {
      const lifted = new Set(drag?.to && drag.to.copies !== true ? liftedBy(drag) : []);
      const chosen = new Set(marked.map(({ clip }) => clip));
      return songRows(view, { tracks, lifted, moving: moving ?? waiting }, chosen, range);
    },
    press: (track, e) => {
      const { left } = boxOf(e);
      const hold = e.button === 0 ? gripPlace(tracks, track, { x: e.clientX - left, y: e.clientY }, scale) : null;
      if (hold === null) return false;
      const isChosen = choice.chosen.some(({ clip }) => clip === hold.own.clip.id);
      const together = isChosen && hold.edge === null ? membersOf(drawn, choice.chosen) : [];
      grab(e, { ...hold, with: together, adds: e.shiftKey || e.metaKey });
      return true;
    },
    handlers,
  };
}

const liftedBy = (hold: PlaceHold) => [hold.own, ...hold.with.map(({ own }) => own)].map(({ clip }) => clip.id);

/** 引いているものの行き先に見せるもの。 */
function shownAt(project: Project, hold: PlaceHold, one: Landing | null, all: GroupAim | null): Moving | null {
  const low = hold.to?.low === true;
  if (all !== null) return groupMoving(project, all, hold.own, { low });
  if (one === null) return null;
  const row = songTracks(project).findIndex(({ track }) => track.id === one.track.id);
  return movingTo(one, { words: landingWords(project, hold, one), row, low });
}
