import { useState, type ReactNode } from "react";
import { useFocusOnMount } from "../hooks/useFocusOnMount";
import { useKeyTarget } from "../hooks/useKeyTarget";
import type { Action } from "../logic/action";
import {
  giveUp,
  liveDrafts,
  settle,
  textOf,
  typeIn,
  unsent,
  type Drafts,
  type Field,
  type Texts,
} from "../logic/draft";

// 文字を打つ欄は、ここにあるものだけ (lint の aoto/no-raw-input)。打ちかけを、いつ捨てるか・いつ送るかを、1 か所で決める。

interface EditProps {
  className: string;
  label: string;
  /** はじめに入っている文字 (すべて選んである)。 */
  text: string;
  onCommit: (typed: string) => void;
  onCancel: () => void;
  /** 欄の外へ出た。やめるのと違い、フォーカスは、もう行き先にある (呼び戻さない)。 */
  onLeave: () => void;
}

/**
 * 値や名前の場所に、書き換えるあいだだけ出る欄。「確定する」(Enter) と「やめる」(Escape) を引き受ける。何を書き換えているかは、出す側が
 * 持ち (src/hooks/useBound.ts)、それが替わったら、欄を消す。
 */
export function EditInput({ className, label, text, onCommit, onCancel, onLeave }: EditProps) {
  const ref = useFocusOnMount<HTMLInputElement>();
  const target = useKeyTarget({
    commit: () => {
      if (ref.current !== null) onCommit(ref.current.value);
    },
    cancel: onCancel,
  });
  return (
    <input
      ref={ref}
      className={className}
      aria-label={label}
      defaultValue={text}
      spellCheck={false}
      onBlur={onLeave}
      {...target}
    />
  );
}

type Side = "from" | "to";
interface RangeProps {
  /** 欄 1 つずつの、読み上げの名前と、いまの値。 */
  sides: Readonly<Record<Side, Field & { label: string }>>;
  title?: string;
  /** 打った側の文字から、送る操作を作る。読めない・変わらないなら null。 */
  read: (texts: Texts<Side>) => Action | null;
  run: (action: Action) => void;
  /** 欄のうしろに並べるもの。 */
  children?: ReactNode;
}

/**
 * 範囲の両端の欄。Enter か、欄の外へ出ると、打った側だけを確定する。読めなければ、元に戻す。だれかがその側の値を変えたら、その側の
 * 打ちかけだけを捨てる。
 */
export function RangeInputs({ sides, title, read, run, children }: RangeProps) {
  const [held, setDrafts] = useState<Drafts<Side>>(new Map());
  const drafts = liveDrafts(held, sides);
  if (drafts !== held) setDrafts(drafts);
  const commit = () => {
    const texts = unsent(drafts, sides);
    if (texts === null) return;
    const action = read(texts);
    setDrafts(action === null ? giveUp(drafts) : settle(drafts));
    if (action !== null) run(action);
  };
  const target = useKeyTarget({ commit });
  const input = (side: Side) => (
    <input
      className="range"
      aria-label={sides[side].label}
      title={title}
      value={textOf(drafts, sides, side)}
      spellCheck={false}
      onChange={(e) => {
        setDrafts(typeIn(drafts, sides, side, e.target.value));
      }}
      onBlur={commit}
      {...target}
    />
  );
  return (
    <>
      {input("from")}
      <span className="dim">–</span>
      {input("to")}
      {children}
    </>
  );
}

interface ValueProps {
  label: string;
  /** いまの値。 */
  value: string;
  /** 打った文字を読んで、送る。読めなければ false (元に戻す)。 */
  read: (typed: string) => boolean;
}

/** いつも出ている、値 1 つの欄。確定と打ちかけの扱いは、{@link RangeInputs} と同じ。 */
export function ValueInput({ label, value, read }: ValueProps) {
  const [held, setDrafts] = useState<Drafts<"value">>(new Map());
  const field = { value: { text: value, on: value } };
  const drafts = liveDrafts(held, field);
  if (drafts !== held) setDrafts(drafts);
  const commit = () => {
    const typed = unsent(drafts, field)?.value;
    if (typed !== undefined) setDrafts(read(typed) ? settle(drafts) : giveUp(drafts));
  };
  const target = useKeyTarget({ commit });
  return (
    <input
      className="range"
      aria-label={label}
      value={textOf(drafts, field, "value")}
      spellCheck={false}
      onChange={(e) => {
        setDrafts(typeIn(drafts, field, "value", e.target.value));
      }}
      onBlur={commit}
      {...target}
    />
  );
}

interface SearchProps {
  /** 出てきたときに、フォーカスを取るか。 */
  focused: boolean;
  label: string;
  value: string;
  onChange: (typed: string) => void;
}

/** 一覧を絞る欄。打つたびに効き、アプリには何も送らない。 */
export function SearchInput({ focused, label, value, onChange }: SearchProps) {
  const ref = useFocusOnMount<HTMLInputElement>(focused);
  return (
    <input
      ref={ref}
      type="text"
      className="sample-search"
      aria-label={label}
      placeholder="名前で探す"
      value={value}
      onChange={(e) => {
        onChange(e.target.value);
      }}
    />
  );
}
