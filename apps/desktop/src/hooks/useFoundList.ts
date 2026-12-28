import { useLayoutEffect, type RefObject } from "react";
import { keyArea } from "../logic/keyFocus";
import { unusable } from "../logic/foundImport";
import { chosenAt, moved, pageOf, scrollFor, type Choice } from "../logic/soundChoice";
import { useKeyTarget } from "./useKeyTarget";
import type { Previewing } from "./usePreview";
import type { SoundActions } from "./useSounds";

type Declared = ReturnType<typeof useKeyTarget> & ReturnType<typeof keyArea>;

/** 一覧の上でのキーと、選んだときに、すること。 */
interface Doing extends Pick<Previewing, "play" | "stop" | "picked"> {
  /** 選んだ音を置く。 */
  place: () => void;
}

export interface FoundList {
  choice: Choice | null;
  /** 一覧の `at` 番めを選び、フォーカスを一覧に置く。 */
  pick: (at: number) => void;
  /** フォーカスを一覧に置く。 */
  land: () => void;
  /** 一覧に付ける。 */
  rows: Declared;
  /** 探す欄を囲む要素に付ける。 */
  field: Declared;
}

/**
 * 見つけた音の一覧の、選ぶことと、フォーカスとキー。`root` は、一覧のある欄。`choice` は、いま選んでいるもの、`doing` は、その音にすること。
 * フォーカスは一覧が 1 つだけ持つ: 行は見えているものしか描かないので、行に置くと、送ったときに行き場がなくなる。
 */
export function useFoundList(
  root: RefObject<HTMLElement | null>,
  { list, chosen, choose }: Pick<SoundActions, "list" | "chosen" | "choose">,
  choice: Choice | null,
  { place, play, stop, picked }: Doing,
): FoundList {
  const box = () => root.current?.querySelector<HTMLElement>("[role=listbox]") ?? null;
  // 選ぶと、下に波形が出て一覧が縮む。縮んだあとの高さで、選んだ行を見えるところに置く。
  useLayoutEffect(() => {
    const element = root.current?.querySelector<HTMLElement>("[role=listbox]");
    if (chosen !== null && element) element.scrollTop = scrollFor(chosen.at, element.scrollTop, element.clientHeight);
  }, [root, chosen]);
  const land = () => box()?.focus();
  /** 選んで、「選んだら鳴らす」なら聞く。キーで選ぶ (`byKey`) なら、止まってから。端で動かなかったら、鳴らし直さない。 */
  const select = (at: number, byKey: boolean) => {
    const next = chosenAt(list, at);
    if (next === null) return;
    choose(next);
    const isSame = choice !== null && choice.sound.path === next.sound.path && choice.sound.seen === next.sound.seen;
    if (unusable({ ...next, state: "here" }) === null && !(byKey && isSame)) picked(next.sound, byKey);
  };
  const by = (rows: number) => () => {
    select(moved(list, choice, rows), true);
  };
  const page = () => pageOf(box()?.clientHeight ?? 0);
  const enter = () => {
    land();
    select(0, true);
  };
  const area = keyArea("browser");
  const rows = useKeyTarget({
    next: by(1),
    previous: by(-1),
    next_page: () => {
      by(page())();
    },
    previous_page: () => {
      by(-page())();
    },
    commit: () => {
      if (choice !== null) place();
    },
    play,
    stop,
  });
  const field = useKeyTarget({ next: enter, commit: enter });
  return {
    choice,
    pick: (at) => {
      land();
      select(at, false);
    },
    land,
    rows: { ...rows, ...area },
    field: { ...field, ...area },
  };
}
