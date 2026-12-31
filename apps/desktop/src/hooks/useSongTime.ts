import type { RefObject } from "react";
import { askTime, deleteTime, insertTime, liveTime, shownTime, type TimeAsked } from "../logic/songTime";
import type { SongWork } from "./useSongChoice";
import { useSongEdit, type SongEdit } from "./useSongEdit";
import type { SongPick } from "./useSongPick";
import { useTwice } from "./useTwice";

/** 曲を直すこと: 選んだ配置と、ループの範囲の時間。待っているものは、どちらも同じように消える。 */
export interface SongEdits extends SongEdit {
  time: {
    /** ループの範囲ぶんの時間を入れる。 */
    insert: () => void;
    /** ループの範囲を抜く。何かを失うなら、1 回めは見せるだけ。 */
    remove: () => void;
  };
  /** どこかを押した: 待つのをやめる。 */
  pointed: () => void;
}

/** 選んだ配置と、曲の時間を、キーかボタンで直す。 */
export function useSongEdits(
  work: SongWork,
  pick: Pick<SongPick, "own" | "show" | "remove">,
  box: RefObject<HTMLElement | null>,
): SongEdits {
  const { view, run } = work;
  const { project } = view;
  const edit = useSongEdit(work, pick, box);
  const { asked, ask, before, pressed } = useTwice<TimeAsked>((one) => liveTime(one, view));
  return {
    ...edit,
    waiting: edit.waiting ?? (asked && shownTime(project, asked)),
    pressed: (key, held) => {
      edit.pressed(key, held);
      pressed(key, held);
    },
    dropped: () => edit.dropped() || before() !== null,
    drop: () => {
      edit.drop();
      ask(null);
    },
    pointed: () => {
      edit.drop();
      // ボタンをもう 1 度押したことは、押す前に見せていたもので決める。
      pressed("pointer", false);
    },
    time: {
      insert: () => {
        run(insertTime(project));
      },
      remove: () => {
        const loses = askTime(view, box.current);
        const seen = before();
        // 見せたままのものを、もう 1 度押した。
        if (loses === null || (seen !== null && liveTime(seen, view) !== null)) run(deleteTime(project));
        else ask(loses);
      },
    },
  };
}
