import { useRef, type RefObject } from "react";
import { lineBeside, seekTo } from "../logic/songRuler";
import { chose, everyPlaced } from "../logic/songChoice";
import type { LineChange, LineShown } from "../logic/songLine";
import { useKeyTarget } from "./useKeyTarget";
import { usePlaceNow } from "./usePlayhead";
import type { SongWork } from "./useSongChoice";
import { useSongEdits, type SongEdits } from "./useSongTime";
import { useLineDoor, type LineDoor } from "./useLineDoor";
import { useSongPick, type SongPick } from "./useSongPick";

const EDITS = [
  "duplicate",
  "move_back",
  "move_next",
  "move_up",
  "move_down",
  "start_back",
  "start_next",
  "end_back",
  "end_next",
] as const;
const FADES = ["fade_in_back", "fade_in_next", "fade_out_back", "fade_out_next"] as const;
const fading = (fade: SongEdits["fade"]) => Object.fromEntries(FADES.map((name) => [name, fade(name)]));
const editing = (edit: SongEdits["edit"]) => Object.fromEntries(EDITS.map((name) => [name, edit(name)]));

/** 曲の画面が引き受けるキーの操作: 拡大・縮小・全体と、前・次の線への頭出しと、配置を選ぶこと。頭出しは、続けて押せば、答えを待たずに線 1 つずつ進む。曲の終わりで止まる。 */
export function useSongKeys(
  work: SongWork,
  box: RefObject<HTMLElement | null>,
  line: LineShown,
  showLine: (change: LineChange) => void,
): { pick: SongPick; edit: SongEdits; door: LineDoor; target: ReturnType<typeof useKeyTarget> } {
  const door = useLineDoor(line, showLine);
  const { view, choice, hand, run } = work;
  const pick = useSongPick(view, choice, hand, box, { run, openClip: door.openClip });
  const edit = useSongEdits(work, pick, box);
  const { seen, width, end, reveal } = hand;
  const now = usePlaceNow(view);
  /** 頭出しを送って、まだ答えの来ていない、いちばん新しい位置。 */
  const aimed = useRef<{ beat: number } | null>(null);
  const go = (direction: 1 | -1) => () => {
    const { beats, rolling } = now();
    const scale = { seen, width, signature: view.project.transport.time_signature };
    const waiting = aimed.current;
    const from = waiting === null ? { beats, rolling } : { beats: waiting.beat, rolling: false };
    const beat = lineBeside(from, direction, scale, end);
    if (beat === null) return;
    const own = { beat };
    const settle = () => {
      if (aimed.current === own) aimed.current = null;
    };
    aimed.current = own;
    run({ alone: seekTo(beat), passed: settle, refused: settle });
    // 線は、見えているところの外へも進む。
    reveal(beat);
  };
  const target = useKeyTarget({
    zoom_in: hand.zoomIn,
    zoom_out: hand.zoomOut,
    zoom_whole: hand.whole,
    line_back: go(-1),
    line_next: go(1),
    pick_back: pick.step("back"),
    pick_next: pick.step("next"),
    pick_up: pick.step("up"),
    pick_down: pick.step("down"),
    pressed: edit.pressed,
    time_insert: edit.time.insert,
    time_remove: edit.time.remove,
    toggle_line: door.toggle,
    select_all: () => {
      const all = everyPlaced(view.project);
      if (all.length > 0) choice.choose(chose(all, choice.selected));
    },
    // 選んでいるあいだだけ、選んだものを直すキーと、Enter と Escape を引き受ける。
    ...(pick.own !== null && {
      ...editing(edit.edit),
      ...fading(edit.fade),
      commit: pick.open,
      remove: edit.remove,
      split: () => {
        // 鳴っているあいだは、押したときの拍。
        edit.split(now().beats);
      },
      cancel: () => {
        // 待っているものがあれば、消えるのはそれだけ。
        if (!edit.dropped()) pick.giveUp();
      },
    }),
  });
  return { pick, edit, door, target };
}
