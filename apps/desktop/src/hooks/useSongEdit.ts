import type { RefObject } from "react";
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
import { isNoteClip } from "../logic/clips";
import { fadesText } from "../logic/songFade";
import { NOTES_DO_NOT_FADE, stepFade, type FadeEdit } from "../logic/songFadeEdit";
import { ONE_ONLY } from "../logic/songGroupEdit";
import type { SongWork } from "./useSongChoice";
import type { SongPick } from "./useSongPick";
import { useSongSeveral } from "./useSongSeveral";
import { useTwice } from "./useTwice";

export interface SongEdit {
  /** もう 1 度押すのを待っている行き先。 */
  waiting: ReturnType<typeof shownAsked> | null;
  /** 選んだ配置を直す。何かを失うなら、1 回めは見せるだけ。 */
  edit: (edit: KeyEdit) => () => void;
  /** 選んでいるものを消す。 */
  remove: () => void;
  /** 選んだ配置の、フェードの読み上げ。無ければ null。 */
  fades: string | null;
  /** フェードの切れ目を、前・次の線へ。 */
  fade: (edit: FadeEdit) => () => void;
  /** 拍で分ける。 */
  split: (beat: number) => void;
  /** キーが押された。待っているものは、同じキーがもう 1 度来なければ、ここで消える。 */
  pressed: (key: string, held: boolean) => void;
  /** いま押したキーが、待っているものを消したか。 */
  dropped: () => boolean;
  /** 待つのをやめる。 */
  drop: () => void;
}

/** 選んだ配置を、キーで直す。いくつも選んでいれば、まとめて。 */
export function useSongEdit(
  work: SongWork,
  pick: Pick<SongPick, "own" | "show" | "remove">,
  box: RefObject<HTMLElement | null>,
): SongEdit {
  const { view, choice, hand, run } = work;
  const { project, document } = view;
  const { seen, width } = hand;
  const { own, show } = pick;
  const scale = { seen, width, signature: project.transport.time_signature };
  const clip = own?.clip.id ?? null;
  const { asked, ask, before, pressed } = useTwice<Asked>((one) => liveAsked(one, document, project.tracks, clip));
  const several = useSongSeveral(work, pick, box);

  const editOne = (name: KeyEdit) => {
    if (clip === null) return;
    const [last = null] = name === "duplicate" ? (choice.last() ?? []) : [];
    if (last !== null) {
      const long = last.end - last.start;
      const next = { ...last, start: last.end, end: last.end + long };
      run({ alone: harmlessly(last, name, scale), ...choice.copied([next], show) });
      return;
    }
    const aim = aimOf(project, { clip }, name, scale);
    if (aim === null) return;
    const { track, start, end } = aim.landing;
    show(aim.landing);
    if (!aim.harmless && !isSecond(before(), aim)) {
      ask(askAgain(view, aim, box.current));
      return;
    }
    if (name === "duplicate") {
      const alone = aim.harmless ? harmlessly({ clip }, name, scale) : aimed(aim);
      run({ alone, ...choice.copied([{ track: track.id, start, end }], show) });
      return;
    }
    // 続けて押したものは、選び直すまで、Undo の 1 段。何かを切るものは、それだけで 1 段。
    if (aim.harmless && choice.selected !== null)
      run({ steps: harmlessly({ clip }, name, scale), within: choice.selected });
    else run({ alone: aimed(aim) });
  };

  return {
    waiting: several.waiting ?? (asked && shownAsked(project, asked)),
    edit: (name) => () => {
      (choice.many ? several.edit : editOne)(name);
    },
    remove: choice.many ? several.remove : pick.remove,
    fades: own && fadesText(own),
    fade: (name) => () => {
      if (own === null || clip === null) return;
      if (choice.many) run(ONE_ONLY);
      else if (isNoteClip(own.clip)) run(NOTES_DO_NOT_FADE);
      else if (choice.selected !== null) run({ steps: stepFade(clip, name, scale), within: choice.selected });
    },
    split: (beat) => {
      if (clip !== null) run(choice.many ? ONE_ONLY : splitAt(clip, beat));
    },
    pressed: (key, held) => {
      pressed(key, held);
      several.pressed(key, held);
    },
    dropped: () => before() !== null || several.isAsking(),
    drop: () => {
      ask(null);
      several.drop();
    },
  };
}
