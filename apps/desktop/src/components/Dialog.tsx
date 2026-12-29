import { useId, type MouseEvent, type ReactNode } from "react";
import { useFocusOnMount } from "../hooks/useFocusOnMount";
import { useKeyTarget } from "../hooks/useKeyTarget";
import { keyArea } from "../logic/keyFocus";
import type { OperationId } from "../logic/keymap";
import { OpButton } from "./OpButton";

/** ダイアログのボタン。 */
export interface DialogChoice<C extends string> {
  choice: C;
  /** どの操作か (キーの登録簿 src/logic/keymap.ts の id)。 */
  operation: OperationId;
  label: string;
  /** 現れたときにフォーカスを置くボタン (Enter で押せる)。 */
  primary: boolean;
  /** ほかのボタンから離して、左の端に置くか。 */
  apart?: boolean;
  /** いまは進めない理由。あっても、押せて、フォーカスも置ける (押しても進まないことは、呼ぶ側が守り、理由も見せる)。 */
  unready?: string | null;
}

const classOf = ({ primary, apart }: Pick<DialogChoice<string>, "primary" | "apart">): string | undefined => {
  if (primary) return "primary";
  return apart === true ? "apart" : undefined;
};

interface Props<C extends string> {
  title: string;
  /** 選べること。無ければ、待っているだけのダイアログ (ボタンなし)。 */
  buttons: readonly DialogChoice<C>[];
  /** Escape で選ぶもの。無ければ、Escape では閉じない。 */
  escape: C | null;
  onChoose: (choice: C) => void;
  children?: ReactNode;
}

/**
 * ダブルクリックの 2 打目からは、ダイアログのどのボタンにも届けない。1 打目で段が替わると、2 打目は、押したときには無かった
 * ボタンに当たる: 見ていないものへの同意にしない。キーで押したクリックの `detail` は 0 なので、届く。
 */
const firstClickOnly = (event: MouseEvent) => {
  if (event.detail <= 1) return;
  event.preventDefault();
  event.stopPropagation();
};

/**
 * 画面の上に重ねて出し、選んでもらうダイアログ。出ているあいだ、うしろの画面は操作できない (呼ぶ側が `inert` にする)。
 *
 * キーは、登録簿 (src/logic/keymap.ts) が決める: Tab / ⇧Tab はボタンの中を回り、Escape は `escape` を選ぶ。
 * `escape` が無ければ、Escape は何もしない (うしろの画面にも届かない)。うしろの画面のショートカットは、どれも効かない。
 * 現れたとき、`primary` のボタンにフォーカスを置く。閉じたあとは、出る前の場所へ戻る (src/hooks/useModal.ts)。
 * ダブルクリックは 1 度の選択として数える ({@link firstClickOnly})。
 * 中身 (何を尋ねるか) は持たない: 窓を閉じる確認 (src/logic/close.ts) のほか、保存の競合・復旧 (#87) も、これを使う。
 */
export function Dialog<C extends string>({ title, buttons, escape, onChoose, children }: Props<C>) {
  const titleId = useId();
  const first = useFocusOnMount<HTMLButtonElement>();
  const waiting = useFocusOnMount<HTMLDivElement>();
  const target = useKeyTarget(
    escape === null
      ? {}
      : {
          cancel: () => {
            onChoose(escape);
          },
        },
    { role: "dialog" },
  );
  return (
    <div className="dialog-backdrop" onClickCapture={firstClickOnly} {...keyArea("dialog")} {...target}>
      <div
        ref={buttons.length === 0 ? waiting : undefined}
        className="dialog"
        role="alertdialog"
        aria-modal="true"
        aria-labelledby={titleId}
        tabIndex={-1}
      >
        <h2 id={titleId}>{title}</h2>
        {children}
        {buttons.length > 0 && (
          <div className="dialog-buttons">
            {buttons.map((button) => (
              <OpButton
                operation={button.operation}
                key={button.choice}
                ref={button.primary ? first : undefined}
                className={classOf(button)}
                aria-disabled={typeof button.unready === "string" ? true : undefined}
                title={button.unready ?? undefined}
                onClick={() => {
                  onChoose(button.choice);
                }}
              >
                {button.label}
              </OpButton>
            ))}
          </div>
        )}
      </div>
    </div>
  );
}
