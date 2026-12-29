import { useEffectEvent, useLayoutEffect, useRef, type RefObject } from "react";
import type { Action } from "../logic/action";
import { sameChosen, type Chosen, type Placed } from "../logic/slots";
import { besidePicked, pickedIn, removePlacement, stepFrom, framing, type Step } from "../logic/songPick";
import { SONG_ROW, songTracks } from "../logic/songSight";
import type { Sight } from "../logic/window";
import type { ClipId, PlacementSummary, View } from "../types";
import { useLatest } from "./useLatest";
import type { SongHand } from "./useSongHand";
import { focusSong } from "./useLineDoor";

/** 画面で選んでいるものと、選び直す口。 */
export interface Choosing {
  selected: Chosen | null;
  select: (at: Chosen | null) => void;
}

export interface SongPick {
  /** 選んでいる配置。 */
  own: PlacementSummary | null;
  /** 曲のそこを、見えるようにする。 */
  show: (place: Sight) => void;
  /** キーの操作: 隣へ、開いた中身へ移る、選ぶのをやめる。 */
  step: (step: Step) => () => void;
  /** 選んでいる配置を消して、隣を選ぶ。続けて押せば、答えを待たずに、順に消える。 */
  remove: () => void;
  open: () => void;
  giveUp: () => void;
}

/** トラック `track` の行が、上の目盛りにも下の端にも隠れないところまで、行をスクロールする。 */
function showRow(box: HTMLElement | null, row: number): void {
  if (box === null || row < 0) return;
  // 目盛りは、スクロールしても上に残る。
  const [top, room] = [row * SONG_ROW, box.clientHeight - SONG_ROW];
  if (top < box.scrollTop) box.scrollTop = top;
  else if (room > 0 && top + SONG_ROW > box.scrollTop + room) box.scrollTop = top + SONG_ROW - room;
}

/** 曲の配置を選ぶ。選ぶだけで、送らず、鳴らさない。 */
export function useSongPick(
  { project }: View,
  { selected, select }: Choosing,
  hand: SongHand,
  box: RefObject<HTMLElement | null>,
  { run, openClip }: { run: (action: Action) => void; openClip: () => void },
): SongPick {
  const chosen = pickedIn(project, selected);
  const own = chosen?.own ?? null;
  // 開いていた配置が、ほかから消された (CLI、Undo、上書き): 下の欄と一緒にフォーカスも消えたなら、行のところへ。
  const wasThere = useRef(false);
  const isThere = own !== null;
  useLayoutEffect(() => {
    if (wasThere.current && !isThere && document.activeElement === document.body) focusSong();
    wasThere.current = isThere;
  }, [isThere]);
  /** 消すと送って、まだ答えの来ていない配置。 */
  const going = useRef(new Set<ClipId>());
  /** いま選んでいるもの (答えが来たときに見る)。 */
  const latest = useLatest(selected);
  const show = (place: Sight) => {
    hand.show((seen) => framing(place, { seen, width: hand.width }, Math.max(hand.end, place.end)));
  };
  // 選んだ行を見せるのは、下の欄が開いて、行のところが低くなったあと。
  const row = songTracks(project).findIndex(({ track }) => track.id === chosen?.track.id);
  const reveal = useEffectEvent(() => {
    showRow(box.current, row);
    // 選んだものが、いま見ている拍と重ならないところにあれば (バウンスでできたもの)、そこも見せる。
    if (own !== null && (own.start >= hand.seen.end || own.end <= hand.seen.start)) show(own);
  });
  const shown = own?.clip.id;
  useLayoutEffect(() => {
    if (shown !== undefined) reveal();
  }, [shown]);
  const goTo = (next: Placed | null) => {
    const found = pickedIn(project, next);
    if (next === null || found === null) return;
    select(next);
    show(found.own);
  };
  return {
    own,
    show,
    step: (towards) => () => {
      goTo(stepFrom(project, selected, towards, hand.seen));
    },
    remove: () => {
      if (chosen === null) return;
      const gone = { track: chosen.track.id, clip: chosen.own.clip.id };
      going.current.add(gone.clip);
      const next = besidePicked(project, selected, going.current);
      if (next === null) select(null);
      else goTo(next);
      latest.mark(next);
      const settle = () => {
        going.current.delete(gone.clip);
      };
      const back = () => {
        settle();
        // そのあいだに別のものを選んでいたら、そのまま。
        if (sameChosen(latest.read(), next)) select(gone);
      };
      run({ alone: removePlacement(gone), passed: settle, refused: back });
    },
    open: () => {
      if (own !== null) openClip();
    },
    giveUp: () => {
      select(null);
      focusSong();
    },
  };
}
