import { useId, useRef, useState, type ChangeEvent, type FocusEvent } from "react";
import type { Ends } from "../logic/action";
import {
  answered,
  cancelAll,
  giveUp,
  isTyping,
  leaveAll,
  liveDrafts,
  refusedAs,
  refusedIn,
  settle,
  textOf,
  typeIn,
  unsent,
  type Drafts,
  type Fields,
  type Texts,
} from "../logic/draft";
import { useKeyTarget } from "./useKeyTarget";

/** 打った文字から作った操作を、送る。行く末は `ends` に知らせる。 */
export type Submit = (ends: Ends) => void;

/**
 * いつも出ている欄 (1 つか、範囲の両端) の打ちかけ。Enter か、欄の外へ出ると確定し、Escape で捨てる。だれかが値を変えたら、その欄の
 * 打ちかけだけを捨てる。
 *
 * 答えが届いたら、欄はいまの値を見せる。断られたものは、もう片方とそろえて送り直せるように、組の中にフォーカスがあるあいだだけ、
 * 断られたしるし (`aria-invalid`) を付けて残す。`read` は、読めない・変わらないなら null。
 */
export function useDrafts<F extends string>(fields: Fields<F>, read: (texts: Texts<F>) => Submit | null) {
  const group = useId();
  const [held, setDrafts] = useState<Drafts<F>>(new Map());
  const inside = useRef(false);
  /** 最後に押したキーが、「やめる」か。変換中の Escape は変換だけをやめるので、そのまま欄を出たら、打ちかけも捨てる。 */
  const escaped = useRef(false);
  const drafts = liveDrafts(held, fields);
  if (drafts !== held) setDrafts(drafts);

  const commit = (again: boolean) => {
    const texts = unsent(drafts, fields, again);
    if (texts === null) return;
    const submit = read(texts);
    setDrafts(submit === null ? giveUp(drafts) : settle(drafts));
    submit?.({
      passed: () => {
        setDrafts((now) => answered(now, texts));
      },
      refused: () => {
        const kept = inside.current && Object.keys(fields).length > 1;
        setDrafts((now) => (kept ? refusedAs(now, texts) : answered(now, texts)));
      },
    });
  };
  const target = useKeyTarget({
    pressed: (key) => {
      if (key !== "Tab" && key !== "Shift") escaped.current = key === "Escape";
    },
    commit: () => {
      commit(true);
    },
    ...(isTyping(drafts)
      ? {
          cancel: () => {
            setDrafts(cancelAll);
          },
        }
      : {}),
  });
  /** 欄 `name` の属性。 */
  return (name: F) => ({
    name: group,
    value: textOf(drafts, fields, name),
    "aria-invalid": refusedIn(drafts, name),
    spellCheck: false,
    onChange: (e: ChangeEvent<HTMLInputElement>) => {
      setDrafts(typeIn(drafts, fields, name, e.target.value));
    },
    onFocus: () => {
      escaped.current = false;
      inside.current = true;
    },
    onBlur: ({ relatedTarget }: FocusEvent) => {
      if (escaped.current) setDrafts(cancelAll);
      else commit(false);
      if (relatedTarget?.getAttribute("name") === group) return;
      inside.current = false;
      setDrafts(leaveAll);
    },
    ...target,
  });
}
