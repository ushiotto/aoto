import { useRef, type RefObject } from "react";
import type { Action } from "../logic/action";
import {
  aimed,
  aimOf,
  askAgain,
  harmlessly,
  isSecond,
  liveAsked,
  shownAsked,
  splitAt,
  type Asked,
  type KeyEdit,
} from "../logic/songKeyEdit";
import type { Moving } from "../logic/songMove";
import type { View } from "../types";
import { useBound } from "./useBound";
import { useSongCopies } from "./useSongCopies";
import type { SongHand } from "./useSongHand";
import type { Choosing, SongPick } from "./useSongPick";

/** これだけ押しても、待っているものは消えない: 組のキーを、もう 1 度押す途中。 */
const MODIFIERS = new Set(["Meta", "Shift", "Alt", "Control", "CapsLock"]);

export interface SongEdit {
  /** もう 1 度押すのを待っている行き先。 */
  waiting: Moving | null;
  /** 選んだ配置を直す。何かを失うなら、1 回めは見せるだけ。 */
  edit: (edit: KeyEdit) => () => void;
  /** 拍で分ける。 */
  split: (beat: number) => void;
  /** キーが押された。待っているものは、同じキーがもう 1 度来なければ、ここで消える。 */
  pressed: (key: string, held: boolean) => void;
  /** いま押したキーが、待っているものを消したか。 */
  dropped: () => boolean;
  /** 待つのをやめる。 */
  drop: () => void;
}

/** 選んだ配置を、キーで直す。 */
export function useSongEdit(
  view: View,
  choice: Choosing,
  { own, show }: Pick<SongPick, "own" | "show">,
  { seen, width }: SongHand,
  box: RefObject<HTMLElement | null>,
  run: (action: Action) => void,
): SongEdit {
  const { project, document } = view;
  const scale = { seen, width, signature: project.transport.time_signature };
  const clip = own?.clip.id ?? null;
  const [asked, setAsked] = useBound<Asked>((one) => liveAsked(one, document, project.tracks, clip));
  /** いま押したキーの前に、見せていたもの。押しっぱなしの繰り返しなら null: 2 度めに数えない。 */
  const before = useRef<Asked | null>(null);
  const { last, copied } = useSongCopies(choice, show);

  const edit = (name: KeyEdit) => () => {
    if (clip === null) return;
    const chain = name === "duplicate" ? last() : null;
    if (chain !== null) {
      const { at, length } = chain;
      run({ alone: harmlessly(at, name, scale), ...copied(at.track, at.start + length, length) });
      return;
    }
    const aim = aimOf(project, { clip }, name, scale);
    if (aim === null) return;
    const { track, start, end } = aim.landing;
    show(aim.landing);
    if (!aim.harmless && !isSecond(before.current, aim)) {
      setAsked(askAgain(view, aim, box.current));
      return;
    }
    const alone = aim.harmless ? harmlessly({ clip }, name, scale) : aimed(aim);
    run({ alone, ...(name === "duplicate" && copied(track.id, start, end - start)) });
  };

  return {
    waiting: asked && shownAsked(project, asked),
    edit,
    split: (beat) => {
      if (clip !== null) run(splitAt(clip, beat));
    },
    pressed: (key, held) => {
      if (MODIFIERS.has(key)) return;
      before.current = held ? null : asked;
      if (!held) setAsked(null);
    },
    dropped: () => before.current !== null,
    drop: () => {
      setAsked(null);
    },
  };
}
