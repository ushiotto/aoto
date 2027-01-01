import type { ReactNode } from "react";
import { useDrafts, type Submit } from "../hooks/useDrafts";
import { useFocusOnMount } from "../hooks/useFocusOnMount";
import { useKeyTarget } from "../hooks/useKeyTarget";
import type { Action, Alone } from "../logic/action";
import type { Field, Texts } from "../logic/draft";

// 文字を打つ欄は、ここにあるものだけ (lint の aoto/no-raw-input)。打ちかけを、いつ捨てるか・いつ送るかを、1 か所で決める。

interface EditProps {
  className: string;
  label: string;
  /** はじめに入っている文字 (すべて選んである)。いまの値を丸めて見せたもの。 */
  text: string;
  /** はじめの文字が、いまの値ではなく、案か (単位を替えて打つとき)。案は、そのまま確定しても送る。 */
  proposed?: boolean;
  onCommit: (typed: string) => void;
  onCancel: () => void;
  /** 欄の外へ出た。やめるのと違い、フォーカスは、もう行き先にある (呼び戻さない)。 */
  onLeave: () => void;
}

/**
 * 値や名前の場所に、書き換えるあいだだけ出る欄。「確定する」(Enter) と「やめる」(Escape) を引き受ける。何を書き換えているかは、出す側が
 * 持ち (src/hooks/useBound.ts)、それが替わったら、欄を消す。
 */
export function EditInput({ className, label, text, proposed = false, onCommit, onCancel, onLeave }: EditProps) {
  const ref = useFocusOnMount<HTMLInputElement>();
  const target = useKeyTarget({
    commit: () => {
      const typed = ref.current?.value ?? text;
      // 書き換えていないなら、いまの値のまま: 見せている丸めた文字を送ると、値が落ちる。
      if (typed === text && !proposed) onCancel();
      else onCommit(typed);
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
  read: (texts: Texts<Side>) => Alone["alone"] | null;
  run: (action: Action) => void;
  /** 欄のうしろに並べるもの。 */
  children?: ReactNode;
}

/** 範囲の両端の欄。打った側だけを確定する ({@link useDrafts})。 */
export function RangeInputs({ sides, title, read, run, children }: RangeProps) {
  const draft = useDrafts(sides, (texts) => {
    const alone = read(texts);
    return (
      alone &&
      ((ends) => {
        run({ alone, ...ends });
      })
    );
  });
  const input = (side: Side) => (
    <input className="range" aria-label={sides[side].label} title={title} {...draft(side)} />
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
  /** その文字が何のことか: 値と、読み方を決めるもの (クリップ、区間、拍子…) のすべて。どれかが替わったら、打ちかけを捨てる。 */
  on: string;
  /** 打った文字を読んで、送るものを作る。読めなければ null (元に戻す)。 */
  read: (typed: string) => Submit | null;
  /** 現れたときに、フォーカスを取るか。 */
  focused?: boolean;
}

/** いつも出ている、値 1 つの欄 ({@link useDrafts})。 */
export function ValueInput({ label, value, on, read, focused = false }: ValueProps) {
  const ref = useFocusOnMount<HTMLInputElement>(focused);
  const draft = useDrafts({ value: { text: value, on } }, (texts) => read(texts.value ?? value));
  return <input ref={ref} className="range" aria-label={label} {...draft("value")} />;
}

interface SearchProps {
  /** 出てきたときに、フォーカスを取るか。 */
  focused: boolean;
  label: string;
  value: string;
  onChange: (typed: string) => void;
}

/** 一覧を絞る欄。打つたびに効く。 */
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
