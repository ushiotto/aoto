import { toggled } from "../logic/songChoice";
import { droppedAt, gripSong, isLive, landedAt, liftedIn, shownAt, type SongHeld } from "../logic/songDrop";
import { MOVED, type Spot } from "../logic/songLaid";
import { pullPlace, type Pointed } from "../logic/songMove";
import { songRows, type SongRowShown } from "../logic/songRows";
import { rowFrom, SONG_ROW } from "../logic/songSight";
import type { Track } from "../types";
import { boxOf, useLineDrag, type LineDrag, type Pointer } from "./useLineDrag";
import { useOnWay } from "./useOnWay";
import type { SongWork } from "./useSongChoice";

/** 行き先に見せるもの。 */
type Shown = ReturnType<typeof shownAt>;

export interface SongMove {
  /** 見えている行。離して答えを待っている配置は、もう行き先にある。 */
  rows: (range: { from: number; to: number }, waiting: Shown) => SongRowShown[];
  moving: Shown;
  /** 行の上を押した。配置の無いところなら、何もせずに false。 */
  press: (track: Track, e: Pointer) => boolean;
  handlers: LineDrag<SongHeld>["handlers"];
}

/** 曲の配置を、掴んで動かす (いくつも選んでいれば、その全部。⌥ なら写す)。動かさずに離せば、選ぶ。`marked` は、印を付けるもの。離したときにだけ、見せていた行き先へ、1 つ送る。 */
export function useSongMove({ view, hand, choice, run }: SongWork, marked: SongWork["choice"]["chosen"]): SongMove {
  const { project, document } = view;
  const { seen, width, stage } = hand;
  const scale = { seen, width, signature: project.transport.time_signature };
  const way = useOnWay(document, project.tracks, MOVED, run);
  const tracks = way.line;
  /** 描いている曲。 */
  const drawn = { ...project, tracks };
  /** ポインターの下の行。並んだ行の外 (目盛りの上、下の欄) なら、もとの行。 */
  const pointed = (hold: SongHeld, e: Pointer, box: DOMRect): Pointed => {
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
  const { drag, grab, handlers } = useLineDrag<readonly Spot[], SongHeld>({
    way,
    live: (hold) => (isLive(hold, tracks) ? hold : null),
    to: (hold, e, box) => ({ ...hold, to: pullPlace(hold, pointed(hold, e, box)).to }),
    option: (hold, held) => (hold.to === null ? hold : { ...hold, to: { ...hold.to, copies: held } }),
    drop: (last) => {
      if (last.to === null) {
        const at = { track: last.home, clip: last.own.clip.id };
        if (last.adds) choice.choose(toggled(choice.chosen, at, choice.selected));
        else choice.select(at);
        return null;
      }
      const dropped = droppedAt(drawn, last, landedAt(drawn, last, scale), landed);
      if (dropped === null) return null;
      const { to, alone, copies } = dropped;
      if (!copies) return { to, action: { alone } };
      // 写したものの番号は、アプリが決める: 答えが来てから描く。
      run({ alone, ...choice.copied(to) });
      return null;
    },
  });
  const landed = drag && landedAt(drawn, drag, scale);
  const moving = drag && landed && shownAt(drawn, drag, landed);
  return {
    moving,
    rows: (range, waiting) => {
      const lifted = new Set(drag ? liftedIn(drag) : []);
      const chosen = new Set(marked.map(({ clip }) => clip));
      return songRows(view, { tracks, lifted, moving: moving ?? waiting }, chosen, range);
    },
    press: (track, e) => {
      if (e.button !== 0) return false;
      const point = { x: e.clientX - boxOf(e).left, y: e.clientY };
      const held = { chosen: choice.chosen, adds: e.shiftKey || e.metaKey };
      const hold = gripSong(drawn, track, point, scale, held);
      if (hold !== null) grab(e, hold);
      return hold !== null;
    },
    handlers,
  };
}
