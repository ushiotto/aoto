import type { RefObject } from "react";
import { chose } from "../logic/songChoice";
import { groupSpan, membersOf } from "../logic/songGroup";
import { askGroup, isSecondGroup, liveGroupAsked, shownGroup, type GroupAsked } from "../logic/songGroupAsk";
import { groupHarmlessly, isGroupEdit, keyAim, ONE_ONLY, removeAll } from "../logic/songGroupEdit";
import { groupSent, losesNothingAt, spotsOf } from "../logic/songGroupMove";
import { useLatest } from "./useLatest";
import type { SongWork } from "./useSongChoice";
import type { SongPick } from "./useSongPick";
import { useTwice, type Twice } from "./useTwice";

export interface SongSeveral extends Pick<Twice<GroupAsked>, "pressed"> {
  waiting: ReturnType<typeof shownGroup> | null;
  edit: (name: Parameters<typeof isGroupEdit>[0]) => void;
  remove: () => void;
  isAsking: () => boolean;
  drop: () => void;
}

/** 選んだいくつもの配置を、キーでまとめて直す。 */
export function useSongSeveral(
  { view, choice, hand, run }: SongWork,
  { own, show }: Pick<SongPick, "own" | "show">,
  box: RefObject<HTMLElement | null>,
): SongSeveral {
  const { project } = view;
  const { chosen, selected } = choice;
  const { seen, width } = hand;
  const scale = { seen, width, signature: project.transport.time_signature };
  const { asked, ask, before, pressed } = useTwice<GroupAsked>((one) => liveGroupAsked(one, view, chosen));
  const latest = useLatest(selected);

  const edit: SongSeveral["edit"] = (name) => {
    if (!isGroupEdit(name)) {
      run(ONE_ONLY);
      return;
    }
    const last = name === "duplicate" ? choice.last() : null;
    if (last !== null) {
      const { start, end } = {
        start: Math.min(...last.map((at) => at.start)),
        end: Math.max(...last.map((at) => at.end)),
      };
      const next = last.map((at) => ({ ...at, start: at.start + end - start, end: at.end + end - start }));
      run({ alone: groupHarmlessly({ places: last }, name, scale), ...choice.copied(next, show) });
      return;
    }
    const aim = keyAim(project, membersOf(project, chosen), name, scale);
    if (aim === null || own === null) return;
    const { beats } = aim.landing.by;
    const span = groupSpan(aim.members);
    show({ start: span.start + beats, end: span.end + beats });
    const isHarmless = losesNothingAt(project, aim);
    if (!isHarmless && !isSecondGroup(before(), name, aim)) {
      ask(askGroup(view, name, aim, own, box.current));
      return;
    }
    if (aim.copies) {
      const alone = isHarmless ? groupHarmlessly({ chosen }, name, scale) : groupSent(aim);
      run({ alone, ...choice.copied(spotsOf(project, aim), show) });
      return;
    }
    // 続けて押したものは、選び直すまで、Undo の 1 段。何かを切るものは、それだけで 1 段。
    if (isHarmless && choice.several !== null)
      run({ steps: groupHarmlessly({ chosen }, name, scale), within: choice.several });
    else run({ alone: groupSent(aim) });
  };

  return {
    waiting: asked && shownGroup(project, asked),
    edit,
    pressed,
    remove: () => {
      const back = chose(chosen, selected);
      choice.select(null);
      latest.mark(null);
      run({
        alone: removeAll(chosen),
        refused: () => {
          // そのあいだに別のものを選んでいたら、そのまま。
          if (latest.read() === null) choice.choose(back);
        },
      });
    },
    isAsking: () => before() !== null,
    drop: () => {
      ask(null);
    },
  };
}
