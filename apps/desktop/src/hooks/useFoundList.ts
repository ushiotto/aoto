import { useLayoutEffect, type RefObject } from "react";
import { keyArea } from "../logic/keyFocus";
import { choiceIn, chosenAt, moved, pageOf, scrollFor, type Choice } from "../logic/soundChoice";
import { useKeyTarget } from "./useKeyTarget";
import type { SoundActions } from "./useSounds";

type Declared = ReturnType<typeof useKeyTarget> & ReturnType<typeof keyArea>;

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
 * 見つけた音の一覧の、選ぶことと、フォーカスとキー。`root` は、一覧のある欄。`place` は、選んだ音の上で Enter を押したときにすること。
 * フォーカスは一覧が 1 つだけ持つ: 行は見えているものしか描かないので、行に置くと、送ったときに行き場がなくなる。
 */
export function useFoundList(
  root: RefObject<HTMLElement | null>,
  { list, chosen, choose }: Pick<SoundActions, "list" | "chosen" | "choose">,
  place: (choice: Choice) => void,
): FoundList {
  const box = () => root.current?.querySelector<HTMLElement>("[role=listbox]") ?? null;
  const choice = choiceIn(list, chosen);
  // 選ぶと、下に波形が出て一覧が縮む。縮んだあとの高さで、選んだ行を見えるところに置く。
  useLayoutEffect(() => {
    const element = root.current?.querySelector<HTMLElement>("[role=listbox]");
    if (chosen !== null && element) element.scrollTop = scrollFor(chosen.at, element.scrollTop, element.clientHeight);
  }, [root, chosen]);
  const land = () => box()?.focus();
  const select = (at: number) => {
    const next = chosenAt(list, at);
    if (next !== null) choose(next);
  };
  const by = (rows: number) => () => {
    select(moved(list, choice, rows));
  };
  const page = () => pageOf(box()?.clientHeight ?? 0);
  const enter = () => {
    land();
    select(0);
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
      if (choice !== null) place(choice);
    },
  });
  const field = useKeyTarget({ next: enter, commit: enter });
  return {
    choice,
    pick: (at) => {
      land();
      select(at);
    },
    land,
    rows: { ...rows, ...area },
    field: { ...field, ...area },
  };
}
